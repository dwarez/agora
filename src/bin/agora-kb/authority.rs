use super::{digest, journal};
use agora::{
    Db,
    memory::{Document, append, validate_path},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::Path,
};
use tempfile::NamedTempFile;

fn stage_marker(state: &Path, value: &str) -> Result<NamedTempFile> {
    let mut tmp = NamedTempFile::new_in(state.parent().unwrap())?;
    writeln!(tmp, "{value}")?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

pub(super) fn publish(state: &Path, tmp: NamedTempFile) -> Result<()> {
    tmp.persist(state)?;
    File::open(state.parent().unwrap())?.sync_all()?;
    Ok(())
}

async fn heads(db: &mut Db) -> Result<Vec<Document>> {
    let rows: Vec<Document> = sqlx::query_as("SELECT * FROM memory WHERE current AND NOT deleted AND thread IS NULL AND collection='personal' ORDER BY path").fetch_all(db).await?;
    ensure!(!rows.is_empty(), "No private collection");
    for row in &rows {
        validate_path(&row.path)?;
        ensure!(
            row.path.ends_with(".md")
                && matches!(row.kind.as_str(), "note" | "guide" | "journal" | "decision"),
            "Unexpected private file type"
        );
    }
    Ok(rows)
}

pub(super) async fn activate(
    db: &mut Db,
    state: &Path,
    input: &str,
) -> Result<(usize, NamedTempFile)> {
    ensure!(
        matches!(state.symlink_metadata(), Err(err) if err.kind() == std::io::ErrorKind::NotFound),
        "Authority already set or inaccessible"
    );
    let report: Value = serde_json::from_str(input)?;
    ensure!(
        report["collection"] == "personal" && report["visibility"] == "private",
        "Expected private personal audit"
    );
    let mut reviewed = BTreeMap::new();
    for item in report["items"].as_array().context("Expected audit items")? {
        ensure!(
            reviewed
                .insert(item["path"].as_str().context("Missing path")?, item)
                .is_none(),
            "Duplicate path"
        );
    }
    let rows = heads(db).await?;
    ensure!(
        rows.len() == reviewed.len(),
        "Collection changed since review"
    );
    for old in &rows {
        let item = reviewed
            .remove(old.path.as_str())
            .context("Unexpected path")?;
        let hash = digest(&old.body);
        ensure!(
            item["revision"] == old.revision && item["kind"] == old.kind && item["sha256"] == hash,
            "Head changed since review"
        );
        if old.actor == "owner" && old.origin.is_none() && old.meta["sha256"] == hash {
            continue;
        }
        ensure!(
            old.actor == "owner:import" && old.origin.as_ref() == Some(&hash),
            "Not an intact import"
        );
        let mut native = old.clone();
        native.actor = "owner".into();
        native.origin = None;
        native.meta["sha256"] = json!(hash);
        if old.kind == "journal" {
            journal::seal(&native.body, &mut native.meta)?;
        }
        append(db, Some(old), &native).await?;
    }
    // Check that the marker can be written before committing the adoption.
    let parent = state.parent().unwrap();
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)
        .context("Cannot create ~/.local/state/agora-kb")?;
    let dir = parent.symlink_metadata()?;
    ensure!(
        dir.is_dir() && dir.permissions().mode() & 0o077 == 0,
        "Use a private directory for ~/.local/state/agora-kb (mode 0700)"
    );
    Ok((rows.len(), stage_marker(state, "sql")?))
}

fn compare(root: &Path, docs: &[Document]) -> Result<()> {
    fn count(dir: &Path) -> Result<usize> {
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "Expected a recovery directory"
        );
        let mut files = 0;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            ensure!(kind.is_file() || kind.is_dir(), "Unexpected recovery file");
            files += if kind.is_dir() {
                count(&entry.path())?
            } else {
                1
            };
        }
        Ok(files)
    }
    ensure!(count(root)? == docs.len(), "Recovery file set changed");
    for doc in docs {
        ensure!(
            fs::read(root.join(&doc.path))? == doc.body.as_bytes(),
            "Recovery copy changed; reconcile before resuming"
        );
    }
    Ok(())
}

pub(super) async fn rollback(db: &mut Db, state: &Path, dest: &Path) -> Result<Value> {
    let path = dest.to_str().context("Non-UTF8 destination")?;
    ensure!(
        dest.is_absolute() && !path.chars().any(char::is_control) && path.trim() == path,
        "Use an absolute recovery path"
    );
    let docs = heads(db).await?;
    let stage = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(dest.parent().context("Invalid destination")?)?;
    for doc in &docs {
        let file = stage.path().join(&doc.path);
        fs::create_dir_all(file.parent().unwrap())?;
        let mut out = File::create_new(file)?;
        out.write_all(doc.body.as_bytes())?;
        out.sync_all()?;
    }
    compare(stage.path(), &docs)?;
    let marker = stage_marker(state, path)?;
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        stage.path(),
        rustix::fs::CWD,
        dest,
        rustix::fs::RenameFlags::NOREPLACE,
    )?;
    publish(state, marker)?;
    Ok(json!({"authority":"recovery", "documents":docs.len()}))
}

pub(super) async fn resume(db: &mut Db, state: &Path) -> Result<Value> {
    let value = fs::read_to_string(state)?;
    let dir = Path::new(value.trim_end());
    ensure!(dir.is_absolute(), "No recovery in progress");
    let docs = heads(db).await?;
    compare(dir, &docs)?;
    publish(state, stage_marker(state, "sql")?)?;
    Ok(json!({"authority":"sql", "documents":docs.len()}))
}
