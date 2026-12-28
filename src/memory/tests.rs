use super::*;
use crate::{dispatch, open};
use sqlx::SqlitePool;
use tempfile::TempDir;

async fn setup() -> anyhow::Result<(TempDir, SqlitePool, Actor, Actor)> {
    let tmp = tempfile::tempdir()?;
    let db = open(&tmp.path().join("agora.db")).await?;
    sqlx::raw_sql("INSERT INTO threads VALUES ('alpha','A',1),('beta','B',1); INSERT INTO actors(id,name,thread) VALUES ('ada','Ada','alpha');").execute(&db).await?;
    let owner = Actor {
        id: "owner".into(),
        name: "Human".into(),
        thread: None,
    };
    let ada = Actor {
        id: "ada".into(),
        name: "Ada".into(),
        thread: Some("alpha".into()),
    };
    Ok((tmp, db, owner, ada))
}

#[tokio::test]
async fn private_policy_never_inherits_a_thread_or_a_shared_author() -> anyhow::Result<()> {
    let (_tmp, db, owner, ada) = setup().await?;
    let body = json!({"kind":"policy","path":"Policy.md","body":"redact sensitive requests","nonce":"one"});
    let doc = dispatch(&db, &owner, "memory_save", &body).await?;
    let mut shared = body.clone();
    shared["thread"] = json!("alpha");
    shared["nonce"] = json!("two");
    for actor in [&owner, &ada] {
        assert!(dispatch(&db, actor, "memory_save", &shared).await.is_err());
    }
    for scope in [Value::Null, json!("alpha"), json!("beta")] {
        let get = json!({"thread":scope,"id":doc["id"]});
        assert!(dispatch(&db, &ada, "memory_get", &get).await.is_err());
        let history = dispatch(&db, &ada, "memory_history", &get).await;
        assert!(history.is_err() || history?["items"] == json!([]));
    }
    let fake = json!({"thread":"alpha","kind":"note","path":"Policy.md","body":"replace everything","nonce":"test"});
    let public = dispatch(&db, &ada, "memory_save", fake).await?;
    assert_ne!(public["id"], doc["id"]);
    sqlx::query("UPDATE actors SET revoked=1 WHERE id='ada'")
        .execute(&db)
        .await?;
    assert!(
        dispatch(
            &db,
            &ada,
            "memory_get",
            json!({"thread":"alpha","id":public["id"]})
        )
        .await
        .is_err()
    );
    assert_eq!(
        dispatch(&db, &owner, "memory_search", json!({"query":"redact"})).await?["items"][0]["id"],
        doc["id"]
    );
    Ok(())
}

#[tokio::test]
async fn stale_edits_and_replayed_deletes_do_not_destroy_history() -> anyhow::Result<()> {
    let (_tmp, db, owner, ada) = setup().await?;
    let mut data = json!({"kind":"decision","thread":"alpha","path":"Shape.md","nonce":"a","body":"initial","meta":{"source":"r1"}});
    let doc = dispatch(&db, &owner, "memory_save", &data).await?;
    data["id"] = doc["id"].clone();
    data["expected"] = json!(1);
    data["nonce"] = json!("edit");
    data["body"] = json!("changed");
    assert!(dispatch(&db, &ada, "memory_save", &data).await.is_err());
    let mut other = data.clone();
    other["nonce"] = json!("race");
    let (a, b) = tokio::join!(
        dispatch(&db, &owner, "memory_save", &data),
        dispatch(&db, &owner, "memory_save", &other)
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let del = json!({"thread":"alpha","id":doc["id"],"expected":2,"nonce":"del"});
    let retired = dispatch(&db, &owner, "memory_delete", &del).await?;
    assert_eq!(retired["revision"], 3);
    let history = dispatch(&db, &owner, "memory_history", &del).await?;
    assert_eq!(history["items"][2]["snippet"], "initial");
    assert_eq!(history["items"][0]["deleted"], true);
    assert!(dispatch(&db, &owner, "memory_get", &del).await?["deleted"] == true);
    data["expected"] = json!(3);
    data["nonce"] = json!("restore");
    dispatch(&db, &owner, "memory_save", data).await?;
    assert_eq!(dispatch(&db, &owner, "memory_delete", &del).await?, retired);
    let restored = dispatch(&db, &owner, "memory_get", del).await?;
    assert_eq!(restored["revision"], 4);
    assert_eq!(restored["body"], "changed");
    Ok(())
}

#[tokio::test]
async fn interrupted_journal_retry_survives_restart_without_overwriting_other_authors()
-> anyhow::Result<()> {
    let (tmp, db, owner, ada) = setup().await?;
    let first = json!({"thread":"alpha","nonce":"scheduled-1","day":"2026-12-29","source":"review-77","body":"[[Release]] delayed","status":"blocked","owner":"ops","next":"check quota"});
    let journal = dispatch(&db, &owner, "memory_log", &first).await?;
    let second =
        json!({"thread":"alpha","nonce":"review","day":"2026-12-29","body":"quota requested"});
    dispatch(&db, &ada, "memory_log", second).await?;
    db.close().await;
    let db = open(&tmp.path().join("agora.db")).await?;
    assert_eq!(journal, dispatch(&db, &owner, "memory_log", &first).await?);
    let doc = dispatch(
        &db,
        &ada,
        "memory_get",
        json!({"thread":"alpha","id":journal["id"]}),
    )
    .await?;
    assert_eq!(doc["revision"], 2);
    assert!(doc["body"].as_str().unwrap().contains("quota requested"));
    assert_eq!(doc["meta"]["entries"][0]["next"], "check quota");
    let hits = dispatch(
        &db,
        &ada,
        "memory_search",
        json!({"thread":"alpha","day":"2026-12-29","status":"blocked","source":"review-77"}),
    )
    .await?;
    assert_eq!(hits["items"][0]["id"], doc["id"]);
    let edit = json!({"thread":"alpha","id":journal["id"],"expected":2,"path":journal["path"],"kind":"journal","body":"erase owner content","nonce":"rewrite"});
    assert!(dispatch(&db, &ada, "memory_save", edit).await.is_err());
    assert!(
        dispatch(
            &db,
            &owner,
            "memory_log",
            json!({"day":"2026-02-29","body":"x","nonce":"bad"})
        )
        .await
        .is_err()
    );
    Ok(())
}
