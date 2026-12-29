use super::{Budget, integer};
use crate::{Db, Error, Result, now};
use serde_json::{Value, json};

pub(crate) const SCHEMA: &str = include_str!("workspace.sql");

async fn policy(db: &mut Db) -> Result<(bool, i64, Option<Budget>)> {
    let (paused, revision, configured): (bool, i64, bool) = sqlx::query_as(
        "SELECT paused,revision,limit_micros IS NOT NULL FROM workspace_policy WHERE id=1",
    )
    .fetch_one(&mut *db)
    .await?;
    let budget = if configured {
        Some(
            sqlx::query_as("SELECT * FROM workspace_budget")
                .fetch_one(db)
                .await?,
        )
    } else {
        None
    };
    Ok((paused, revision, budget))
}

pub(crate) async fn denial(db: &mut Db, amount: i64) -> Result<Option<&'static str>> {
    let (paused, _, cap) = policy(db).await?;
    if paused {
        return Ok(Some("Workspace paused"));
    }
    Ok(cap
        .and_then(|b| b.denial(amount))
        .map(|_| "Workspace limit reached or expired"))
}

pub(crate) async fn snapshot(db: &mut Db) -> Result<Value> {
    let (paused, revision, cap) = policy(db).await?;
    Ok(
        json!({"paused":paused,"revision":revision,"active":cap.as_ref().map(|b|b.active),"budget":cap}),
    )
}

pub(crate) async fn handle(db: &mut Db, op: &str, body: &Value) -> Result<Value> {
    if matches!(op, "workspace_budget" | "resume_all") {
        super::check_revision(db, None, body).await?;
    }
    let event = match op {
        "workspace" => return snapshot(db).await,
        "workspace_budget" => {
            let limit = integer(body, "limit_micros", 0)?;
            let expires = integer(body, "expires_at", 1)?;
            let actions = integer(body, "max_actions", 1)?;
            let parallel = integer(body, "max_parallel", 1)?;
            sqlx::query("UPDATE workspace_policy SET limit_micros=?,expires_at=?,max_actions=?,max_parallel=?,revision=revision+1 WHERE id=1")
                .bind(limit).bind(expires).bind(actions).bind(parallel).execute(&mut *db).await?;
            let usage: Budget = sqlx::query_as("SELECT * FROM workspace_budget")
                .fetch_one(&mut *db)
                .await?;
            if usage.spent_micros > limit - usage.reserved_micros
                || usage.actions > actions
                || usage.active > parallel
            {
                return Err(Error::conflict(
                    "Workspace limits cannot fall below total spent and reserved funds, consumed actions or active holds",
                ));
            }
            "workspace.configured"
        }
        "pause_all" | "resume_all" => {
            let pause = op == "pause_all";
            let change =
                sqlx::query("UPDATE workspace_policy SET paused=?1,revision=revision+1 WHERE id=1 AND (?1 OR paused!=?1)")
                    .bind(pause)
                    .execute(&mut *db)
                    .await?;
            if change.rows_affected() == 0 {
                return snapshot(db).await;
            }
            if pause {
                "workspace.paused"
            } else {
                "workspace.resumed"
            }
        }
        _ => return Err(Error::missing("Unknown workspace operation")),
    };
    sqlx::query(
        "INSERT INTO events(thread,actor,kind,detail,created_at)
                 SELECT id,'owner',?,'Workspace policy changed',? FROM threads",
    )
    .bind(event)
    .bind(now())
    .execute(&mut *db)
    .await?;
    snapshot(db).await
}
