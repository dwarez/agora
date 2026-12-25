use super::*;
use crate::{dispatch, open};
use sqlx::SqlitePool;
use tempfile::TempDir;

const SESSION: &str =
    "{\"type\":\"session\",\"harness\":\"test\",\"id\":\"abc\",\"custom\":true}\r\n";
const MESSAGES: &str = r#"{"type":"message","message":{"role":"user","content":"private prompt"}}
{"type":"message","message":{"role":"assistant","content":"","toolCalls":[{"id":"t1","function":{"name":"clock","arguments":"{}"}}]}}
{"type":"message","message":{"role":"tool","toolCallId":"t1","content":"12:00","timestamp":1798200000000}}
"#;

async fn setup() -> anyhow::Result<(TempDir, SqlitePool, Actor)> {
    let home = tempfile::tempdir()?;
    let pool = open(&home.path().join("test.db")).await?;
    sqlx::raw_sql(
        "INSERT INTO threads(id, title, created_at) VALUES ('a','A',1),('b','B',1);
         INSERT INTO actors(id, name, thread) VALUES ('ada','Ada','a'),('ben','Ben','a');",
    )
    .execute(&pool)
    .await?;
    let owner = Actor {
        id: "owner".into(),
        name: "You".into(),
        thread: None,
    };
    Ok((home, pool, owner))
}

#[tokio::test]
async fn competing_corrections_preserve_exactly_one_head_and_its_provenance() -> anyhow::Result<()>
{
    let (_home, pool, owner) = setup().await?;
    let first = dispatch(
        &pool,
        &owner,
        "remember",
        json!({
            "thread":"a", "nonce":"1", "key":"release", "value":"obsolete", "source":"old ticket"
        }),
    )
    .await?;
    let update = |nonce: &str| {
        dispatch(
            &pool,
            &owner,
            "remember",
            json!({
                "thread":"a", "nonce":nonce, "key":"release", "value":nonce, "source":"Über_50%", "expected":1
            }),
        )
    };
    let (one, two) = tokio::join!(update("green"), update("blue"));
    let head = match (one, two) {
        (Ok(head), Err(e)) | (Err(e), Ok(head)) if e.0 == axum::http::StatusCode::CONFLICT => head,
        other => panic!("expected one winning update, got {other:?}"),
    };
    assert_eq!(head["revision"], 2);
    let duplicate = dispatch(
        &pool,
        &owner,
        "remember",
        json!({
            "thread":"a", "nonce":"dup", "key":"release", "value":"wrong"
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(duplicate.0, axum::http::StatusCode::CONFLICT);
    dispatch(
        &pool,
        &owner,
        "remember",
        json!({
            "thread":"b", "nonce":"other", "key":"release", "value":"Über_50%"
        }),
    )
    .await?;
    let search = |q: &str| dispatch(&pool, &owner, "search", json!({"thread":"a", "query":q}));
    assert_eq!(search("über_50%").await?["facts"], json!([head]));
    assert_eq!(search("obsolete").await?["facts"], json!([]));
    assert_eq!(search("%e%").await?["facts"], json!([]));
    let history = dispatch(
        &pool,
        &owner,
        "revisions",
        json!({"thread":"a", "key":"release"}),
    )
    .await?;
    assert_eq!(history["facts"], json!([head, first]));
    let older = dispatch(
        &pool,
        &owner,
        "revisions",
        json!({"thread":"a", "key":"release", "before":head["id"]}),
    )
    .await?;
    assert_eq!(older["facts"], json!([first]));
    Ok(())
}

#[tokio::test]
async fn context_preserves_whole_values_and_older_heads_remain_retrievable() -> anyhow::Result<()> {
    let (_home, pool, owner) = setup().await?;
    let mut tx = pool.begin().await?;
    let value = "ù".repeat(2048);
    for key in 0..=SNAPSHOT {
        remember(
            &mut tx,
            &owner,
            "a",
            &json!({"key":key.to_string(), "value":value}),
        )
        .await?;
    }
    let snapshot = snapshot(&mut tx, "a").await?;
    let page = snapshot["facts"].as_array().unwrap();
    assert_eq!(page.len(), SNAPSHOT as usize);
    let context = handle(&mut tx, &owner, "a", "context", &json!({})).await?;
    assert_eq!(context["facts"], json!([page[0]]));
    let older = handle(
        &mut tx,
        &owner,
        "a",
        "search",
        &json!({
            "query":"", "before":page.last().unwrap()["id"]
        }),
    )
    .await?;
    assert_eq!(older["facts"][0]["key"], "0");
    assert_eq!(older["facts"][0]["value"], value);
    Ok(())
}

#[tokio::test]
async fn raw_trace_is_byte_preserved_and_private_even_between_thread_members() -> anyhow::Result<()>
{
    let (_home, pool, owner) = setup().await?;
    let ada = Actor {
        id: "ada".into(),
        name: "Ada".into(),
        thread: Some("a".into()),
    };
    let ben = Actor {
        id: "ben".into(),
        name: "Ben".into(),
        thread: Some("a".into()),
    };
    let raw = format!("{SESSION}{MESSAGES}");
    let trace = dispatch(
        &pool,
        &ada,
        "trace",
        json!({"thread":"a", "title":"Test", "jsonl":raw, "nonce":"test"}),
    )
    .await?;
    assert!(trace.get("jsonl").is_none());
    let fetch = json!({"thread":"a", "id":trace["id"]});
    for actor in [&ada, &owner] {
        assert_eq!(
            dispatch(&pool, actor, "get_trace", fetch.clone()).await?["jsonl"],
            raw
        );
    }
    let denied = dispatch(&pool, &ben, "get_trace", fetch).await.unwrap_err();
    assert_eq!(denied.0, axum::http::StatusCode::FORBIDDEN);
    let wrong_thread = dispatch(
        &pool,
        &owner,
        "get_trace",
        json!({"thread":"b", "id":trace["id"]}),
    )
    .await
    .unwrap_err();
    assert_eq!(wrong_thread.0, axum::http::StatusCode::NOT_FOUND);
    let snapshot = dispatch(&pool, &ben, "snapshot", json!({"thread":"a"})).await?;
    assert_eq!(snapshot["traces"], json!([trace]));
    assert!(!snapshot.to_string().contains("private prompt"));
    let newer = dispatch(
        &pool,
        &owner,
        "trace",
        json!({
            "thread":"a", "title":"Later", "jsonl":raw.replace("abc", "def"), "nonce":"new"
        }),
    )
    .await?;
    let older = dispatch(
        &pool,
        &ben,
        "traces",
        json!({"thread":"a", "before":newer["id"]}),
    )
    .await?;
    assert_eq!(older["traces"], json!([trace]));
    let context = dispatch(&pool, &ben, "context", json!({"thread":"a"})).await?;
    assert_eq!(context["facts"], json!([]));
    Ok(())
}

#[tokio::test]
async fn trace_deletion_preserves_protected_decisions_and_audit_history() -> anyhow::Result<()> {
    let (_home, pool, owner) = setup().await?;
    let author = Actor {
        id: "ada".into(),
        name: "Ada".into(),
        thread: Some("a".into()),
    };
    let other = Actor {
        id: "ben".into(),
        name: "Ben".into(),
        thread: Some("a".into()),
    };
    let trace = dispatch(&pool, &author, "trace", json!({
        "thread":"a", "nonce":"record", "title":"Evidence", "jsonl":format!("{SESSION}{MESSAGES}")
    })).await?;
    let fact = dispatch(&pool, &owner, "remember", json!({
        "thread":"a", "nonce":"decide", "key":"deployment", "value":"Requires approval", "source":trace["id"]
    })).await?;
    let overwrite = dispatch(
        &pool,
        &author,
        "remember",
        json!({
            "thread":"a", "nonce":"replace", "key":"deployment", "value":"Automatic", "expected":1
        }),
    )
    .await
    .unwrap_err();
    assert_eq!(overwrite.0, axum::http::StatusCode::FORBIDDEN);
    let request = json!({"thread":"a", "id":trace["id"], "nonce":"delete"});
    let denied = dispatch(&pool, &other, "delete_trace", request.clone())
        .await
        .unwrap_err();
    assert_eq!(denied.0, axum::http::StatusCode::FORBIDDEN);
    let result = dispatch(&pool, &author, "delete_trace", request.clone()).await?;
    assert_eq!(result, json!({"id":trace["id"]}));
    let missing = dispatch(&pool, &owner, "get_trace", request)
        .await
        .unwrap_err();
    assert_eq!(missing.0, axum::http::StatusCode::NOT_FOUND);
    let snapshot = dispatch(&pool, &owner, "snapshot", json!({"thread":"a"})).await?;
    assert_eq!(snapshot["facts"], json!([fact]));
    assert_eq!(snapshot["traces"], json!([]));
    assert!(
        snapshot["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "trace.deleted"
                && e["actor"] == author.id
                && e["detail"] == trace["id"])
    );
    Ok(())
}

#[test]
fn malformed_sts_reports_the_line_without_echoing_content() {
    assert!(sts::validate(SESSION).is_err());
    assert!(sts::validate(MESSAGES).is_err());
    for invalid in [
        "\n",
        "private prompt",
        SESSION,
        r#"{"type":"message","message":{"role":"agent","content":"private prompt"}}"#,
        r#"{"type":"message","message":{"role":"system","content":[]}}"#,
        r#"{"type":"message","message":{"role":"assistant","content":"","toolCalls":[{"id":"t","function":{"name":"read","arguments":{}}}]}}"#,
    ] {
        let error = sts::validate(&format!("{SESSION}{invalid}"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("line 2"));
        assert!(!error.contains("private prompt"));
    }
}
