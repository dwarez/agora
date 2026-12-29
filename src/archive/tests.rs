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
async fn verify_migrates_only_a_private_copy_and_reports_original_version() -> Result<()> {
    let root = tempdir()?;
    let source = root.path();
    let data = source.join(snapshot::SNAPSHOT);
    let options = SqliteConnectOptions::new()
        .filename(&data)
        .create_if_missing(true);
    let mut db = crate::Db::connect_with(&options).await?;
    crate::apply_schemas(&mut db, 0..1).await?;
    sqlx::raw_sql(
        "INSERT INTO threads VALUES ('t','private',1);
         INSERT INTO messages(id,thread,actor,kind,topic,body,created_at,status)
            VALUES ('m','t','owner','event','topic','private',1,'published');
         INSERT INTO facts(id,thread,key,value,revision,actor,created_at)
            VALUES ('f','t','key','private',1,'owner',1);
         INSERT INTO traces(id,thread,title,actor,created_at,jsonl)
            VALUES ('s','t','private','owner',1,'private');",
    )
    .execute(&mut db)
    .await?;
    db.close().await?;
    let manifest = snapshot::Manifest::for_file(&data)?;
    manifest.write(&source.join(snapshot::MANIFEST))?;
    assert_eq!(
        snapshot::verify(source, None).await?,
        json!({"ok":true,"schema_version":1,"threads":1,"messages":1,"facts":1,"traces":1,"documents":0,"memory_revisions":0})
    );
    manifest.verify(&data)?;
    assert!(!source.join("agora.db").exists());
    Ok(())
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
    let source = dispatch(
        &pool,
        &owner,
        "create_thread",
        json!({"title":"Other","nonce":"other"}),
    )
    .await?;
    dispatch(
        &pool,
        &owner,
        "memory_access",
        json!({"thread":"t","source":source["id"],"action":"allow","nonce":"share"}),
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
    snapshot::restore(&archive, None, &restored).await?;
    assert!(snapshot::restore(&archive, None, &restored).await.is_err());
    assert!(!restored.join("owner.token").exists());
    let copy = crate::open(&restored.join("agora.db")).await?;
    assert!(
        crate::identity::authenticate(&copy, &[], key)
            .await
            .is_err()
    );
    assert!(crate::identity::authenticate(&pool, &[], key).await.is_ok());
    for (workspace, count) in [(&pool, 2), (&copy, 1)] {
        let sources = dispatch(workspace, &owner, "memory_sources", json!({"thread":"t"})).await?;
        assert_eq!(sources["threads"].as_array().unwrap().len(), count);
    }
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
    snapshot::restore(&valid, None, &restored).await?;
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
    assert!(snapshot::verify(&invalid, None).await.is_err());
    assert!(snapshot::restore(&invalid, None, &rejected).await.is_err());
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
    assert!(snapshot::restore(&archive, None, &restored).await.is_err());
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
    assert!(snapshot::verify(&archive, None).await.is_err());
    assert!(snapshot::restore(&archive, None, &restored).await.is_err());
    assert!(!restored.exists());
    fs::remove_file(&marker)?;
    snapshot::Manifest::for_file(&data)?.write(&marker)?;
    assert!(snapshot::verify(&archive, None).await.is_err());
    let err = snapshot::restore(&archive, None, &restored)
        .await
        .unwrap_err();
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
    let (source, owner) = workspace(home).await?;
    let note = dispatch(
        &source,
        &owner,
        "memory_save",
        json!({"path":"Brief.md","kind":"decision","body":"superseded","nonce":"decision"}),
    )
    .await?;
    dispatch(&source,&owner,"memory_save",json!({"path":"Brief.md","kind":"decision","body":"current evidence","nonce":"correct","id":note["id"],"expected":1})).await?;
    dispatch(
        &source,
        &owner,
        "memory_log",
        json!({"day":"2026-12-28","body":"handoff","nonce":"daily","thread":"t"}),
    )
    .await?;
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
    let wrong = home.join("wrong");
    let generated = Command::new("age-keygen").arg("-o").arg(&wrong).output()?;
    assert!(generated.status.success());
    assert!(snapshot::verify(&store, Some(&wrong)).await.is_err());
    assert!(snapshot::verify(&store, None).await.is_err());
    assert_eq!(
        snapshot::verify(&store, Some(&identity)).await?,
        json!({"ok":true,"schema_version":crate::SCHEMAS.len(),"threads":1,"messages":0,"facts":0,"traces":0,"documents":2,"memory_revisions":3})
    );
    snapshot::restore(&store, Some(&identity), &restored).await?;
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
    assert!(snapshot::verify(&store, Some(&identity)).await.is_err());
    assert!(
        snapshot::restore(&store, Some(&identity), &rejected)
            .await
            .is_err()
    );
    assert!(!rejected.exists());
    let pool = crate::open(&restored.join("agora.db")).await?;
    let current = dispatch(&pool, &owner, "memory_search", json!({"query":"evidence"})).await?;
    assert_eq!(current["items"][0]["id"], note["id"]);
    let old = dispatch(
        &pool,
        &owner,
        "memory_get",
        json!({"id":note["id"],"revision":1}),
    )
    .await?;
    assert_eq!(old["body"], "superseded");
    let shared = dispatch(&pool, &owner, "memory_search", json!({"thread":"t"})).await?;
    assert_eq!(shared["items"].as_array().unwrap().len(), 1);
    assert_eq!(shared["items"][0]["kind"], "journal");
    let title: String = sqlx::query_scalar("SELECT title FROM threads")
        .fetch_one(&pool)
        .await?;
    assert_eq!(title, "before");
    Ok(())
}
