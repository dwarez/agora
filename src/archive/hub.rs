use super::{
    destination_parent, private_file,
    sealed::{self, MARKER, PAYLOAD},
    snapshot::Manifest,
    staging,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn hf() -> Command {
    let mut command = Command::new("hf");
    command.env_remove("AGORA_TOKEN").stdin(Stdio::null());
    command
}

fn valid_id(id: &str) -> bool {
    let Some((namespace, name)) = id.split_once('/') else {
        return false;
    };
    [namespace, name].iter().all(|part| {
        !part.is_empty()
            && !part.starts_with(['-', '.'])
            && !part.ends_with(['-', '.'])
            && part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    })
}

fn check_info(id: &str, data: &[u8]) -> Result<()> {
    #[derive(Deserialize)]
    struct Info {
        id: String,
        private: bool,
    }
    let info: Info = serde_json::from_slice(data).context("Cannot verify HF visibility")?;
    ensure!(
        info.private && info.id == id,
        "Expected the exact private HF resource {id}"
    );
    Ok(())
}

fn require_private(kind: &str, id: &str) -> Result<()> {
    ensure!(valid_id(id), "Expected namespace/name");
    let mut command = hf();
    command.args([kind, "info", id, "--json"]);
    if kind == "datasets" {
        command.args(["--expand", "private"]);
    }
    let output = command
        .output()
        .context("Cannot run hf; install the Hugging Face CLI")?;
    ensure!(
        output.status.success(),
        "Cannot inspect {id}; check hf login, name and permissions"
    );
    check_info(id, &output.stdout)
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    let status = hf()
        .arg("cp")
        .arg(from)
        .arg(to)
        .arg("--quiet")
        .stdout(Stdio::null())
        .status()?;
    ensure!(
        status.success(),
        "hf cp failed: {} to {}",
        from.display(),
        to.display()
    );
    Ok(())
}

fn remote(bucket: &str, generation: &str) -> Result<String> {
    ensure!(
        generation.len() == 64
            && generation
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f')),
        "Expected a 64-digit lowercase generation hash"
    );
    Ok(format!("hf://buckets/{bucket}/agora/v1/{generation}"))
}

pub(super) async fn backup(home: &Path, bucket: &str, recipients: &[String]) -> Result<String> {
    require_private("buckets", bucket)?;
    let stage = staging(&std::env::temp_dir())?;
    let dir = stage.path();
    let manifest = sealed::seal(home, dir, recipients).await?;
    let prefix = remote(bucket, &manifest.sha256)?;
    let marker = Manifest::for_file(&dir.join(MARKER))?;
    for (name, expected) in [(PAYLOAD, &manifest), (MARKER, &marker)] {
        let uri = format!("{prefix}/{name}");
        let readback = dir.join("readback");
        copy(&dir.join(name), Path::new(&uri))?;
        copy(Path::new(&uri), &readback)?;
        expected.verify(&readback)?;
        fs::remove_file(readback)?;
    }
    Ok(manifest.sha256)
}

pub(super) async fn recover(
    bucket: &str,
    generation: &str,
    identity: &Path,
    out: &Path,
) -> Result<()> {
    let stage = staging(&destination_parent(out)?)?;
    let prefix = remote(bucket, generation)?;
    require_private("buckets", bucket)?;
    for name in [MARKER, PAYLOAD] {
        copy(
            Path::new(&format!("{prefix}/{name}")),
            &stage.path().join(name),
        )?;
    }
    sealed::unseal(stage.path(), Some(generation), identity, out).await
}

pub(super) fn upload_trace(dataset: &str, reviewed: &str) -> Result<()> {
    let stage = staging(&std::env::temp_dir())?;
    let file = "reviewed.jsonl";
    private_file(&stage.path().join(file))?.write_all(reviewed.as_bytes())?;
    let remote = format!("sessions/{}.jsonl", crate::id());
    require_private("datasets", dataset)?;
    let status = hf()
        .current_dir(stage.path())
        .args([
            "upload",
            dataset,
            file,
            &remote,
            "--repo-type",
            "dataset",
            "--private",
        ])
        .status()?;
    ensure!(status.success(), "Trace upload failed");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_and_destination_fail_closed() {
        for name in [
            "-flag/repo",
            "u/../repo",
            "u/",
            "u/repo/file",
            "u/a b",
            "u/name?revision=main",
        ] {
            assert!(!valid_id(name));
        }
        assert!(remote("u/repo", "../wrong").is_err());
        for info in [
            r#"{"id":"u/repo","private":false}"#,
            r#"{"id":"u/repo"}"#,
            r#"{"id":"u/redirect","private":true}"#,
            r#"{"id":"u/repo","private":"true"}"#,
        ] {
            assert!(check_info("u/repo", info.as_bytes()).is_err());
        }
    }
}
