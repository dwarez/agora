use super::{destination_parent, private_file, publish, sealed, staging};
use crate::{Db, SCHEMAS, apply_schemas};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{Connection, sqlite::SqliteConnectOptions};
use std::{fs::File, io, path::Path};

pub(super) const SNAPSHOT: &str = "snapshot.sqlite";
pub(super) const MANIFEST: &str = "manifest.json";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    version: u8,
    bytes: u64,
    pub sha256: String,
}

impl Manifest {
    pub fn for_file(path: &Path) -> Result<Self> {
        let mut digest = Sha256::new();
        let bytes = io::copy(&mut File::open(path)?, &mut digest)?;
        Ok(Self {
            version: 1,
            bytes,
            sha256: format!("{:x}", digest.finalize()),
        })
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        Ok(serde_json::to_writer(private_file(path)?, self)?)
    }

    pub fn read(path: &Path) -> Result<Self> {
        let file = File::open(path).context("Missing completion manifest")?;
        ensure!(file.metadata()?.len() <= 4096, "Oversized archive manifest");
        Ok(serde_json::from_reader(file)?)
    }

    pub fn verify(&self, path: &Path) -> Result<()> {
        ensure!(
            *self == Self::for_file(path)?,
            "Wrong archive version, size or SHA-256"
        );
        Ok(())
    }
}

pub(super) fn source(home: &Path) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(home.join("agora.db"))
        .read_only(true)
        .pragma("trusted_schema", "OFF")
}

async fn schema(db: &mut Db) -> Result<Vec<(String, String, String, Option<String>)>> {
    Ok(
        sqlx::query_as("SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name")
            .fetch_all(db)
            .await?,
    )
}

async fn validate(db: &mut Db) -> Result<usize> {
    let app: i64 = sqlx::query_scalar("PRAGMA application_id")
        .fetch_one(&mut *db)
        .await?;
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *db)
        .await?;
    ensure!(
        app == 1095192402 && (1..=SCHEMAS.len() as i64).contains(&version),
        "Unsupported Agora snapshot"
    );

    let mut reference = Db::connect("sqlite::memory:").await?;
    apply_schemas(&mut reference, 0..version as usize).await?;
    ensure!(
        schema(db).await? == schema(&mut reference).await?,
        "Unexpected Agora schema"
    );
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut *db)
        .await?;
    ensure!(integrity == "ok", "SQLite integrity check failed");
    ensure!(
        sqlx::query("PRAGMA foreign_key_check")
            .fetch_optional(&mut *db)
            .await?
            .is_none(),
        "SQLite foreign key check failed"
    );
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM actors WHERE id='owner' AND thread IS NULL AND token_hash IS NULL AND revoked=0)
         AND NOT EXISTS(SELECT 1 FROM receipts WHERE op='enroll' AND response<>'')",
    ).fetch_one(&mut *db).await?;
    ensure!(valid, "Unsafe credential state in snapshot");
    Ok(version as usize)
}

pub(super) async fn capture(home: &Path, path: &Path) -> Result<()> {
    let mut live = Db::connect_with(&source(home))
        .await
        .context("Cannot open Agora workspace")?;
    private_file(path)?;
    sqlx::query("VACUUM INTO ?")
        .bind(path.to_str().context("Expected a UTF-8 snapshot path")?)
        .execute(&mut live)
        .await?;
    live.close().await?;
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .immutable(true)
        .read_only(true)
        .pragma("trusted_schema", "OFF");
    let mut db = Db::connect_with(&opts).await?;
    validate(&mut db).await?;
    db.close().await?;
    Ok(())
}

pub(super) async fn save(home: &Path, out: &Path) -> Result<()> {
    let stage = staging(&destination_parent(out)?)?;
    let data = stage.path().join(SNAPSHOT);
    let manifest = stage.path().join(MANIFEST);
    capture(home, &data).await?;
    Manifest::for_file(&data)?.write(&manifest)?;
    publish(out, &[(&data, SNAPSHOT), (&manifest, MANIFEST)])
}

fn extract(snapshot: &Path, identity: Option<&Path>, dir: &Path, quiet: bool) -> Result<()> {
    if let Some(identity) = identity {
        return sealed::extract(snapshot, identity, dir, quiet);
    }
    ensure!(
        !snapshot.join(sealed::MARKER).try_exists()?
            && !snapshot.join(sealed::PAYLOAD).try_exists()?,
        "Encrypted snapshots require --identity"
    );
    let data = dir.join(SNAPSHOT);
    let manifest = Manifest::read(&snapshot.join(MANIFEST))?;
    io::copy(
        &mut File::open(snapshot.join(SNAPSHOT))?,
        &mut private_file(&data)?,
    )?;
    manifest.verify(&data)
}

pub(super) async fn restore(snapshot: &Path, identity: Option<&Path>, out: &Path) -> Result<()> {
    let stage = staging(&destination_parent(out)?)?;
    extract(snapshot, identity, stage.path(), false)?;
    install(&stage.path().join(SNAPSHOT), out).await
}

pub(super) async fn verify(snapshot: &Path, identity: Option<&Path>) -> Result<serde_json::Value> {
    let stage = staging(&std::env::temp_dir())?;
    // Do not echo malformed manifest fields or database contents in diagnostics.
    extract(snapshot, identity, stage.path(), true).map_err(|_| {
        anyhow::anyhow!(
            "Cannot verify snapshot files; check the manifest, payload and age identity"
        )
    })?;
    let (mut db, version) = prepare(&stage.path().join(SNAPSHOT))
        .await
        .map_err(|_| anyhow::anyhow!("Snapshot database validation or migration failed"))?;
    let (threads, messages, facts, traces, documents, revisions): (i64, i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM threads), (SELECT count(*) FROM messages),
                (SELECT count(*) FROM facts), (SELECT count(*) FROM traces),
                (SELECT count(*) FROM memory WHERE current=1 AND deleted=0), (SELECT count(*) FROM memory)",
    )
    .fetch_one(&mut db)
    .await?;
    db.close().await?;
    stage.close()?;
    Ok(serde_json::json!({
        "ok": true, "schema_version": version, "threads": threads,
        "messages": messages, "facts": facts, "traces": traces,
        "documents":documents,"memory_revisions":revisions
    }))
}

pub(super) async fn install(data: &Path, out: &Path) -> Result<()> {
    let (db, _) = prepare(data).await?;
    db.close().await?;
    publish(out, &[(data, "agora.db")])
}

async fn prepare(data: &Path) -> Result<(Db, usize)> {
    let opts = SqliteConnectOptions::new()
        .filename(data)
        .pragma("trusted_schema", "OFF");
    let mut db = Db::connect_with(&opts).await?;
    let version = validate(&mut db).await?;
    sqlx::query("PRAGMA journal_mode=DELETE")
        .execute(&mut db)
        .await?;
    let mut tx = db.begin().await?;
    apply_schemas(&mut tx, version..SCHEMAS.len()).await?;
    let invalid_worker: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM local_workers w JOIN actors a ON a.id=w.actor
           WHERE a.thread IS NOT w.thread OR a.name<>? OR a.token_hash IS NOT NULL OR a.revoked<>0)",
    )
    .bind(crate::worker::NAME)
    .fetch_one(&mut *tx)
    .await?;
    ensure!(!invalid_worker, "Invalid local worker identity in snapshot");
    sqlx::query("UPDATE local_workers SET enabled=0")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE local_runs SET status='released' WHERE status='queued'")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE actors SET token_hash=NULL,
            revoked=NOT EXISTS(SELECT 1 FROM local_workers w WHERE w.actor=actors.id)
         WHERE id <> 'owner'",
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM memory_access")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM candidates")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE workspace_policy SET paused=1,revision=revision+1")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE budgets SET paused=1,revision=revision+1")
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((db, version))
}
