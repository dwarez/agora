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
async fn shared_scopes_exclude_private_data_and_never_grant_reciprocal_reads() -> anyhow::Result<()>
{
    let (_tmp, db, owner, ada) = setup().await?;
    let mut private =
        json!({"path":"Sizing.md","kind":"note","body":"H200 private","nonce":"private"});
    let note = dispatch(&db, &owner, "memory_save", &private).await?;
    private["collection"] = json!("personal");
    private["nonce"] = json!("personal");
    dispatch(&db, &owner, "memory_save", private).await?;
    let beta = dispatch(
        &db,
        &owner,
        "enroll",
        json!({"thread":"beta","name":"Beta","topics":[],"nonce":"enroll"}),
    )
    .await?;
    let bob = crate::identity::authenticate(&db, &[], beta["token"].as_str().unwrap()).await?;
    let remote = dispatch(
        &db,
        &owner,
        "remember",
        json!({"thread":"beta","key":"H200","value":"shared","source":"ticket","nonce":"fact"}),
    )
    .await?;
    let local = dispatch(
        &db,
        &owner,
        "remember",
        json!({"thread":"alpha","key":"H200","value":"local","nonce":"local"}),
    )
    .await?;
    let query = json!({"thread":"alpha","scope":"all","query":"H200","brief":true});
    assert_eq!(
        dispatch(&db, &owner, "memory_search", &query).await?["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    dispatch(
        &db,
        &owner,
        "memory_access",
        json!({"thread":"alpha","source":"beta","action":"allow","nonce":"grant"}),
    )
    .await?;
    let result = dispatch(&db, &ada, "memory_search", &query).await?;
    assert_eq!(result["items"].as_array().unwrap().len(), 2);
    assert!(!result.to_string().contains("private"));
    assert_eq!(result["items"][0]["id"], local["id"]);
    assert_eq!(result["items"][1]["source"], "ticket");
    assert_eq!(
        dispatch(
            &db,
            &ada,
            "search",
            json!({"thread":"alpha","scope":"all","query":"","before":local["id"]})
        )
        .await?["facts"][0]["id"],
        remote["id"]
    );
    let get = json!({"thread":"alpha","scope":"beta","id":remote["id"],"revision":1});
    assert_eq!(
        dispatch(&db, &ada, "memory_get", get).await?["body"],
        "shared"
    );
    assert!(
        dispatch(
            &db,
            &ada,
            "memory_get",
            json!({"thread":"alpha","scope":"beta","id":note["id"]})
        )
        .await
        .is_err()
    );
    assert!(
        dispatch(
            &db,
            &bob,
            "memory_search",
            json!({"thread":"beta","scope":"alpha"})
        )
        .await
        .is_err()
    );
    assert!(
        dispatch(&db, &owner, "memory_search", json!({"scope":"all"}))
            .await
            .is_err()
    );
    assert!(dispatch(&db, &ada, "context", &query).await.is_err());
    assert_eq!(
        dispatch(&db, &ada, "context", json!({"thread":"alpha"})).await?["facts"][0]["value"],
        "local"
    );
    assert!(
        dispatch(
            &db,
            &ada,
            "remember",
            json!({"thread":"alpha","scope":"beta","key":"H200","value":"new","nonce":"denied"})
        )
        .await
        .is_err()
    );
    dispatch(
        &db,
        &owner,
        "revoke",
        json!({"thread":"alpha","agent":"ada","nonce":"revoke"}),
    )
    .await?;
    assert!(dispatch(&db, &ada, "memory_search", query).await.is_err());
    Ok(())
}

#[tokio::test]
async fn native_project_edits_are_revisioned_and_collection_scoped() -> anyhow::Result<()> {
    let (_tmp, db, owner, ada) = setup().await?;
    let create = json!({
        "collection":"work-1.0", "kind":"note", "path":"projects/widget",
        "body":"private widget notes", "nonce":"create",
        "meta":{"paths":["~/src/widget"],"repos":["org/widget"]}
    });
    let saved = dispatch(&db, &owner, "memory_save", &create).await?;
    assert_eq!(dispatch(&db, &owner, "memory_save", &create).await?, saved);
    let mut edit = json!({
        "id":saved["id"], "expected":1, "collection":"other", "kind":"note",
        "path":saved["path"], "body":"new location", "nonce":"edit",
        "meta":{"paths":["/projects/widget*"],"repos":["org/renamed"],"source":"ticket-77"}
    });
    assert!(dispatch(&db, &owner, "memory_save", &edit).await.is_err());
    edit["collection"] = create["collection"].clone();
    let revision = dispatch(&db, &owner, "memory_save", &edit).await?;
    assert_eq!(revision["revision"], 2);
    edit["nonce"] = json!("stale");
    assert!(dispatch(&db, &owner, "memory_save", &edit).await.is_err());

    let get = json!({"id":saved["id"]});
    let current = dispatch(&db, &owner, "memory_get", &get).await?;
    assert_eq!(current["collection"], create["collection"]);
    assert_eq!(current["meta"]["paths"], edit["meta"]["paths"]);
    assert_eq!(current["meta"]["repos"], edit["meta"]["repos"]);
    assert_eq!(current["meta"]["source"], "ticket-77");
    assert!(current["origin"].is_null());
    let shared = json!({"thread":"alpha","id":saved["id"]});
    for actor in [&owner, &ada] {
        assert!(dispatch(&db, actor, "memory_get", &shared).await.is_err());
    }
    let policy = json!({"kind":"policy","path":"rules","body":"read only","nonce":"rules"});
    let rules = dispatch(&db, &owner, "memory_save", policy).await?;
    let pin = format!("{}@1", rules["id"].as_str().unwrap());
    let query = json!({"op":"get","id":saved["id"],"revision":2});
    let mut conn = db.acquire().await?;
    assert!(
        lookup(&mut conn, &pin, "other", query.clone())
            .await
            .is_err()
    );
    let found = lookup(&mut conn, &pin, "work-1.0", query).await?;
    assert_eq!(found["body"], "new location");
    Ok(())
}

#[tokio::test]
async fn named_saves_require_private_owner_text_and_valid_routes() -> anyhow::Result<()> {
    let (_tmp, db, owner, ada) = setup().await?;
    let mut data = json!({
        "collection":"team","kind":"guide","path":"handbook","body":"example","nonce":"a"
    });
    assert!(dispatch(&db, &ada, "memory_save", &data).await.is_err());
    data["thread"] = json!("alpha");
    for actor in [&owner, &ada] {
        assert!(dispatch(&db, actor, "memory_save", &data).await.is_err());
    }
    data.as_object_mut().unwrap().remove("thread");
    for (field, invalid) in [
        ("collection", json!("")),
        ("collection", json!(" team")),
        ("collection", json!("../team")),
        ("collection", json!("x".repeat(65))),
        ("kind", json!("policy")),
        ("kind", json!("preference")),
        ("kind", json!("attachment")),
        ("meta", json!({"paths":["~/src/../other"]})),
        ("meta", json!({"repos":["org/project\n"]})),
        ("meta", json!({"paths":"~/src"})),
    ] {
        let mut bad = data.clone();
        bad[field] = invalid;
        assert!(dispatch(&db, &owner, "memory_save", bad).await.is_err());
    }
    dispatch(&db, &owner, "memory_save", data).await?;
    Ok(())
}

#[tokio::test]
async fn native_writes_cannot_occupy_import_paths_or_replace_source_metadata() -> anyhow::Result<()>
{
    let (_tmp, db, owner, _) = setup().await?;
    let mut source = Document::new("old".into(), "decision".into(), "local".into());
    source.collection = "work".into();
    source.actor = "owner:import-local".into();
    source.origin = Some("ab".repeat(32));
    source.meta = Json(json!({
        "paths":["~/old"],"repos":["org/old"],"source":"old:1-1",
        "import_review":{"path":"moved","missing":false}
    }));
    let imported = append(&mut *db.acquire().await?, None, &source).await?;
    let mut data = json!({
        "collection":"work","kind":"decision","path":"old","body":"changed","nonce":"create"
    });
    assert!(dispatch(&db, &owner, "memory_save", &data).await.is_err());
    data["path"] = json!("moved");
    assert!(dispatch(&db, &owner, "memory_save", &data).await.is_err());
    data["collection"] = json!("personal");
    let native = dispatch(&db, &owner, "memory_save", &data).await?;
    let delete = json!({"id":native["id"],"expected":1,"nonce":"retire"});
    dispatch(&db, &owner, "memory_delete", delete).await?;
    data["nonce"] = json!("replace");
    assert!(dispatch(&db, &owner, "memory_save", &data).await.is_err());

    let mut edit = json!({
        "id":imported.id,"expected":1,"kind":"decision","path":"other","body":"edited",
        "meta":{"paths":["~/other"],"repos":["org/other"],"source":"other","status":"done"},
        "nonce":"edit"
    });
    assert!(dispatch(&db, &owner, "memory_save", &edit).await.is_err());
    edit["path"] = json!("old");
    dispatch(&db, &owner, "memory_save", &edit).await?;
    let current = dispatch(&db, &owner, "memory_get", json!({"id":imported.id})).await?;
    assert_eq!(current["collection"], "work");
    assert_eq!(current["origin"], source.origin.as_deref().unwrap());
    for key in ["paths", "repos", "source", "import_review"] {
        assert_eq!(current["meta"][key], source.meta[key]);
    }
    assert_eq!(current["meta"]["status"], "done");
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
