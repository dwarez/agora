use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use tempfile::NamedTempFile;
use uuid::Uuid;

pub(super) struct Store(PathBuf);

pub(super) struct Credential {
    pub token: String,
    // Keep an exclusive lock through startup and until the child exits. This also
    // covers the gap before the agent registers its session with the server.
    _lock: File,
}

fn private(path: &Path) -> Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.mode() & 0o077 == 0 && (meta.is_dir() || meta.nlink() == 1),
            "expected a private, unshared path: {}",
            path.display()
        );
    }
    Ok(meta)
}

fn read(path: &Path, lock: bool) -> Result<(File, String)> {
    let meta = private(path)?;
    ensure!(meta.is_file(), "expected a regular credential file");
    let file = File::open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata()?;
        ensure!(
            (meta.dev(), meta.ino()) == (opened.dev(), opened.ino()),
            "credential file changed during open"
        );
    }
    if lock {
        file.try_lock().context("agent identity already in use")?;
    }
    let mut token = String::new();
    (&file).take(4097).read_to_string(&mut token)?;
    ensure!(token.len() <= 4096, "oversized credential");
    token.truncate(token.trim_end().len());
    Ok((file, token))
}

impl Store {
    pub fn open(home: &Path) -> Result<(Self, String)> {
        ensure!(cfg!(unix), "private agent credential storage requires Unix");
        let home = home.components().as_path();
        ensure!(private(home)?.is_dir(), "expected a private Agora home");
        let (_, owner) = read(&home.join("owner.token"), false)
            .context("cannot read private owner.token; run `agora serve` first")?;
        let directory = home.join("omp");
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        if let Err(error) = builder.create(&directory)
            && error.kind() != ErrorKind::AlreadyExists
        {
            return Err(error.into());
        }
        let store = Self(directory);
        store.check_directory()?;
        Ok((store, owner))
    }

    fn check_directory(&self) -> Result<()> {
        ensure!(
            private(&self.0)?.is_dir(),
            "expected a private omp directory"
        );
        Ok(())
    }

    fn path(&self, thread: &str, actor: &str) -> Result<PathBuf> {
        // Enrollment and validation may have awaited network I/O since open.
        self.check_directory()?;
        // Never interpret a display name or a server-provided ID as a path.
        let thread = Uuid::parse_str(thread)?.simple();
        let actor = Uuid::parse_str(actor)?.simple();
        Ok(self.0.join(format!("{thread}-{actor}.token")))
    }

    pub fn load(&self, thread: &str, actor: &str) -> Result<Credential> {
        let (file, token) = read(&self.path(thread, actor)?, true).context(
            "cannot reuse this identity; if its credential was lost, revoke the agent first",
        )?;
        Ok(Credential { token, _lock: file })
    }

    pub fn save(&self, thread: &str, actor: &str, token: String) -> Result<Credential> {
        let path = self.path(thread, actor)?;
        let mut temp = NamedTempFile::new_in(&self.0)?;
        temp.as_file().try_lock()?;
        writeln!(temp, "{token}")?;
        temp.as_file().sync_all()?;
        let file = temp.persist_noclobber(path)?;
        Ok(Credential { token, _lock: file })
    }
}
