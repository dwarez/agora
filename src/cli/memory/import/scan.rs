use super::{Import, metadata};
use agora::memory::validate_path;
use anyhow::{Context, Result, ensure};
use rustix::fs::{AtFlags, Dir, FileType, Mode, OFlags, open, openat, statat};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    os::unix::fs::MetadataExt,
    path::{Component, Path},
};

const MAX_FILE: u64 = 16 * 1024 * 1024;

pub(super) struct Source {
    pub sha256: String,
    pub bytes: usize,
    pub kind: &'static str,
    pub meta: Value,
}

pub(super) struct Tree {
    root: File,
    pub files: BTreeMap<String, Source>,
    pub excluded: BTreeMap<String, &'static str>,
    pub unsupported: BTreeMap<String, Vec<&'static str>>,
}

fn sensitive(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        ".git"
            | ".ssh"
            | ".aws"
            | ".agora"
            | ".gnupg"
            | ".config"
            | ".obsidian"
            | "node_modules"
            | "authorized_keys"
            | "known_hosts"
            | "auth.json"
            | "netrc"
    ) || matches!(
        name.split('.').next(),
        Some("id_rsa" | "id_dsa" | "id_ed25519" | "id_ecdsa")
    ) || name.split(['.', '-', '_', ' ']).any(|part| {
        matches!(
            part,
            "credentials"
                | "credential"
                | "password"
                | "passwords"
                | "secret"
                | "secrets"
                | "token"
                | "tokens"
                | "keychain"
                | "apikey"
        )
    }) || matches!(
        name.rsplit('.').next(),
        Some(
            "env"
                | "pem"
                | "key"
                | "p12"
                | "pfx"
                | "kdbx"
                | "jks"
                | "age"
                | "sqlite"
                | "sqlite3"
                | "db"
                | "db-wal"
                | "db-shm"
                | "sqlite-wal"
                | "sqlite-shm"
                | "sqlite3-wal"
                | "sqlite3-shm"
        )
    )
}

fn flags() -> OFlags {
    OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK
}

fn directory(parent: &File, name: &str) -> Result<File> {
    Ok(openat(parent, name, flags() | OFlags::DIRECTORY, Mode::empty())?.into())
}

fn root(path: &Path) -> Result<File> {
    ensure!(!path.as_os_str().is_empty(), "Select a directory");
    let absolute = std::path::absolute(path)?;
    ensure!(
        absolute.file_name().is_some(),
        "Select a directory below the filesystem root"
    );
    let mut dir = File::from(open("/", flags() | OFlags::DIRECTORY, Mode::empty())?);
    for component in absolute.components() {
        if component == Component::RootDir {
            continue;
        }
        let Component::Normal(name) = component else {
            anyhow::bail!("Select a directory without .. components")
        };
        let name = name.to_str().context("Directory must be UTF-8")?;
        ensure!(!sensitive(name), "Refusing sensitive directory");
        dir = directory(&dir, name)
            .context("Cannot open source directory without following links")?;
    }
    Ok(dir)
}

fn read_file(dir: &File, name: &str) -> Result<(Vec<u8>, i64)> {
    let file = File::from(openat(dir, name, flags(), Mode::empty())?);
    let stat = file.metadata()?;
    ensure!(
        stat.is_file() && stat.nlink() == 1 && stat.len() <= MAX_FILE,
        "Unsafe or changed source file"
    );
    let mut bytes = Vec::with_capacity(stat.len() as usize);
    file.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == stat.len(),
        "Source changed while scanning"
    );
    Ok((
        bytes,
        stat.mtime()
            .saturating_mul(1000)
            .saturating_add(stat.mtime_nsec() / 1_000_000),
    ))
}

impl Tree {
    pub fn scan(args: &Import) -> Result<Self> {
        let root = root(&args.directory)?;
        let mut tree = Self {
            root: root.try_clone()?,
            files: BTreeMap::new(),
            excluded: BTreeMap::new(),
            unsupported: BTreeMap::new(),
        };
        tree.walk(&root, "", args)?;
        Ok(tree)
    }

    fn walk(&mut self, dir: &File, prefix: &str, args: &Import) -> Result<()> {
        for entry in Dir::read_from(dir)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().to_str() else {
                self.excluded
                    .insert(format!("{prefix}{:?}", entry.file_name()), "non-UTF-8 path");
                continue;
            };
            if matches!(name, "." | "..") {
                continue;
            }
            let path = format!("{prefix}{name}");
            let reason = if args.excluded(&path) {
                "excluded by owner"
            } else if name.starts_with('.') || sensitive(name) {
                "hidden or sensitive"
            } else if validate_path(&path).is_err() {
                "unsupported path"
            } else {
                let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
                match FileType::from_raw_mode(stat.st_mode) {
                    FileType::Symlink => "symlink",
                    FileType::Directory => {
                        self.walk(&directory(dir, name)?, &format!("{path}/"), args)?;
                        continue;
                    }
                    FileType::RegularFile if stat.st_nlink != 1 => "hard link",
                    FileType::RegularFile if stat.st_size > MAX_FILE as i64 => {
                        "file larger than 16 MiB"
                    }
                    FileType::RegularFile => {
                        let (bytes, modified) =
                            read_file(dir, name).with_context(|| format!("Cannot read {path}"))?;
                        let mut warnings = Vec::new();
                        let (kind, meta) =
                            metadata::extract(&path, &bytes, modified, &mut warnings)?;
                        if !warnings.is_empty() {
                            self.unsupported.insert(path.clone(), warnings);
                        }
                        self.files.insert(
                            path,
                            Source {
                                bytes: bytes.len(),
                                sha256: format!("{:x}", Sha256::digest(&bytes)),
                                kind,
                                meta,
                            },
                        );
                        continue;
                    }
                    _ => "special file",
                }
            };
            self.excluded.insert(path, reason);
        }
        Ok(())
    }

    pub fn content(&self, path: &str) -> Result<Vec<u8>> {
        let mut components = path.split('/');
        let name = components.next_back().unwrap();
        let mut dir = None;
        for component in components {
            dir = Some(directory(dir.as_ref().unwrap_or(&self.root), component)?);
        }
        let (bytes, _) = read_file(dir.as_ref().unwrap_or(&self.root), name)?;
        ensure!(
            format!("{:x}", Sha256::digest(&bytes)) == self.files[path].sha256,
            "Source changed after review: {path}"
        );
        Ok(bytes)
    }
}
