use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use uuid::Uuid;

pub(super) fn root(cwd: &Path) -> Result<PathBuf> {
    let cwd = cwd.canonicalize()?;
    ensure!(cwd.is_dir(), "expected a project directory");
    for directory in cwd.ancestors() {
        match directory.join(".git").metadata() {
            Ok(marker) if marker.is_dir() || marker.is_file() => return Ok(directory.to_owned()),
            Ok(_) => continue,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        }
    }
    // Outside Git, an explicit choice never opts in a whole directory tree.
    Ok(cwd)
}

fn filename(root: &Path) -> String {
    let key = Sha256::digest(root.as_os_str().as_encoded_bytes());
    format!("project-{key:x}.thread")
}

fn validate(thread: &str) -> Result<()> {
    let id = Uuid::parse_str(thread)?.simple();
    ensure!(
        id.encode_lower(&mut Uuid::encode_buffer()) == thread,
        "expected a simple thread ID"
    );
    Ok(())
}

pub(super) fn lookup(home: &Path, root: &Path) -> Result<Option<String>> {
    let path = home.join("omp").join(filename(root));
    let meta = match path.symlink_metadata() {
        Ok(meta) => meta,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    ensure!(meta.is_file(), "expected a regular project link file");
    let file = File::open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata()?;
        ensure!(
            (meta.dev(), meta.ino()) == (opened.dev(), opened.ino())
                && opened.mode() & 0o077 == 0
                && opened.nlink() == 1,
            "expected a private, unshared project link"
        );
    }
    // Read one byte past the simple UUID so a valid prefix can't hide trailing data.
    let mut thread = String::with_capacity(33);
    file.take(33).read_to_string(&mut thread)?;
    validate(&thread)?;
    Ok(Some(thread))
}

pub(super) fn bind(home: &Path, root: &Path, thread: Option<&str>) -> Result<()> {
    let directory = home.join("omp");
    let path = directory.join(filename(root));
    if let Some(thread) = thread {
        validate(thread)?;
        let mut temp = NamedTempFile::new_in(&directory)?;
        temp.write_all(thread.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
    } else if let Err(error) = fs::remove_file(path) {
        if error.kind() == ErrorKind::NotFound {
            return Ok(());
        }
        return Err(error.into());
    }
    #[cfg(unix)]
    File::open(directory)?.sync_all()?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};

    fn workspace() -> Result<tempfile::TempDir> {
        let home = tempfile::tempdir()?;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(home.path().join("omp"))?;
        Ok(home)
    }

    #[test]
    fn nearest_repository_wins_even_through_a_symlink() -> Result<()> {
        let home = workspace()?;
        let home = home.path();
        let outer = home.join("outer");
        let nested = outer.join("src/worktree");
        fs::create_dir_all(outer.join(".git"))?;
        fs::create_dir_all(nested.join("src"))?;
        fs::write(nested.join(".git"), "gitdir: elsewhere")?;
        symlink(nested.join("src"), home.join("alias"))?;
        let outer_root = root(&outer.join("src"))?;
        assert_eq!(outer_root, outer.canonicalize()?);
        let thread = agora::id();
        bind(home, &outer_root, Some(&thread))?;
        let nested_root = root(&home.join("alias"))?;
        assert_eq!(nested_root, nested.canonicalize()?);
        assert_eq!(lookup(home, &nested_root)?, None);
        bind(home, &nested_root, Some(&thread))?;
        assert_eq!(lookup(home, &root(&nested)?)?, Some(thread));
        Ok(())
    }

    #[test]
    fn non_git_links_are_exact_and_unlink_is_scoped() -> Result<()> {
        let home = workspace()?;
        let home = home.path();
        let left = home.join("left/project");
        let right = home.join("right/project");
        fs::create_dir_all(left.join("child"))?;
        fs::create_dir_all(&right)?;
        let left = root(&left)?;
        let right = root(&right)?;
        let first = agora::id();
        let second = agora::id();
        bind(home, &left, Some(&first))?;
        assert_eq!(lookup(home, &root(&left.join("child"))?)?, None);
        assert_eq!(lookup(home, &right)?, None);
        bind(home, &right, Some(&first))?;
        bind(home, &left, Some(&second))?;
        assert_eq!(lookup(home, &left)?, Some(second));
        bind(home, &left, None)?;
        bind(home, &left, None)?;
        assert_eq!(lookup(home, &left)?, None);
        assert_eq!(lookup(home, &right)?, Some(first));
        Ok(())
    }

    #[test]
    fn malformed_or_redirected_links_never_select_a_thread() -> Result<()> {
        let home = workspace()?;
        let home = home.path();
        let project = home.canonicalize()?;
        let thread = agora::id();
        bind(home, &project, Some(&thread))?;
        let path = home.join("omp").join(filename(&project));
        assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
        let hyphenated = Uuid::parse_str(&thread)?.to_string();
        assert!(bind(home, &project, Some(&hyphenated)).is_err());
        assert_eq!(lookup(home, &project)?.as_deref(), Some(thread.as_str()));
        fs::write(&path, format!("{thread}extra"))?;
        assert!(lookup(home, &project).is_err());
        fs::write(&path, "z".repeat(32))?;
        assert!(lookup(home, &project).is_err());
        let target = home.join("target");
        fs::rename(&path, &target)?;
        fs::write(&target, &thread)?;
        symlink(&target, &path)?;
        assert!(lookup(home, &project).is_err());
        bind(home, &project, None)?;
        assert_eq!(fs::read_to_string(target)?, thread);
        Ok(())
    }
}
