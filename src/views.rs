use crate::{Actor, Db, Error, Result, budget, knowledge, messaging, now, text};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, QueryBuilder, types::Json};

#[derive(Serialize, FromRow)]
struct Thread {
    id: String,
    title: String,
    created_at: i64,
    activity_seq: i64,
    pending: i64,
}
#[derive(Serialize, FromRow)]
struct Agent {
    id: String,
    name: String,
    topics: Json<Vec<String>>,
    last_seen: Option<i64>,
    harness: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    steering: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_name: Option<String>,
    online: bool,
    revoked: bool,
    local: bool,
}
#[derive(Serialize, FromRow)]
pub(crate) struct Event {
    seq: i64,
    thread: String,
    actor: String,
    actor_name: String,
    kind: String,
    detail: String,
    created_at: i64,
}

pub(crate) async fn events(db: &mut Db, thread: Option<&str>, b: &Value) -> Result<Vec<Event>> {
    let before = b["before"].as_i64().unwrap_or(i64::MAX);
    let limit = b["limit"].as_i64().unwrap_or(200).clamp(1, 500);
    let bound = |key: &str| match &b[key] {
        Value::Null => Ok(None),
        v => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::bad(format!("{key} must be an integer in milliseconds"))),
    };
    let start = bound("day_start")?;
    let end = bound("day_end")?;
    if let (Some(start), Some(end)) = (start, end)
        && end <= start
    {
        return Err(Error::bad("day_end must be after day_start"));
    }
    let mut sql = QueryBuilder::new(
        "SELECT e.*,a.name AS actor_name FROM events e JOIN actors a ON a.id=e.actor
         WHERE e.seq < ",
    );
    sql.push_bind(before);
    if let Some(t) = thread {
        sql.push(" AND e.thread = ").push_bind(t);
    }
    if let Some(start) = start {
        sql.push(" AND e.created_at >= ").push_bind(start);
    }
    if let Some(end) = end {
        sql.push(" AND e.created_at < ").push_bind(end);
    }
    if !b["actor"].is_null() {
        sql.push(" AND e.actor = ").push_bind(text(b, "actor", 64)?);
    }
    if !b["category"].is_null() {
        sql.push(" AND substr(e.kind,1,instr(e.kind || '.', '.')-1) = ")
            .push_bind(text(b, "category", 64)?);
    }
    match &b["query"] {
        Value::Null => {}
        Value::String(s) if s.trim().is_empty() => {}
        _ => {
            sql.push(
                " AND e.kind NOT GLOB 'trace.*' AND e.kind != 'message.direct'
                  AND NOT (e.kind='message.acked' AND e.detail='Private message')
                  AND instr(lower(e.detail), lower(",
            )
            .push_bind(text(b, "query", 200)?)
            .push("))");
        }
    }
    sql.push(" ORDER BY e.seq DESC LIMIT ").push_bind(limit);
    Ok(sql.build_query_as().fetch_all(db).await?)
}

pub(crate) async fn sequence(db: &mut Db, a: &Actor) -> Result<i64> {
    Ok(match &a.thread {
        Some(t) => {
            sqlx::query_scalar("SELECT COALESCE(MAX(seq),0) FROM events WHERE thread=?")
                .bind(t)
                .fetch_one(db)
                .await?
        }
        None => {
            sqlx::query_scalar("SELECT COALESCE(MAX(seq),0) FROM events")
                .fetch_one(db)
                .await?
        }
    })
}

pub(crate) async fn snapshot(db: &mut Db, a: &Actor, thread: Option<&str>) -> Result<Value> {
    let threads: Vec<Thread> =
        sqlx::query_as("SELECT t.*,
            CASE WHEN ?1 THEN coalesce((SELECT seq FROM events WHERE thread=t.id
                AND kind NOT IN ('agent.online','agent.offline') AND kind NOT GLOB 'workspace.*'
                ORDER BY seq DESC LIMIT 1),0) ELSE 0 END AS activity_seq,
            CASE WHEN ?1 THEN
            (SELECT COUNT(*) FROM messages WHERE thread=t.id AND status='open' AND recipient='owner') +
            (SELECT COUNT(*) FROM messages WHERE thread=t.id AND status='uncertain') +
            (SELECT COUNT(*) FROM charges WHERE thread=t.id AND status='uncertain')
            ELSE 0 END AS pending
            FROM threads t WHERE ?1 OR t.id=?2 ORDER BY t.created_at DESC,t.rowid DESC")
            .bind(a.owner())
            .bind(&a.thread)
            .fetch_all(&mut *db)
            .await?;
    let selected = thread.or_else(|| threads.first().map(|t| t.id.as_str()));
    let mut out = json!({"me":{"id":a.id,"name":a.name},"seq":sequence(db,a).await?,"threads":threads,"thread":selected,
        "agents":[],"messages":[],"uncertain":[],"events":[],"facts":[],"traces":[],"charges":[],"budget":null,"worker":null});
    if a.owner() {
        out["workspace"] = budget::workspace::snapshot(db).await?;
    }
    if let Some(t) = selected {
        out["worker"] = crate::worker::snapshot(db, a, t).await?;
        let agents:Vec<Agent>=sqlx::query_as("SELECT a.id,a.name,a.topics,a.last_seen,a.harness,a.revoked,
              w.actor IS NOT NULL AS local, coalesce(w.enabled,c.expires>?1,0) AS online,
              CASE WHEN ?2 AND a.harness IN (?3,?4) AND c.expires>?1 AND NOT a.revoked AND w.actor IS NULL THEN c.id END AS steering,
              CASE WHEN ?2 AND a.harness IN (?3,?4) AND c.expires>?1 AND NOT a.revoked THEN n.name END AS session_name
              FROM actors a LEFT JOIN connections c ON a.id=c.actor LEFT JOIN local_workers w ON a.id=w.actor
              LEFT JOIN session_names n ON n.actor=a.id AND n.launch=c.session
              WHERE a.thread=?5 ORDER BY a.name")
            .bind(now()).bind(a.owner()).bind(crate::identity::OMP_STEERING).bind(crate::identity::PI_STEERING)
            .bind(t).fetch_all(&mut *db).await?;
        out["agents"] = serde_json::to_value(agents)?;
        out["messages"] = serde_json::to_value(messaging::history(db, a, t, None).await?)?;
        out["uncertain"] = serde_json::to_value(messaging::uncertain(db, t).await?)?;
        out["events"] = serde_json::to_value(events(db, Some(t), &Value::Null).await?)?;
        for extra in [
            budget::snapshot(db, t).await?,
            knowledge::snapshot(db, t).await?,
        ] {
            let Value::Object(fields) = extra else {
                return Err(Error::bad("Invalid snapshot section"));
            };
            out.as_object_mut().expect("snapshot object").extend(fields);
        }
    }
    Ok(out)
}
