mod files;
mod manifest;
#[cfg(test)]
mod tests;

use agora::memory::Document;
use anyhow::{Context, Result, ensure};
use manifest::{Counts, Manifest};
use serde_json::Value;
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};

#[derive(clap::Subcommand)]
pub(in crate::cli) enum Portable {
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
            Self::Export { dest } => {
                export(pool.context("Expected an owner workspace")?, &dest).await
            }
            Self::Verify { dest } => Manifest::verify(&files::directory(&dest)?),
        }
    }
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
