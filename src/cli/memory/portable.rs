mod files;
mod manifest;
#[cfg(test)]
mod tests;

use agora::memory::Document;
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use manifest::{Counts, Manifest};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Row, SqlitePool};
use std::future::poll_fn;
use std::path::{Path, PathBuf};

#[derive(clap::Subcommand)]
pub(in crate::cli) enum Portable {
    /// Hash the actual current files in one private collection without reading the source directory
    Audit {
        #[arg(long)]
        collection: String,
    },
    /// Export all private and shared memory, including history, as plaintext in a new directory
    Export { dest: PathBuf },
    /// Check a plaintext memory export offline without opening the workspace
    Verify { dest: PathBuf },
}

impl Portable {
    pub(super) fn offline(&self) -> bool {
        matches!(self, Self::Verify { .. })
    }

    pub(super) async fn run(self, pool: Option<&SqlitePool>) -> Result<Value> {
        match self {
            Self::Audit { collection } => {
                audit(pool.context("Expected an owner workspace")?, &collection).await
            }
            Self::Export { dest } => {
                export(pool.context("Expected an owner workspace")?, &dest).await
            }
            Self::Verify { dest } => Manifest::verify(&files::directory(&dest)?),
        }
    }
}

async fn audit(pool: &SqlitePool, collection: &str) -> Result<Value> {
    ensure!(
        !collection.trim().is_empty(),
        "Specify a named private collection"
    );
    let mut rows = sqlx::query("SELECT path,kind,revision,body FROM memory WHERE thread IS NULL AND collection=? AND current=1 AND deleted=0 ORDER BY path")
        .bind(collection).fetch(pool);
    let mut items = Vec::new();
    while let Some(row) = poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let kind: &str = row.try_get("kind")?;
        let text: &str = row.try_get("body")?;
        let decoded;
        let bytes = if kind == "attachment" {
            decoded = STANDARD.decode(text)?;
            decoded.as_slice()
        } else {
            text.as_bytes()
        };
        items.push(json!({
            "path":row.try_get::<&str,_>("path")?, "kind":kind,
            "revision":row.try_get::<i64,_>("revision")?,
            "bytes":bytes.len(),"sha256":format!("{:x}", Sha256::digest(bytes)),
        }));
    }
    ensure!(
        !items.is_empty(),
        "No current files in this private collection"
    );
    let mut report = json!({"collection":collection,"visibility":"private"});
    report["items"] = Value::Array(items);
    Ok(report)
}

async fn export(pool: &SqlitePool, dest: &Path) -> Result<Value> {
    let stage = files::Stage::new(dest)?;
    let mut tx = pool.begin().await?;
    let counts = sqlx::query_as::<_, Counts>(
        "SELECT count(*) AS revisions,
          count(*) FILTER (WHERE current AND NOT deleted) AS documents,
          count(*) FILTER (WHERE current AND deleted) AS deleted,
          count(*) FILTER (WHERE current AND NOT deleted AND kind='attachment') AS attachments,
          count(*) FILTER (WHERE current AND NOT deleted AND kind='journal') AS journals,
          (SELECT count(*) FROM facts) AS fact_revisions,
          (SELECT count(*) FROM facts WHERE searchable IS NOT NULL) AS facts FROM memory",
    )
    .fetch_one(&mut *tx)
    .await?;
    let mut manifest = Manifest::new(counts);
    let mut names = files::Names::default();
    for query in [
        "SELECT * FROM memory WHERE seq > ? ORDER BY seq LIMIT 1",
        "SELECT seq,id,revision,thread,key AS path,'fact' AS kind,value AS body,actor,created_at,
          searchable IS NOT NULL AS current,0 AS deleted,'' AS collection,NULL AS origin,
          json_object('source',source) AS meta FROM facts WHERE seq > ? ORDER BY seq LIMIT 1",
    ] {
        let mut seq = 0;
        while let Some(doc) = sqlx::query_as::<_, Document>(query)
            .bind(seq)
            .fetch_optional(&mut *tx)
            .await?
        {
            seq = doc.seq;
            manifest.add(&stage.root, &mut names, doc)?;
        }
    }
    tx.commit().await?;
    drop(names);
    manifest.write(&stage.root)?;
    let report = Manifest::verify(&stage.root)?;
    ensure!(
        report["counts"] == serde_json::to_value(counts)?,
        "Incomplete export"
    );
    stage.publish(dest)?;
    Ok(report)
}
