use crate::{Actor, Db, Error, Result, id, now, record, text};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::FromRow;

mod routing;
pub(crate) mod workspace;
pub use routing::route;
#[cfg(test)]
mod tests;

pub const SCHEMA: &str = include_str!("budget/schema.sql");
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;
const RECENT_SETTLED: i64 = 100;

#[derive(FromRow, Serialize)]
pub(crate) struct Budget {
    revision: i64,
    limit_micros: i64,
    spent_micros: i64,
    reserved_micros: i64,
    expires_at: i64,
    max_actions: i64,
    actions: i64,
    max_parallel: i64,
    #[serde(skip)]
    active: i64,
    paused: bool,
}

#[derive(FromRow, Serialize)]
struct Charge {
    id: String,
    actor: String,
    amount_micros: i64,
    actual_micros: Option<i64>,
    status: String,
    created_at: i64,
    label: String,
}

fn integer(body: &Value, key: &str, min: i64) -> Result<i64> {
    body[key]
        .as_i64()
        .filter(|n| (min..=MAX_SAFE_INTEGER).contains(n))
        .ok_or_else(|| {
            Error::bad(format!(
                "{key} must be an integer in {min}..={MAX_SAFE_INTEGER}"
            ))
        })
}

async fn check_revision(db: &mut Db, thread: Option<&str>, body: &Value) -> Result<()> {
    if body.get("expected").is_none() {
        return Ok(());
    }
    let expected = integer(body, "expected", 0)?;
    let current: i64 = match thread {
        Some(id) => sqlx::query_scalar("SELECT revision FROM budgets WHERE thread=?")
            .bind(id)
            .fetch_optional(db)
            .await?
            .unwrap_or(0),
        None => {
            sqlx::query_scalar("SELECT revision FROM workspace_policy WHERE id=1")
                .fetch_one(db)
                .await?
        }
    };
    if current != expected {
        return Err(Error::conflict(
            "Budget changed. Reopen the limits or resume dialog to review the latest policy.",
        ));
    }
    Ok(())
}

async fn configure(db: &mut Db, actor: &Actor, thread: &str, body: &Value) -> Result<Value> {
    let limit = integer(body, "limit_micros", 0)?;
    let expires = integer(body, "expires_at", 1)?;
    let actions = integer(body, "max_actions", 1)?;
    let parallel = integer(body, "max_parallel", 1)?;
    let budget: Budget = sqlx::query_as(
        "INSERT INTO budgets(thread,limit_micros,expires_at,max_actions,max_parallel)
         VALUES(?,?,?,?,?) ON CONFLICT(thread) DO UPDATE SET
            limit_micros=excluded.limit_micros, expires_at=excluded.expires_at,
            max_actions=excluded.max_actions, max_parallel=excluded.max_parallel, revision=revision+1
         WHERE spent_micros+reserved_micros <= excluded.limit_micros
           AND actions <= excluded.max_actions AND active <= excluded.max_parallel
         RETURNING *",
    )
    .bind(thread)
    .bind(limit)
    .bind(expires)
    .bind(actions)
    .bind(parallel)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(|| {
        Error::conflict("Limits cannot fall below committed money, actions or active holds")
    })?;
    record(
        db,
        thread,
        &actor.id,
        "budget.configured",
        &format!("{limit} micros, {actions} actions, {parallel} parallel, expires at {expires}"),
    )
    .await?;
    Ok(serde_json::to_value(budget)?)
}

pub(crate) enum Admission {
    Allowed,
    Denied(&'static str),
}

impl Budget {
    fn denial(&self, amount: i64) -> Option<&'static str> {
        if self.paused {
            Some("Budget paused")
        } else if now() >= self.expires_at {
            Some("Budget expired")
        } else if self.actions >= self.max_actions {
            Some("Action limit reached")
        } else if self.active >= self.max_parallel {
            Some("Parallel limit reached")
        } else if amount > self.limit_micros - self.spent_micros - self.reserved_micros {
            Some("Insufficient budget")
        } else {
            None
        }
    }
}

// Both the dispatcher and local worker hold BEGIN IMMEDIATE through completion.
pub(crate) async fn admit(db: &mut Db, thread: &str, amount: i64) -> Result<Admission> {
    let Some(b) = sqlx::query_as::<_, Budget>("SELECT * FROM budgets WHERE thread=?")
        .bind(thread)
        .fetch_optional(&mut *db)
        .await?
    else {
        return Ok(Admission::Denied("No budget configured"));
    };
    if let Some(reason) = b.denial(amount) {
        return Ok(Admission::Denied(reason));
    }
    if let Some(reason) = workspace::denial(db, amount).await? {
        return Ok(Admission::Denied(reason));
    }
    sqlx::query(
        "UPDATE budgets SET actions=actions+1, reserved_micros=reserved_micros+?1,
         active=active+(?1>0) WHERE thread=?2",
    )
    .bind(amount)
    .bind(thread)
    .execute(db)
    .await?;
    Ok(Admission::Allowed)
}

async fn reserve(db: &mut Db, actor: &Actor, thread: &str, body: &Value) -> Result<Value> {
    let amount = integer(body, "amount_micros", 1)?;
    let label = text(body, "label", 256)?;
    if let Admission::Denied(reason) = admit(db, thread, amount).await? {
        return Err(Error::conflict(reason));
    }
    let charge: Charge = sqlx::query_as(
        "INSERT INTO charges(id,thread,actor,amount_micros,label,created_at)
         VALUES(?,?,?,?,?,?) RETURNING *",
    )
    .bind(id())
    .bind(thread)
    .bind(&actor.id)
    .bind(amount)
    .bind(label)
    .bind(now())
    .fetch_one(&mut *db)
    .await?;
    record(
        db,
        thread,
        &actor.id,
        "budget.reserved",
        &format!("{}: {amount} micros", charge.id),
    )
    .await?;
    Ok(serde_json::to_value(charge)?)
}

async fn settle(db: &mut Db, actor: &Actor, thread: &str, body: &Value) -> Result<Value> {
    let key = text(body, "id", 64)?;
    let actual = integer(body, "actual_micros", 0)?;
    let charge: Charge = sqlx::query_as(
        "UPDATE charges SET status='settled', actual_micros=?1, settled_at=?2
         WHERE thread=?3 AND id=?4 AND status!='settled' AND amount_micros>=?1 RETURNING *",
    )
    .bind(actual)
    .bind(now())
    .bind(thread)
    .bind(key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(|| {
        Error::conflict("Expected an outstanding charge in this thread covering the actual amount")
    })?;
    sqlx::query(
        "UPDATE budgets SET active=active-1, reserved_micros=reserved_micros-?,
         spent_micros=spent_micros+? WHERE thread=?",
    )
    .bind(charge.amount_micros)
    .bind(actual)
    .bind(thread)
    .execute(&mut *db)
    .await?;
    record(
        db,
        thread,
        &actor.id,
        "budget.settled",
        &format!("{key}: {actual} micros"),
    )
    .await?;
    Ok(serde_json::to_value(charge)?)
}

pub async fn handle(
    db: &mut Db,
    actor: &Actor,
    thread: &str,
    op: &str,
    body: &Value,
) -> Result<Value> {
    if !matches!(op, "reserve" | "rules") {
        actor.require_owner()?;
    }
    if matches!(op, "budget" | "resume") {
        check_revision(db, Some(thread), body).await?;
    }
    match op {
        "budget" => configure(db, actor, thread, body).await,
        "pause" | "resume" => {
            let budget: Budget = sqlx::query_as(
                "UPDATE budgets SET paused=?,revision=revision+1 WHERE thread=? RETURNING *",
            )
            .bind(op == "pause")
            .bind(thread)
            .fetch_one(&mut *db)
            .await?;
            let kind = if budget.paused {
                "budget.paused"
            } else {
                "budget.resumed"
            };
            record(db, thread, &actor.id, kind, "").await?;
            Ok(serde_json::to_value(budget)?)
        }
        "reserve" => reserve(db, actor, thread, body).await,
        "settle" => settle(db, actor, thread, body).await,
        "rule" => routing::configure(db, actor, thread, body).await,
        "rules" => routing::rules(db, thread).await,
        _ => Err(Error::missing("Unknown budget operation")),
    }
}

pub async fn snapshot(db: &mut Db, thread: &str) -> Result<Value> {
    let budget: Option<Budget> = sqlx::query_as("SELECT * FROM budgets WHERE thread=?")
        .bind(thread)
        .fetch_optional(&mut *db)
        .await?;
    let charges: Vec<Charge> = sqlx::query_as(
        "SELECT * FROM (SELECT * FROM charges WHERE thread=?1 AND status!='settled' ORDER BY seq DESC)
         UNION ALL SELECT * FROM (SELECT * FROM charges WHERE thread=?1 AND status='settled'
         ORDER BY settled_at DESC, seq DESC LIMIT ?2)",
    ).bind(thread).bind(RECENT_SETTLED).fetch_all(db).await?;
    Ok(json!({"budget":budget,"charges":charges}))
}

pub async fn recover(db: &mut Db) -> Result<()> {
    sqlx::query(
        "INSERT INTO events(thread,actor,kind,detail,created_at)
         SELECT thread,actor,'budget.uncertain',id || ': restart; verify before settling',?
         FROM charges WHERE status='reserved'",
    )
    .bind(now())
    .execute(&mut *db)
    .await?;
    sqlx::query("UPDATE charges SET status='uncertain' WHERE status='reserved'")
        .execute(db)
        .await?;
    Ok(())
}
