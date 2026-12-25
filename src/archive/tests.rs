use super::{sealed, snapshot, trace};
use crate::{Actor, dispatch};
use anyhow::Result;
use serde_json::json;
use sqlx::{
    Connection,
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
};
use std::{fs, path::Path, process::Command};
use tempfile::tempdir;

async fn workspace(home: &Path) -> Result<(sqlx::SqlitePool, Actor)> {
    fs::write(home.join("owner.token"), crate::id())?;
    let pool = crate::open(&home.join("agora.db")).await?;
    sqlx::query("INSERT INTO threads VALUES ('t','before',1)")
        .execute(&pool)
        .await?;
    let owner = sqlx::query_as("SELECT id,name,thread FROM actors WHERE id='owner'")
        .fetch_one(&pool)
        .await?;
    Ok((pool, owner))
}

#[tokio::test]
async fn restore_preserves_committed_cutoff_but_not_access_or_spending() -> Result<()> {
    let root = tempdir()?;
    let home = root.path();
    let (pool, owner) = workspace(home).await?;
    let agent = dispatch(
        &pool,
        &owner,
        "enroll",
        json!({
            "nonce":"one", "thread":"t", "name":"worker", "topics":["job"]
        }),
    )
    .await?;
    let key = agent["token"].as_str().unwrap();
    let worker = crate::identity::authenticate(&pool, &[], key).await?;
    let lease = dispatch(
        &pool,
        &worker,
        "register",
        json!({
            "nonce":"two", "thread":"t", "session":"s", "harness":"test"
        }),
    )
    .await?;
    let request = dispatch(
        &pool,
        &owner,
        "send",
        json!({
            "nonce":"three", "thread":"t", "kind":"request", "topic":"job", "body":"run it"
        }),
    )
    .await?;
    dispatch(
        &pool,
        &worker,
        "claim",
        json!({
            "nonce":"four", "thread":"t", "id":request["id"], "connection":lease["connection"]
        }),
    )
    .await?;
    dispatch(
        &pool,
        &owner,
        "budget",
        json!({
            "nonce":"five", "thread":"t", "limit_micros":100, "expires_at":crate::now()+60_000,
            "max_actions":2, "max_parallel":1
        }),
    )
    .await?;
    let archive = home.join("archive");
    let restored = home.join("restored");
    let mut uncommitted = pool.begin().await?;
    sqlx::query("UPDATE threads SET title='after'")
        .execute(&mut *uncommitted)
        .await?;
    snapshot::save(home, &archive).await?;
    uncommitted.commit().await?;
    assert!(snapshot::save(home, &archive).await.is_err());
    let data = fs::read(archive.join("snapshot.sqlite"))?;
    let owner_token = fs::read(home.join("owner.token"))?;
    for secret in [owner_token.as_slice(), key.as_bytes()] {
        assert!(!data.windows(secret.len()).any(|bytes| bytes == secret));
    }
    snapshot::restore(&archive, &restored).await?;
    assert!(snapshot::restore(&archive, &restored).await.is_err());
    assert!(!restored.join("owner.token").exists());
    let copy = crate::open(&restored.join("agora.db")).await?;
    assert!(
        crate::identity::authenticate(&copy, &[], key)
            .await
            .is_err()
    );
    assert!(crate::identity::authenticate(&pool, &[], key).await.is_ok());
    let mut db = copy.acquire().await?;
    crate::identity::expire(&mut db, true).await?;
    let blocked: bool = sqlx::query_scalar("SELECT paused FROM workspace_policy")
        .fetch_one(&mut *db)
        .await?;
    assert!(blocked);
    let (title, paused, status): (String, bool, String) = sqlx::query_as(
        "SELECT title,paused,status FROM threads JOIN budgets ON budgets.thread=threads.id
         JOIN messages ON messages.thread=threads.id",
    )
    .fetch_one(&mut *db)
    .await?;
    assert_eq!(title, "before");
    assert!(paused);
    assert_eq!(status, "uncertain");
    Ok(())
}

#[tokio::test]
async fn restore_requires_a_credential_free_local_worker() -> Result<()> {
    let root = tempdir()?;
    let home = root.path();
    let (pool, owner) = workspace(home).await?;
    dispatch(
        &pool,
        &owner,
        "worker",
        json!({"thread":"t","nonce":"enable","enabled":true}),
    )
    .await?;
    let valid = home.join("valid");
    snapshot::save(home, &valid).await?;
    let restored = home.join("restored");
    snapshot::restore(&valid, &restored).await?;
    let copy = crate::open(&restored.join("agora.db")).await?;
    let disabled: bool =
        sqlx::query_scalar("SELECT NOT enabled FROM local_workers WHERE thread='t'")
            .fetch_one(&copy)
            .await?;
    assert!(disabled);
    sqlx::query("UPDATE actors SET token_hash=zeroblob(32) WHERE harness='local'")
        .execute(&pool)
        .await?;
    let invalid = home.join("invalid");
    snapshot::save(home, &invalid).await?;
    let rejected = home.join("rejected");
    assert!(snapshot::restore(&invalid, &rejected).await.is_err());
    assert!(!rejected.exists());
    Ok(())
}

#[tokio::test]
async fn restore_rejects_missing_marker_corruption_and_rehashed_schema_changes() -> Result<()> {
    let root = tempdir()?;
    let home = root.path();
    let (_pool, _owner) = workspace(home).await?;
    let archive = home.join("archive");
    let restored = home.join("restored");
    snapshot::save(home, &archive).await?;
    let marker = archive.join("manifest.json");
    let data = archive.join("snapshot.sqlite");
    let original = fs::read(&marker)?;
    fs::remove_file(&marker)?;
    assert!(snapshot::restore(&archive, &restored).await.is_err());
    assert!(!restored.exists());
    fs::write(&marker, original)?;
    let options = SqliteConnectOptions::new()
        .filename(&data)
        .journal_mode(SqliteJournalMode::Delete);
    let mut changed = crate::Db::connect_with(&options).await?;
    sqlx::query("CREATE TRIGGER unexpected AFTER UPDATE ON actors BEGIN DELETE FROM budgets; END")
        .execute(&mut changed)
        .await?;
    changed.close().await?;
    assert!(snapshot::restore(&archive, &restored).await.is_err());
    assert!(!restored.exists());
    fs::remove_file(&marker)?;
    snapshot::Manifest::for_file(&data)?.write(&marker)?;
    let err = snapshot::restore(&archive, &restored).await.unwrap_err();
    assert!(err.to_string().contains("schema"));
    assert!(!restored.exists());
    Ok(())
}

#[tokio::test]
async fn trace_review_binds_exact_bytes_and_never_overwrites() -> Result<()> {
    let root = tempdir()?;
    let home = root.path();
    let (pool, owner) = workspace(home).await?;
    let session = "{\"type\":\"session\",\"harness\":\"omp\",\"id\":\"s\"}\n{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}\n";
    let saved = dispatch(
        &pool,
        &owner,
        "trace",
        json!({
            "nonce":"trace", "thread":"t", "title":"local only", "jsonl":session
        }),
    )
    .await?;
    let id = saved["id"].as_str().unwrap();
    let out = home.join("trace.jsonl");
    trace::export(home, "t", id, &out).await?;
    let reviewed = snapshot::Manifest::for_file(&out)?.sha256;
    assert_eq!(trace::review(&out, &reviewed)?, session);
    let changed = session.replace("hello", "secret");
    fs::write(&out, &changed)?;
    assert!(trace::review(&out, &reviewed).is_err());
    assert!(trace::export(home, "t", id, &out).await.is_err());
    assert_eq!(fs::read_to_string(out)?, changed);
    Ok(())
}

#[tokio::test]
#[ignore = "requires age and age-keygen in PATH; no network"]
async fn age_roundtrip() -> Result<()> {
    let root = tempdir()?;
    let home = root.path();
    let (_pool, _) = workspace(home).await?;
    let identity = home.join("identity");
    let generated = Command::new("age-keygen")
        .arg("-o")
        .arg(&identity)
        .output()?;
    assert!(generated.status.success());
    let public = Command::new("age-keygen")
        .arg("-y")
        .arg(&identity)
        .output()?;
    assert!(public.status.success());
    let recipient = String::from_utf8(public.stdout)?.trim().to_owned();
    let store = home.join("encrypted");
    sealed::save(home, &store, &[recipient]).await?;
    let mut names = fs::read_dir(&store)?
        .map(|entry| entry.map(|file| file.file_name()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.sort();
    assert_eq!(names, ["manifest.age", "snapshot.age"]);
    let restored = home.join("restored");
    let payload = store.join("snapshot.age");
    let generation = snapshot::Manifest::for_file(&payload)?.sha256;
    sealed::restore(&store, &identity, &restored).await?;
    assert!(!store.join("snapshot.sqlite").exists());
    assert!(!store.join("manifest.json").exists());
    let rejected = home.join("rejected");
    let pinned = home.join("pinned");
    for expected in ["wrong", &generation] {
        let copy = tempfile::tempdir_in(home)?;
        for name in ["manifest.age", "snapshot.age"] {
            fs::copy(store.join(name), copy.path().join(name))?;
        }
        let result = sealed::unseal(copy.path(), Some(expected), &identity, &pinned).await;
        if expected == generation {
            result?;
        } else {
            assert!(result.unwrap_err().to_string().contains("generation"));
            assert!(!pinned.exists());
        }
    }
    fs::write(&payload, "interrupted")?;
    assert!(sealed::restore(&store, &identity, &rejected).await.is_err());
    assert!(!rejected.exists());
    let pool = crate::open(&restored.join("agora.db")).await?;
    let title: String = sqlx::query_scalar("SELECT title FROM threads")
        .fetch_one(&pool)
        .await?;
    assert_eq!(title, "before");
    Ok(())
}
