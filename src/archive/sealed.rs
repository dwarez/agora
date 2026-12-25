use super::{
    destination_parent, private_file, publish,
    snapshot::{self, MANIFEST, Manifest, SNAPSHOT},
    staging,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
    process::Command,
};

pub(super) const PAYLOAD: &str = "snapshot.age";
pub(super) const MARKER: &str = "manifest.age";

fn age(mut command: Command, input: &Path, output: &Path) -> Result<()> {
    let status = command
        .env_remove("HF_TOKEN")
        .env_remove("AGORA_TOKEN")
        .stdin(File::open(input)?)
        .stdout(private_file(output)?)
        .status()
        .context("Cannot run age; install the age CLI")?;
    ensure!(
        status.success(),
        "age failed; check the recipient or identity"
    );
    Ok(())
}

fn encrypt(input: &Path, output: &Path, recipients: &[String]) -> Result<()> {
    let mut command = Command::new("age");
    command.arg("--encrypt");
    for recipient in recipients {
        ensure!(
            recipient.starts_with("age1") && recipient.bytes().all(|c| c.is_ascii_alphanumeric()),
            "Expected a native age public recipient"
        );
        command.arg("--recipient").arg(recipient);
    }
    age(command, input, output)?;
    const MAGIC: &[u8] = b"age-encryption.org/v1\n";
    let mut header = [0; MAGIC.len()];
    File::open(output)?.read_exact(&mut header)?;
    ensure!(header == MAGIC, "Refusing to publish non-age data");
    Ok(())
}

fn decrypt(input: &Path, output: &Path, identity: &Path, quiet: bool) -> Result<()> {
    let mut command = Command::new("age");
    if quiet {
        command.stderr(std::process::Stdio::null());
    }
    command
        .args(["--decrypt", "--identity"])
        .arg(identity.canonicalize()?);
    age(command, input, output)
}

pub(super) async fn seal(home: &Path, dir: &Path, recipients: &[String]) -> Result<Manifest> {
    let plain = staging(&std::env::temp_dir())?;
    let data = plain.path().join(SNAPSHOT);
    snapshot::capture(home, &data).await?;
    let payload = dir.join(PAYLOAD);
    encrypt(&data, &payload, recipients)?;
    let manifest = Manifest::for_file(&payload)?;
    let json = plain.path().join(MANIFEST);
    manifest.write(&json)?;
    encrypt(&json, &dir.join(MARKER), recipients)?;
    plain.close()?;
    Ok(manifest)
}

pub(super) async fn save(home: &Path, out: &Path, recipients: &[String]) -> Result<()> {
    let stage = staging(&destination_parent(out)?)?;
    let dir = stage.path();
    seal(home, dir, recipients).await?;
    publish(
        out,
        &[(&dir.join(PAYLOAD), PAYLOAD), (&dir.join(MARKER), MARKER)],
    )
}

pub(super) async fn unseal(
    dir: &Path,
    generation: Option<&str>,
    identity: &Path,
    out: &Path,
) -> Result<()> {
    decrypt_snapshot(dir, generation, identity, false)?;
    snapshot::install(&dir.join(SNAPSHOT), out).await
}

fn decrypt_snapshot(
    dir: &Path,
    generation: Option<&str>,
    identity: &Path,
    quiet: bool,
) -> Result<()> {
    let json = dir.join(MANIFEST);
    decrypt(&dir.join(MARKER), &json, identity, quiet)?;
    let manifest = Manifest::read(&json)?;
    if let Some(generation) = generation {
        ensure!(
            manifest.sha256 == generation,
            "Archive does not match the requested generation"
        );
    }
    let payload = dir.join(PAYLOAD);
    manifest.verify(&payload)?;
    decrypt(&payload, &dir.join(SNAPSHOT), identity, quiet)
}

pub(super) fn extract(source: &Path, identity: &Path, dir: &Path, quiet: bool) -> Result<()> {
    fs::copy(source.join(MARKER), dir.join(MARKER))
        .context("Cannot read manifest.age; omit --identity for a plaintext snapshot")?;
    fs::copy(source.join(PAYLOAD), dir.join(PAYLOAD))
        .context("Cannot read snapshot.age; incomplete encrypted snapshot")?;
    decrypt_snapshot(dir, None, identity, quiet)
}
