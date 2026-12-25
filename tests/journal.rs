use agora::{Actor, dispatch, open};
use serde_json::{Value, json};
use sqlx::SqlitePool;

async fn setup() -> anyhow::Result<(tempfile::TempDir, SqlitePool, Actor)> {
    let dir = tempfile::tempdir()?;
    let pool = open(&dir.path().join("journal.db")).await?;
    sqlx::raw_sql(
        "INSERT INTO threads VALUES('a','Alpha',0),('b','Beta',0);
         INSERT INTO actors(id,name,thread) VALUES('alice','Reader','a'),('bob','Reader','b');
         INSERT INTO events(thread,actor,kind,detail,created_at) VALUES
         ('a','alice','message.event','report 5%_ready',100),
         ('b','bob','message.event','report 5%_ready',101),
         ('a','alice','message.request','REPORT 5%_READY',199),
         ('a','alice','message.event','report 5%_ready',200),
         ('a','alice','message.event','report 50 ready',130),
         ('a','owner','message.event','report 5%_ready',130),
         ('a','alice','message_extra.event','report 5%_ready',130),
         ('a','alice','message.event','report 5%_ready',99);",
    )
    .execute(&pool)
    .await?;
    let owner = Actor {
        id: "owner".into(),
        name: "You".into(),
        thread: None,
    };
    Ok((dir, pool, owner))
}

fn sequences(result: &Value) -> Vec<i64> {
    result["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["seq"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn journal_filters_apply_before_pagination_and_respect_thread_access() -> anyhow::Result<()> {
    let (_dir, pool, owner) = setup().await?;
    let mut filters = json!({
        "query":" 5%_Ready ","day_start":100,"day_end":200,"category":"message"
    });
    let all = dispatch(&pool, &owner, "journal", filters.clone()).await?;
    assert_eq!(sequences(&all), [6, 3, 2, 1]);
    let agent = Actor {
        id: "alice".into(),
        name: "Reader".into(),
        thread: Some("a".into()),
    };
    let own = dispatch(&pool, &agent, "journal", filters.clone()).await?;
    assert_eq!(sequences(&own), [6, 3, 1]);
    filters["actor"] = json!("alice");
    filters["limit"] = json!(1);
    let first = dispatch(&pool, &owner, "journal", filters.clone()).await?;
    assert_eq!(sequences(&first), [3]);
    filters["before"] = first["events"][0]["seq"].clone();
    let second = dispatch(&pool, &owner, "journal", filters.clone()).await?;
    assert_eq!(sequences(&second), [1]);
    filters["thread"] = json!("b");
    assert!(dispatch(&pool, &agent, "journal", filters).await.is_err());
    Ok(())
}

#[tokio::test]
async fn journal_search_omits_private_delivery_markers_and_trace_ids() -> anyhow::Result<()> {
    let (_dir, pool, owner) = setup().await?;
    let dm = dispatch(
        &pool,
        &owner,
        "send",
        json!({"thread":"a","kind":"direct","topic":"hidden","body":"secret","to":"alice","nonce":"dm"}),
    )
    .await?;
    let agent = Actor {
        id: "alice".into(),
        name: "Reader".into(),
        thread: Some("a".into()),
    };
    dispatch(
        &pool,
        &agent,
        "ack",
        json!({"thread":"a","id":dm["id"],"nonce":"read"}),
    )
    .await?;
    sqlx::query("INSERT INTO events(thread,actor,kind,detail,created_at) VALUES('a','alice','trace.stored','trace-identifier',200)")
        .execute(&pool).await?;
    for query in ["secret", "hidden", "private", "trace-identifier"] {
        let result = dispatch(&pool, &owner, "journal", json!({"query":query})).await?;
        assert_eq!(result["events"], json!([]), "{query}");
    }
    Ok(())
}

#[tokio::test]
async fn invalid_journal_filters_do_not_expand_scope() -> anyhow::Result<()> {
    let (_dir, pool, owner) = setup().await?;
    for filters in [
        json!({"day_start": 200, "day_end": 100}),
        json!({"day_start": "100"}),
        json!({"day_end": 123.4}),
        json!({"actor": true}),
        json!({"category": []}),
        json!({"query": "x".repeat(201)}),
    ] {
        assert!(dispatch(&pool, &owner, "journal", filters).await.is_err());
    }
    Ok(())
}
