pub(crate) mod sts;
#[cfg(test)]
mod tests;

use crate::{Actor, Db, Error, Result, access::Scope, id, now, record, text};
use serde::Serialize;
use serde_json::{Value, json};

pub const SCHEMA: &str = include_str!("knowledge/schema.sql");
const SNAPSHOT: i64 = 50;
const PAGE: i64 = 100;
const CONTEXT_FACTS: i64 = 8;
const CONTEXT_BYTES: usize = 6 * 1024;

#[derive(sqlx::FromRow, Serialize)]
struct Fact {
    id: String,
    thread: String,
    key: String,
    value: String,
    source: Option<String>,
    revision: i64,
    actor: String,
    created_at: i64,
}

#[derive(sqlx::FromRow, Serialize)]
struct Trace {
    id: String,
    thread: String,
    title: String,
    actor: String,
    created_at: i64,
}

pub async fn snapshot(db: &mut Db, thread: &str) -> Result<Value> {
    let facts = current(db, Scope::One(Some(thread)), "", None, SNAPSHOT).await?;
    let traces = traces(db, thread, None, SNAPSHOT).await?;
    Ok(json!({"facts": facts, "traces": traces}))
}

pub async fn handle(
    db: &mut Db,
    actor: &Actor,
    thread: &str,
    op: &str,
    body: &Value,
) -> Result<Value> {
    match op {
        "remember" => remember(db, actor, thread, body).await,
        "search" | "context" => {
            let compact = op == "context";
            let query = match body.get("query") {
                None | Some(Value::Null) if compact => "",
                Some(Value::String(s)) if s.trim().is_empty() => "",
                _ => text(body, "query", 200)?,
            };
            let scope = if compact {
                Scope::One(Some(thread))
            } else {
                Scope::resolve(db, actor, Some(thread), body).await?
            };
            let mut facts = current(
                db,
                scope,
                query,
                before(body)?,
                if compact { CONTEXT_FACTS } else { PAGE },
            )
            .await?;
            if compact {
                let mut remaining = CONTEXT_BYTES;
                facts.retain(|f| {
                    let size =
                        f.key.len() + f.value.len() + f.source.as_ref().map_or(0, String::len);
                    if size > remaining {
                        return false;
                    }
                    remaining -= size;
                    true
                });
            }
            Ok(json!({"facts": facts}))
        }
        "revisions" => {
            let facts: Vec<Fact> = sqlx::query_as(
                "SELECT id, thread, key, value, source, revision, actor, created_at FROM facts
                 WHERE thread = ?1 AND key = ?2 AND (?3 IS NULL OR revision < (
                    SELECT revision FROM facts WHERE thread = ?1 AND key = ?2 AND id = ?3
                 )) ORDER BY revision DESC LIMIT ?4",
            )
            .bind(thread)
            .bind(text(body, "key", 200)?)
            .bind(before(body)?)
            .bind(PAGE)
            .fetch_all(db)
            .await?;
            Ok(json!({"facts": facts}))
        }
        "trace" => store_trace(db, actor, thread, body).await,
        "traces" => {
            let traces = traces(db, thread, before(body)?, PAGE).await?;
            Ok(json!({"traces": traces}))
        }
        "get_trace" | "delete_trace" => {
            let trace_id = text(body, "id", 64)?;
            if !actor.owner()
                && !sqlx::query_scalar::<_, bool>(
                    "SELECT actor = ? FROM traces WHERE thread = ? AND id = ?",
                )
                .bind(&actor.id)
                .bind(thread)
                .bind(trace_id)
                .fetch_one(&mut *db)
                .await?
            {
                return Err(Error::forbidden(
                    "Only the trace author or workspace owner can read or delete raw traces",
                ));
            }
            if op == "delete_trace" {
                sqlx::query("DELETE FROM traces WHERE thread = ? AND id = ? RETURNING id")
                    .bind(thread)
                    .bind(trace_id)
                    .fetch_one(&mut *db)
                    .await?;
                record(db, thread, &actor.id, "trace.deleted", trace_id).await?;
                Ok(json!({"id":trace_id}))
            } else {
                get_trace(db, thread, trace_id).await
            }
        }
        _ => Err(Error::missing("Unknown knowledge operation")),
    }
}

fn before(body: &Value) -> Result<Option<&str>> {
    if body["before"].is_null() {
        Ok(None)
    } else {
        text(body, "before", 64).map(Some)
    }
}

async fn remember(db: &mut Db, actor: &Actor, thread: &str, body: &Value) -> Result<Value> {
    let key = text(body, "key", 200)?;
    let value = text(body, "value", 4096)?;
    let source = if body["source"].is_null() {
        None
    } else {
        Some(text(body, "source", 1024)?)
    };
    let revision = if let Some(expected) = body.get("expected").filter(|v| !v.is_null()) {
        let expected = expected
            .as_i64()
            .filter(|n| *n > 0)
            .ok_or_else(|| Error::bad("expected must be a positive revision"))?;
        if !actor.owner() && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM facts WHERE thread = ? AND key = ? AND actor = 'owner' AND searchable IS NOT NULL)",
        ).bind(thread).bind(key).fetch_one(&mut *db).await? {
            return Err(Error::forbidden("Only the workspace owner can revise an owner-authored fact"));
        }
        let changed = sqlx::query(
            "UPDATE facts SET searchable = NULL WHERE thread = ? AND key = ? AND revision = ? AND searchable IS NOT NULL",
        ).bind(thread).bind(key).bind(expected).execute(&mut *db).await?;
        if changed.rows_affected() != 1 {
            return Err(Error::conflict(
                "Fact changed or missing; read revisions before updating",
            ));
        }
        expected + 1
    } else {
        1
    };
    let searchable = format!("{key}\n{value}\n{}", source.unwrap_or_default()).to_lowercase();
    let fact: Fact = sqlx::query_as(
        "INSERT INTO facts(id, thread, key, value, source, revision, actor, created_at, searchable)
         VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING
         RETURNING id, thread, key, value, source, revision, actor, created_at",
    )
    .bind(id())
    .bind(thread)
    .bind(key)
    .bind(value)
    .bind(source)
    .bind(revision)
    .bind(&actor.id)
    .bind(now())
    .bind(searchable)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(|| {
        Error::conflict("Fact already exists; supply its current revision as expected")
    })?;
    record(
        db,
        thread,
        &actor.id,
        "fact.remembered",
        &format!("{key}, r{revision}"),
    )
    .await?;
    Ok(serde_json::to_value(fact)?)
}

async fn current(
    db: &mut Db,
    scope: Scope<'_>,
    query: &str,
    before: Option<&str>,
    limit: i64,
) -> Result<Vec<Fact>> {
    let mut sql = sqlx::QueryBuilder::new(
        "SELECT id, thread, key, value, source, revision, actor, created_at FROM facts
         WHERE searchable IS NOT NULL AND ",
    );
    scope.predicate(&mut sql);
    if !query.is_empty() {
        sql.push(" AND instr(searchable, ")
            .push_bind(query.to_lowercase())
            .push(")");
    }
    if let Some(cursor) = before {
        sql.push(" AND seq < (SELECT seq FROM facts WHERE id=")
            .push_bind(cursor)
            .push(" AND ");
        scope.predicate(&mut sql);
        sql.push(")");
    }
    sql.push(" ORDER BY seq DESC LIMIT ").push_bind(limit);
    Ok(sql.build_query_as().fetch_all(db).await?)
}

async fn store_trace(db: &mut Db, actor: &Actor, thread: &str, body: &Value) -> Result<Value> {
    let title = text(body, "title", 200)?;
    let jsonl = body["jsonl"]
        .as_str()
        .ok_or_else(|| Error::bad("jsonl must be a string"))?;
    sts::validate(jsonl)?;
    let trace: Trace = sqlx::query_as(
        "INSERT INTO traces(id, thread, title, actor, created_at, jsonl) VALUES(?, ?, ?, ?, ?, ?)
         RETURNING id, thread, title, actor, created_at",
    )
    .bind(id())
    .bind(thread)
    .bind(title)
    .bind(&actor.id)
    .bind(now())
    .bind(jsonl)
    .fetch_one(&mut *db)
    .await?;
    record(db, thread, &actor.id, "trace.stored", &trace.id).await?;
    Ok(serde_json::to_value(trace)?)
}

async fn traces(db: &mut Db, thread: &str, before: Option<&str>, limit: i64) -> Result<Vec<Trace>> {
    Ok(sqlx::query_as(
        "SELECT id, thread, title, actor, created_at FROM traces
         WHERE thread = ?1 AND (?2 IS NULL OR seq < (SELECT seq FROM traces WHERE thread = ?1 AND id = ?2))
         ORDER BY seq DESC LIMIT ?3",
    ).bind(thread).bind(before).bind(limit).fetch_all(db).await?)
}

async fn get_trace(db: &mut Db, thread: &str, trace_id: &str) -> Result<Value> {
    let (title, author, created_at, jsonl): (String, String, i64, String) = sqlx::query_as(
        "SELECT title, actor, created_at, jsonl FROM traces WHERE thread = ? AND id = ?",
    )
    .bind(thread)
    .bind(trace_id)
    .fetch_one(db)
    .await?;
    let mut trace = json!({"id": trace_id, "thread": thread, "title": title, "actor": author, "created_at": created_at});
    trace["jsonl"] = Value::String(jsonl);
    Ok(trace)
}
