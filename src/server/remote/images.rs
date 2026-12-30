use crate::{Error, Result, id};
use anyhow::{Context, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder};
use rustix::fs::{Mode, OFlags, open, openat};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::File,
    io::BufReader,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Folder {
    pub path: PathBuf,
    dev: u64,
    ino: u64,
    pub access: String,
}

const DIR: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW);

impl Folder {
    pub fn approve(path: &str) -> Result<Self> {
        let invalid = || {
            Error::bad(
                "Choose an existing, absolute image folder, not a link or the filesystem root",
            )
        };
        let path = Path::new(path);
        if !path.is_absolute() || path.file_name().is_none() || path.is_symlink() {
            return Err(invalid());
        }
        let path = path.canonicalize().map_err(|_| invalid())?;
        let meta = path.metadata().map_err(|_| invalid())?;
        if !meta.is_dir()
            || path
                .file_name()
                .is_none_or(|s| s.as_encoded_bytes().starts_with(b"."))
        {
            return Err(invalid());
        }
        Ok(Self {
            path,
            dev: meta.dev(),
            ino: meta.ino(),
            access: id(),
        })
    }

    fn relative<'a>(&self, src: &'a str) -> Option<&'a str> {
        let src = src.strip_prefix("./").unwrap_or(src);
        if src.len() > 1024
            || src.contains(['\\', ':', '?', '#', '%'])
            || src.chars().any(char::is_control)
            || src
                .split('/')
                .any(|part| part.is_empty() || part.starts_with('.'))
        {
            return None;
        }
        let ext = Path::new(src).extension()?.to_str()?.to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpeg" | "jpg" | "webp") {
            return None;
        }
        let (folder, name) = src.rsplit_once('/')?;
        self.path.ends_with(folder).then_some(name)
    }

    pub fn preview(&self, name: &str) -> anyhow::Result<String> {
        let dir = File::from(open(&self.path, DIR, Mode::empty())?);
        let meta = dir.metadata()?;
        ensure!(
            (meta.dev(), meta.ino()) == (self.dev, self.ino),
            "Image folder changed"
        );
        let file = File::from(openat(
            &dir,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::empty(),
        )?);
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.nlink() == 1 && meta.len() <= 16 * 1024 * 1024,
            "Not a shareable image"
        );
        let mut reader = ImageReader::new(BufReader::new(file)).with_guessed_format()?;
        ensure!(
            matches!(
                reader.format(),
                Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
            ),
            "Not a raster image"
        );
        let mut limits = Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        let mut image = reader.decode().context("Invalid image")?;
        if image.width() > 1600 || image.height() > 2048 {
            image = image.thumbnail(1600, 2048);
        }
        let mut bytes = Vec::new();
        image.write_to(&mut std::io::Cursor::new(&mut bytes), ImageFormat::Png)?;
        let mime = if bytes.len() <= 1024 * 1024 {
            "png"
        } else {
            if image.color().has_alpha() {
                let mut background = image::RgbaImage::from_pixel(
                    image.width(),
                    image.height(),
                    image::Rgba([255; 4]),
                );
                image::imageops::overlay(&mut background, &image, 0, 0);
                image = background.into();
            }
            bytes.clear();
            JpegEncoder::new_with_quality(&mut bytes, 85).encode_image(&image.to_rgb8())?;
            if bytes.len() > 1024 * 1024 {
                bytes.clear();
                JpegEncoder::new_with_quality(&mut bytes, 80)
                    .encode_image(&image.thumbnail(960, 1024).to_rgb8())?;
            }
            ensure!(bytes.len() <= 1024 * 1024, "Preview too large");
            "jpeg"
        };
        Ok(format!(
            "data:image/{mime};base64,{}",
            STANDARD.encode(bytes)
        ))
    }
}

#[derive(Default)]
pub(super) struct Images {
    pub folder: Option<Folder>,
    references: VecDeque<(String, String)>,
    last_message: Option<String>,
}

impl Images {
    pub fn register(&mut self, src: &str) -> Option<&str> {
        let name = self.folder.as_ref()?.relative(src)?;
        if let Some(index) = self.references.iter().position(|(_, file)| file == name) {
            return Some(&self.references[index].0);
        }
        if self.references.len() == 128 {
            self.references.pop_front();
        }
        self.references.push_back((id(), name.to_owned()));
        Some(&self.references.back()?.0)
    }

    pub fn lookup(&self, key: &str) -> Option<(&Folder, &str)> {
        let (_, name) = self.references.iter().find(|(k, _)| k == key)?;
        Some((self.folder.as_ref()?, name))
    }

    pub fn follow(&mut self, messages: &[serde_json::Value]) {
        if self.folder.is_none() {
            return;
        }
        if self
            .last_message
            .as_ref()
            .is_some_and(|id| !messages.iter().any(|m| m["id"] == *id))
        {
            self.clear();
        }
        self.last_message = messages
            .last()
            .and_then(|m| m["id"].as_str())
            .map(str::to_owned);
    }

    pub fn clear(&mut self) {
        self.last_message = None;
        self.references.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn only_direct_image_files_in_the_approved_directory_can_be_previewed() -> anyhow::Result<()> {
        let home = tempfile::tempdir()?;
        let root = home.path().join("screens");
        fs::create_dir(&root)?;
        let folder = Folder::approve(root.to_str().unwrap()).unwrap();
        let other = home.path().join("outside.png");
        image::RgbImage::new(1, 1).save(&other)?;
        for src in [
            "/screens/outside.png",
            "../screens/outside.png",
            "screens/../outside.png",
            "screens/.private.png",
            "screens/nested/photo.png",
            "screens/unsafe.svg",
            "screens/%2F.png",
            "https://example.org/screens/outside.png",
            "other/outside.png",
            "screens/a\\b.png",
        ] {
            assert!(folder.relative(src).is_none(), "{src}");
        }
        let name = folder.relative("./screens/photo.png").unwrap();
        let path = root.join(name);
        symlink(&other, &path)?;
        assert!(folder.preview(name).is_err());
        fs::remove_file(&path)?;
        fs::hard_link(&other, &path)?;
        assert!(folder.preview(name).is_err());
        fs::remove_file(&path)?;
        fs::write(&path, b"<svg></svg>")?;
        assert!(folder.preview(name).is_err());
        fs::copy(&other, &path)?;
        assert!(folder.preview(name)?.starts_with("data:image/png;base64,"));
        fs::File::options()
            .write(true)
            .open(&path)?
            .set_len(16 * 1024 * 1024 + 1)?;
        assert!(folder.preview(name).is_err());
        image::RgbImage::new(8193, 1).save(&path)?;
        assert!(folder.preview(name).is_err());
        fs::rename(&root, home.path().join("old"))?;
        fs::create_dir(&root)?;
        fs::copy(&other, &path)?;
        assert!(folder.preview(name).is_err());
        Ok(())
    }
}
