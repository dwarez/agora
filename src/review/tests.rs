use crate::{Actor, dispatch, id, now, open};
use serde_json::{Value, json};
use sqlx::SqlitePool;

async fn call(pool: &SqlitePool, op: &str, mut input: Value) -> crate::Result<Value> {
    let owner = Actor {
        id: "owner".into(),
        name: "You".into(),
        thread: None,
    };
    if input["nonce"].is_null() {
        input["nonce"] = json!(id());
    }
    dispatch(pool, &owner, op, input).await
}

#[tokio::test]
async fn stale_review_does_not_hide_later_work_or_rewind_another_session() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("agora.db");
    let pool = open(&path).await?;
    let a = call(&pool, "create_thread", json!({"title":"Release"})).await?["id"].clone();
    let b = call(&pool, "create_thread", json!({"title":"Other"})).await?["id"].clone();
    let report = call(&pool, "review", json!({"thread":a})).await?;
    let first = &report["threads"][0]["through"];
    let checkpoint = json!({"thread":a,"through":first,"nonce":"review-first"});
    call(
        &pool,
        "remember",
        json!({"thread":a,"key":"target","value":"H100"}),
    )
    .await?;
    call(
        &pool,
        "send",
        json!({"thread":a,"kind":"request","topic":"review.test","body":"Verify memory"}),
    )
    .await?;
    for invalid in [
        json!({"thread":b,"through":first}),
        json!({"thread":a,"through":9000}),
        json!({"thread":a,"through":0}),
    ] {
        assert!(call(&pool, "reviewed", invalid).await.is_err());
    }
    let result = call(&pool, "reviewed", checkpoint.clone()).await?;
    pool.close().await;
    let pool = open(&path).await?;
    let state = call(&pool, "review", json!({})).await?;
    let release = &state["threads"][0];
    assert_eq!(release["id"], a);
    assert_eq!(release["changes"], 2);
    assert_eq!(release["latest_fact"], "target: H100");
    assert_eq!(release["next_request"], "review.test: Verify memory");
    assert_eq!(state["threads"][1]["changes"], 1);
    call(
        &pool,
        "reviewed",
        json!({"thread":a,"through":release["through"]}),
    )
    .await?;
    assert_eq!(call(&pool, "reviewed", checkpoint).await?, result);
    assert!(
        call(&pool, "reviewed", json!({"thread":a,"through":first}))
            .await
            .is_err()
    );
    let after = call(&pool, "review", json!({"thread":a})).await?;
    assert_eq!(after["threads"][0]["changes"], 0);
    assert_eq!(after["threads"][0]["waiting"], 1);
    assert_eq!(after["seq"], state["seq"]);
    Ok(())
}

#[tokio::test]
async fn owner_review_is_private_and_never_resolves_holds_or_messages() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let pool = open(&dir.path().join("agora.db")).await?;
    let t = call(&pool, "create_thread", json!({"title":"Build"})).await?["id"].clone();
    let enrolled = call(
        &pool,
        "enroll",
        json!({"thread":t,"name":"Builder","topics":[]}),
    )
    .await?;
    let agent: Actor = sqlx::query_as("SELECT * FROM actors WHERE id=?")
        .bind(enrolled["id"].as_str())
        .fetch_one(&pool)
        .await?;
    dispatch(&pool,&agent,"send",json!({"thread":t,"kind":"direct","topic":"results","body":"Private result","to":"owner","nonce":id()})).await?;
    call(&pool,"budget",json!({"thread":t,"limit_micros":100,"max_parallel":1,"max_actions":2,"expires_at":now()+60_000})).await?;
    call(
        &pool,
        "reserve",
        json!({"thread":t,"label":"trial","amount_micros":80}),
    )
    .await?;
    let report = call(&pool, "review", json!({})).await?;
    let first = &report["threads"][0];
    assert_eq!(first["preview"], "Private result");
    let mark = json!({"thread":t,"through":first["through"],"nonce":id()});
    for op in ["review", "reviewed"] {
        assert_eq!(
            dispatch(&pool, &agent, op, mark.clone())
                .await
                .unwrap_err()
                .0,
            403
        );
    }
    call(&pool, "reviewed", mark).await?;
    let current = call(&pool, "review", json!({})).await?;
    let item = &current["threads"][0];
    assert_eq!(item["inbox"], 1);
    assert_eq!(item["budget"]["reserved_micros"], 80);
    assert_eq!(item["budget"]["actions"], 1);
    assert_eq!(item["changes"], 0);
    Ok(())
}
