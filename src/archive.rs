mod hub;
mod sealed;
mod snapshot;
#[cfg(test)]
mod tests;
mod trace;

use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

#[derive(Subcommand)]
pub enum Archive {
    /// Save a local snapshot in a new directory (plaintext unless encrypted)
    Snapshot {
        out: PathBuf,
        /// Encrypt for a native age public key; repeat to grant additional recipients access
        #[arg(long)]
        recipient: Vec<String>,
    },
    /// Verify a local snapshot and restore into a new workspace directory
    Restore {
        snapshot: PathBuf,
        new_home: PathBuf,
        /// Decrypt an encrypted snapshot with this trusted age identity file
        #[arg(long)]
        identity: Option<PathBuf>,
    },
    /// Encrypt a snapshot with age and back it up to a private HF Bucket
    Backup {
        /// Existing private Bucket: namespace/name
        bucket: String,
        /// Native age public key; repeat to grant additional recipients access
        #[arg(long, required = true)]
        recipient: Vec<String>,
    },
    /// Recover a specific encrypted generation from a private HF Bucket
    Recover {
        bucket: String,
        /// Exact generation hash printed by backup
        generation: String,
        new_home: PathBuf,
        /// Path to a trusted age identity file
        #[arg(long)]
        identity: PathBuf,
    },
    /// Export one local STS session for review (no upload)
    ExportTrace {
        thread_id: String,
        trace_id: String,
        out: PathBuf,
    },
    /// Upload one reviewed STS file, in plaintext, to a private HF dataset
    UploadTrace {
        file: PathBuf,
        /// Existing private dataset: namespace/name
        dataset: String,
        /// SHA-256 of the exact reviewed and redacted file
        #[arg(long)]
        reviewed_sha256: String,
    },
}

impl Archive {
    pub async fn run(self, home: &Path) -> Result<()> {
        ensure!(
            std::env::var_os("AGORA_TOKEN").is_none(),
            "Archives require a local owner shell without AGORA_TOKEN"
        );
        match self {
            Self::Snapshot { out, recipient } => {
                if recipient.is_empty() {
                    snapshot::save(home, &out).await?;
                } else {
                    sealed::save(home, &out, &recipient).await?;
                }
            }
            Self::Restore {
                snapshot,
                new_home,
                identity,
            } => {
                if let Some(identity) = identity {
                    sealed::restore(&snapshot, &identity, &new_home).await?;
                } else {
                    ensure!(
                        !snapshot.join(sealed::MARKER).try_exists()?
                            && !snapshot.join(sealed::PAYLOAD).try_exists()?,
                        "Encrypted snapshots require --identity"
                    );
                    snapshot::restore(&snapshot, &new_home).await?;
                }
            }
            Self::Backup { bucket, recipient } => {
                let generation = hub::backup(home, &bucket, &recipient).await?;
                println!("{generation}");
            }
            Self::Recover {
                bucket,
                generation,
                new_home,
                identity,
            } => {
                hub::recover(&bucket, &generation, &identity, &new_home).await?;
            }
            Self::ExportTrace {
                thread_id,
                trace_id,
                out,
            } => {
                trace::export(home, &thread_id, &trace_id, &out).await?;
            }
            Self::UploadTrace {
                file,
                dataset,
                reviewed_sha256,
            } => {
                let reviewed = trace::review(&file, &reviewed_sha256)?;
                hub::upload_trace(&dataset, &reviewed)?;
            }
        }
        Ok(())
    }
}

fn staging(parent: &Path) -> Result<TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".agora-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    Ok(builder.tempdir_in(parent)?)
}

fn destination_parent(path: &Path) -> Result<PathBuf> {
    ensure!(
        matches!(path.symlink_metadata(), Err(err) if err.kind() == std::io::ErrorKind::NotFound),
        "Need a new destination; refusing to overwrite {}",
        path.display()
    );
    let parent = path.parent().context("Expected a destination name")?;
    Ok(if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    }
    .canonicalize()?)
}

fn private_file(path: &Path) -> Result<File> {
    let mut opts = File::options();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    Ok(opts.open(path)?)
}

fn publish(out: &Path, files: &[(&Path, &str)]) -> Result<()> {
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.create(out)?;
    for (source, name) in files {
        File::open(source)?.sync_all()?;
        fs::hard_link(source, out.join(name))?;
    }
    #[cfg(unix)]
    File::open(out)?.sync_all()?;
    Ok(())
}
