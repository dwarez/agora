use super::{destination_parent, snapshot};
use crate::{Actor, dispatch, knowledge::sts};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::sqlite::SqlitePoolOptions;
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub(super) async fn export(home: &Path, thread: &str, id: &str, out: &Path) -> Result<()> {
    let parent = destination_parent(out)?;
    File::open(home.join("owner.token")).context("Local workspace owner access required")?;
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(snapshot::source(home))
        .await?;
    let owner: Actor =
        sqlx::query_as("SELECT id, name, thread FROM actors WHERE id='owner' AND revoked=0")
            .fetch_one(&pool)
            .await?;
    let trace = dispatch(&pool, &owner, "get_trace", json!({"thread":thread,"id":id})).await?;
    pool.close().await;
    let jsonl = trace["jsonl"].as_str().context("Missing trace content")?;
    sts::validate(jsonl)?;
    let mut file = NamedTempFile::new_in(parent)?;
    file.write_all(jsonl.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist_noclobber(out)?;
    Ok(())
}

pub(super) fn review(path: &Path, expected: &str) -> Result<String> {
    let mut jsonl = String::new();
    File::open(path)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_string(&mut jsonl)?;
    sts::validate(&jsonl)?;
    ensure!(
        format!("{:x}", Sha256::digest(jsonl.as_bytes())) == expected,
        "File does not match the reviewed SHA-256; review it again before upload"
    );
    Ok(jsonl)
}
