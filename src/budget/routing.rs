use super::{Admission, admit};
use crate::{Actor, Db, Error, Result, matches_topic, record, text, validate_topic};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::FromRow;

#[derive(FromRow, Serialize)]
struct Rule {
    pattern: String,
    topic: String,
}

async fn get(db: &mut Db, thread: &str) -> Result<Option<Rule>> {
    Ok(
        sqlx::query_as("SELECT pattern,topic FROM routing_rules WHERE thread=?")
            .bind(thread)
            .fetch_optional(db)
            .await?,
    )
}

pub(super) async fn rules(db: &mut Db, thread: &str) -> Result<Value> {
    let rule = get(db, thread).await?;
    Ok(json!({"rules":rule.as_slice()}))
}

pub(super) async fn configure(
    db: &mut Db,
    actor: &Actor,
    thread: &str,
    body: &Value,
) -> Result<Value> {
    let pattern = body["pattern"]
        .as_str()
        .ok_or_else(|| Error::bad("Expected a pattern string"))?
        .trim();
    if pattern.is_empty() {
        sqlx::query("DELETE FROM routing_rules WHERE thread=?")
            .bind(thread)
            .execute(&mut *db)
            .await?;
        record(
            db,
            thread,
            &actor.id,
            "rule.disabled",
            "Automatic routing disabled",
        )
        .await?;
    } else {
        validate_topic(pattern, true)?;
        let topic = text(body, "topic", 128)?;
        validate_topic(topic, false)?;
        sqlx::query(
            "INSERT INTO routing_rules(thread,pattern,topic) VALUES(?,?,?)
             ON CONFLICT(thread) DO UPDATE SET pattern=excluded.pattern, topic=excluded.topic",
        )
        .bind(thread)
        .bind(pattern)
        .bind(topic)
        .execute(&mut *db)
        .await?;
        record(
            db,
            thread,
            &actor.id,
            "rule.configured",
            &format!("{pattern} -> {topic}"),
        )
        .await?;
    }
    rules(db, thread).await
}

pub async fn route(
    db: &mut Db,
    thread: &str,
    actor: &Actor,
    topic: &str,
) -> Result<Option<String>> {
    let Some(rule) = get(db, thread).await? else {
        return Ok(None);
    };
    if !matches_topic(&rule.pattern, topic) {
        return Ok(None);
    }
    match admit(db, thread, 0).await? {
        Admission::Denied(reason) => {
            record(
                db,
                thread,
                &actor.id,
                "rule.skipped",
                &format!("{topic}: {reason}"),
            )
            .await?;
            Ok(None)
        }
        Admission::Allowed => {
            record(
                db,
                thread,
                &actor.id,
                "rule.routed",
                &format!("{topic} -> {}", rule.topic),
            )
            .await?;
            Ok(Some(rule.topic))
        }
    }
}
