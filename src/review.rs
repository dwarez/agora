use crate::{Actor, Db, Error, Result, budget::Budget, now, views};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, Row};

#[cfg(test)]
mod tests;

pub(super) const SCHEMA: &str = include_str!("review/schema.sql");

#[derive(FromRow, Serialize)]
struct Summary {
    id: String,
    title: String,
    through: i64,
    reviewed_at: Option<i64>,
    latest_at: Option<i64>,
    changes: i64,
    facts: i64,
    requests: i64,
    replies: i64,
    skipped: i64,
    waiting: i64,
    claimed: i64,
    uncertain: i64,
    inbox: i64,
    unsettled: i64,
    queued: i64,
    preview_id: Option<String>,
    next_request_id: Option<String>,
    preview: Option<String>,
    latest_fact: Option<String>,
    next_request: Option<String>,
    #[sqlx(skip)]
    budget: Option<Budget>,
}

pub(super) async fn summary(db: &mut Db, actor: &Actor, thread: Option<&str>) -> Result<Value> {
    actor.require_owner()?;
    let rows = sqlx::query(include_str!("review/summary.sql"))
        .bind(thread)
        .try_map(|row: sqlx::sqlite::SqliteRow| {
            let mut item = Summary::from_row(&row)?;
            if row.try_get::<Option<i64>, _>("limit_micros")?.is_some() {
                item.budget = Some(Budget::from_row(&row)?);
            }
            Ok(item)
        })
        .fetch_all(&mut *db)
        .await?;
    Ok(json!({"threads":rows,"seq":views::sequence(db,actor).await?}))
}

pub(super) async fn mark(db: &mut Db, actor: &Actor, thread: &str, body: &Value) -> Result<Value> {
    actor.require_owner()?;
    let through = body["through"]
        .as_i64()
        .filter(|v| *v > 0)
        .ok_or_else(|| Error::bad("Expected a positive journal sequence"))?;
    let saved: Option<i64> = sqlx::query_scalar(
        "INSERT INTO reviews(thread,through,reviewed_at)
         SELECT thread,seq,? FROM events WHERE thread=? AND seq=?
         ON CONFLICT(thread) DO UPDATE SET through=excluded.through,reviewed_at=excluded.reviewed_at
         WHERE reviews.through < excluded.through RETURNING through",
    )
    .bind(now())
    .bind(thread)
    .bind(through)
    .fetch_optional(db)
    .await?;
    if saved.is_none() {
        return Err(Error::conflict(
            "Invalid or already reviewed checkpoint. Refresh the review.",
        ));
    }
    Ok(json!({"thread":thread,"through":through}))
}
