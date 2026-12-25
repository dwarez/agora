mod brief;
#[cfg(test)]
mod tests;

use crate::{Actor, Db, Error, Result, budget, id, messaging, now, record};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, SqlitePool};

pub(crate) const SCHEMA: &str = include_str!("worker/schema.sql");
pub(crate) const NAME: &str = "Agora local";
const BRIEF: &str = "agora.brief";
const LOOKUP: &str = "agora.lookup";

#[derive(Serialize, FromRow)]
struct Run {
    id: String,
    topic: String,
    actor: String,
    created_at: i64,
    completed_at: Option<i64>,
    status: String,
    reply: Option<String>,
}

pub(crate) async fn snapshot(db: &mut Db, actor: &Actor, thread: &str) -> Result<Value> {
    let state: Option<(String, bool)> =
        sqlx::query_as("SELECT actor, enabled FROM local_workers WHERE thread=?")
            .bind(thread)
            .fetch_optional(&mut *db)
            .await?;
    let Some((worker, enabled)) = state else {
        return Ok(json!({"enabled":false,"actor":null,"pending":0,"completed":0,"recent":[]}));
    };
    let recent: Vec<Run> = sqlx::query_as(
        "SELECT m.id,m.actor,m.topic,m.created_at,r.completed_at,
            CASE WHEN m.withdrawal IS NOT NULL THEN 'withdrawn' ELSE r.status END AS status,
            CASE WHEN ? OR m.actor=? THEN r.reply END AS reply
         FROM local_runs r JOIN messages m ON m.seq=r.request
         WHERE r.thread=? ORDER BY r.request DESC LIMIT 30",
    )
    .bind(actor.owner())
    .bind(&actor.id)
    .bind(thread)
    .fetch_all(&mut *db)
    .await?;
    let (pending, completed): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT COUNT(*) FROM local_runs WHERE thread=?1 AND status='queued'),
                (SELECT COUNT(*) FROM local_runs WHERE thread=?1 AND status='completed')",
    )
    .bind(thread)
    .fetch_one(db)
    .await?;
    Ok(
        json!({"enabled":enabled,"actor":worker,"pending":pending,"completed":completed,"recent":recent}),
    )
}

pub(crate) async fn configure(db: &mut Db, actor: &Actor, t: &str, b: &Value) -> Result<Value> {
    actor.require_owner()?;
    let enabled = b["enabled"]
        .as_bool()
        .ok_or_else(|| Error::bad("enabled must be a boolean"))?;
    let previous: Option<bool> =
        sqlx::query_scalar("SELECT enabled FROM local_workers WHERE thread=?")
            .bind(t)
            .fetch_optional(&mut *db)
            .await?;
    if previous.unwrap_or(false) == enabled {
        return snapshot(db, actor, t).await;
    }
    if previous.is_none() {
        let key = id();
        sqlx::query("INSERT INTO actors(id,name,thread,harness) VALUES(?,?,?,'local')")
            .bind(&key)
            .bind(NAME)
            .bind(t)
            .execute(&mut *db)
            .await?;
        sqlx::query("INSERT INTO local_workers(thread,actor,enabled) VALUES(?,?,1)")
            .bind(t)
            .bind(key)
            .execute(&mut *db)
            .await?;
    } else {
        sqlx::query("UPDATE local_workers SET enabled=? WHERE thread=?")
            .bind(enabled)
            .bind(t)
            .execute(&mut *db)
            .await?;
    }
    if enabled {
        record(
            db,
            t,
            &actor.id,
            "worker.enabled",
            "New agora.brief and agora.lookup requests will be queued",
        )
        .await?;
    } else {
        let released = sqlx::query(
            "UPDATE local_runs SET status='released' WHERE thread=? AND status='queued'",
        )
        .bind(t)
        .execute(&mut *db)
        .await?
        .rows_affected();
        record(
            db,
            t,
            &actor.id,
            "worker.disabled",
            &format!("Released {released} requests to subscribers"),
        )
        .await?;
    }
    snapshot(db, actor, t).await
}

pub(crate) async fn enqueue(db: &mut Db, thread: &str, request: i64, topic: &str) -> Result<()> {
    if matches!(topic, BRIEF | LOOKUP) {
        sqlx::query("INSERT INTO local_runs(request,thread,status) SELECT ?,thread,'queued' FROM local_workers WHERE thread=? AND enabled=1")
            .bind(request).bind(thread).execute(db).await?;
    }
    Ok(())
}

#[derive(FromRow)]
struct Job {
    request: i64,
    id: String,
    thread: String,
    topic: String,
    body: String,
    sender: String,
    worker: String,
}

// A job has no external effects. Losing the transaction loses the reply, ack and action debit together.
async fn execute(db: &mut Db, job: Job) -> Result<()> {
    let t = &job.thread;
    let worker = Actor {
        id: job.worker,
        name: NAME.to_owned(),
        thread: Some(t.clone()),
    };
    let content = match job.topic.as_str() {
        BRIEF => brief::handoff(db, t, job.request).await?,
        LOOKUP => brief::lookup(db, t, &job.body).await?,
        _ => return Err(Error::bad("Unknown local task")),
    };
    let reply=messaging::send(db,&worker,t,&json!({"kind":"direct","topic":job.topic,"body":content,"to":job.sender,"reply_to":job.id})).await?;
    let ts = now();
    sqlx::query("UPDATE messages SET status='acked',claimed_by=?,attempt=attempt+1 WHERE seq=?")
        .bind(&worker.id)
        .bind(job.request)
        .execute(&mut *db)
        .await?;
    sqlx::query("INSERT INTO deliveries(message,actor,acked) VALUES(?,?,1)")
        .bind(&job.id)
        .bind(&worker.id)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE local_runs SET status='completed',reply=?,completed_at=? WHERE request=?")
        .bind(reply)
        .bind(ts)
        .bind(job.request)
        .execute(&mut *db)
        .await?;
    sqlx::query("UPDATE actors SET last_seen=? WHERE id=?")
        .bind(ts)
        .bind(&worker.id)
        .execute(&mut *db)
        .await?;
    record(
        db,
        t,
        &worker.id,
        "worker.completed",
        &format!("{} for request {}", job.topic, job.id),
    )
    .await
}

pub(crate) async fn step(pool: &SqlitePool) -> Result<Option<String>> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let queued:Vec<(String,i64)>=sqlx::query_as(
        "SELECT thread,min(request) AS head FROM local_runs WHERE status='queued' GROUP BY thread ORDER BY head")
        .fetch_all(&mut *tx).await?;
    for (thread, request) in queued {
        if let budget::Admission::Denied(_) = budget::admit(&mut tx, &thread, 0).await? {
            continue;
        }
        let job:Job=sqlx::query_as(
            "SELECT m.seq AS request,m.id,m.thread,m.topic,m.body,m.actor AS sender,w.actor AS worker
             FROM messages m JOIN local_workers w ON w.thread=m.thread
             WHERE m.seq=? AND m.thread=? AND w.enabled=1 AND m.status='open' AND m.kind='request'")
            .bind(request).bind(&thread).fetch_one(&mut *tx).await?;
        execute(&mut tx, job).await?;
        tx.commit().await?;
        return Ok(Some(thread));
    }
    tx.commit().await?;
    Ok(None)
}
