use anyhow::{Context, Result, ensure};
use rustix::{
    fs::{self, AtFlags, CWD, Dir, FileType, Mode, OFlags, RenameFlags},
    io::Errno,
};
use std::{
    collections::{HashMap, hash_map::Entry},
    ffi::OsStr,
    fs::File,
    io::Write,
    os::unix::fs::MetadataExt,
    path::Path,
};

fn child(dir: &File, name: &OsStr) -> rustix::io::Result<File> {
    Ok(fs::openat(
        dir,
        name,
        OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?
    .into())
}

pub(super) fn directory(path: &Path) -> Result<File> {
    let mut dir = File::from(fs::openat(
        CWD,
        ".",
        OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    for component in path.components() {
        dir = child(&dir, component.as_os_str())
            .context("Expected a real directory, not a symlink")?;
    }
    Ok(dir)
}

pub(super) struct Stage {
    parent: File,
    name: String,
    pub root: File,
}

impl Stage {
    pub fn new(dest: &Path) -> Result<Self> {
        let leaf = dest.file_name().context("Expected a destination name")?;
        let parent = directory(dest.parent().context("Missing destination parent")?)?;
        ensure!(
            matches!(
                fs::statat(&parent, leaf, AtFlags::SYMLINK_NOFOLLOW),
                Err(Errno::NOENT)
            ),
            "Need a new destination; refusing to overwrite"
        );
        let name = format!(".agora-{}", agora::id());
        fs::mkdirat(&parent, &name, Mode::RWXU)?;
        let root = child(&parent, OsStr::new(&name))?;
        Ok(Self { parent, name, root })
    }

    pub fn publish(mut self, dest: &Path) -> Result<()> {
        self.root.sync_all()?;
        fs::renameat_with(
            &self.parent,
            &self.name,
            &self.parent,
            dest.file_name().context("Expected a destination name")?,
            RenameFlags::NOREPLACE,
        )?;
        self.name.clear();
        self.parent.sync_all()?;
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.name.is_empty() {
            let _ = clear(&self.root);
            let _ = fs::unlinkat(&self.parent, &self.name, AtFlags::REMOVEDIR);
        }
    }
}

fn clear(dir: &File) -> Result<()> {
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        if entry.file_type() == FileType::Directory {
            clear(&child(dir, name.to_str()?.as_ref())?)?;
            fs::unlinkat(dir, name, AtFlags::REMOVEDIR)?;
        } else {
            fs::unlinkat(dir, name, AtFlags::empty())?;
        }
    }
    Ok(())
}

pub(super) fn read(dir: &File, name: &str) -> Result<File> {
    let stat = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    ensure!(
        FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile,
        "Not a regular export file"
    );
    let file = File::from(fs::openat(
        dir,
        name,
        OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?);
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1,
        "Export files must not be hard links"
    );
    Ok(file)
}

pub(super) fn create(dir: &File, name: &str) -> rustix::io::Result<File> {
    Ok(fs::openat(
        dir,
        name,
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::RUSR | Mode::WUSR,
    )?
    .into())
}

fn create_path(root: &File, path: &str) -> rustix::io::Result<File> {
    let mut parent = None;
    let (parents, leaf) = path.rsplit_once('/').ok_or(Errno::INVAL)?;
    for part in parents.split('/') {
        let dir = parent.as_ref().unwrap_or(root);
        match fs::mkdirat(dir, part, Mode::RWXU) {
            Ok(()) => fs::fsync(dir)?,
            Err(Errno::EXIST) => (),
            Err(e) => return Err(e),
        }
        parent = Some(child(dir, part.as_ref())?);
    }
    create(parent.as_ref().unwrap_or(root), leaf)
}

fn safe_component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 240
        || name.starts_with(['.', '-', ' '])
        || name.ends_with(['.', ' '])
        || name.contains(['<', '>', ':', '"', '\\', '|', '?', '*'])
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !device.is_some_and(|n| {
        matches!(n, "¹" | "²" | "³") || n.len() == 1 && n.as_bytes()[0].is_ascii_digit()
    })
}

pub(super) fn safe_path(path: &str) -> bool {
    path.len() <= 900 && path.split('/').count() <= 48 && path.split('/').all(safe_component)
}

#[derive(Default)]
pub(super) struct Names {
    paths: HashMap<String, Option<String>>,
}

impl Names {
    fn reserve(&mut self, path: &str) -> bool {
        for (i, _) in path.match_indices('/') {
            let dir = &path[..i];
            let original = self
                .paths
                .entry(dir.to_lowercase())
                .or_insert_with(|| Some(dir.into()));
            if original.as_deref() != Some(dir) {
                return false;
            }
        }
        if let Entry::Vacant(entry) = self.paths.entry(path.to_lowercase()) {
            entry.insert(None);
            true
        } else {
            false
        }
    }

    pub fn save(
        &mut self,
        root: &File,
        mut path: String,
        fallback: impl FnOnce() -> String,
        bytes: &[u8],
    ) -> Result<String> {
        let file = if safe_path(&path) && self.reserve(&path) {
            match create_path(root, &path) {
                Ok(file) => Some(file),
                Err(Errno::EXIST | Errno::NOTDIR | Errno::NAMETOOLONG) => None,
                Err(e) => return Err(e.into()),
            }
        } else {
            None
        };
        let mut file = match file {
            Some(file) => file,
            None => {
                path = fallback();
                create_path(root, &path)?
            }
        };
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(path)
    }
}

pub(super) fn visit(
    dir: &File,
    prefix: &str,
    check: &mut impl FnMut(&str, File) -> Result<()>,
) -> Result<()> {
    for entry in Dir::read_from(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_str()?;
        if matches!(name, "." | "..")
            || (prefix.is_empty() && matches!(name, "manifest.json" | "SHA256SUMS"))
        {
            continue;
        }
        let path = format!("{prefix}{name}");
        ensure!(safe_path(&path), "Unsafe export path");
        let stat = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
        if FileType::from_raw_mode(stat.st_mode) == FileType::Directory {
            visit(&child(dir, name.as_ref())?, &format!("{path}/"), check)?;
        } else {
            check(&path, read(dir, name)?)?;
        }
    }
    Ok(())
}
