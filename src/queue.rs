use crate::{Db, Error, Result, now, text, validate_topic};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::FromRow;

const WINDOW: usize = 40;
const STATES: &[&str] = &[
    "unmatched",
    "offline",
    "ready",
    "local",
    "claimed",
    "uncertain",
];

const BACKLOG: &str = "WITH availability AS (
    SELECT m.seq, m.status, r.request IS NOT NULL AS queued,
           COUNT(c.actor) AS subscribers, COUNT(l.id) AS online
    FROM messages m
    LEFT JOIN local_runs r ON r.request=m.seq AND r.status='queued'
    LEFT JOIN candidates c ON c.request=m.seq
        AND EXISTS(SELECT 1 FROM actors a WHERE a.id=c.actor AND a.revoked=0)
    LEFT JOIN connections l ON l.actor=c.actor AND l.expires>?2
    WHERE m.thread=?1 AND m.kind='request' AND m.status!='acked'
        AND (?3 IS NULL OR m.topic=?3)
    GROUP BY m.seq
), backlog AS (
    SELECT seq, subscribers, online,
        CASE WHEN status!='open' THEN status WHEN queued THEN 'local'
             WHEN subscribers=0 THEN 'unmatched' WHEN online=0 THEN 'offline'
             ELSE 'ready' END AS state
    FROM availability
)";

#[derive(FromRow, Serialize)]
struct Request {
    id: String,
    topic: String,
    preview: String,
    created_at: i64,
    actor: String,
    claimed_by: Option<String>,
    attempt: i64,
    state: String,
    subscribers: i64,
    online: i64,
}

pub(crate) async fn page(db: &mut Db, t: &str, b: &Value) -> Result<Value> {
    let state = match &b["state"] {
        Value::Null => None,
        Value::String(s) if STATES.contains(&s.as_str()) => Some(s.as_str()),
        _ => return Err(Error::bad("Unknown queue state")),
    };
    let topic = if b["topic"].is_null() {
        None
    } else {
        let topic = text(b, "topic", 128)?;
        validate_topic(topic, false)?;
        Some(topic)
    };
    let after: i64 = if b["after"].is_null() {
        0
    } else {
        sqlx::query_scalar("SELECT seq FROM messages WHERE thread=? AND kind='request' AND id=?")
            .bind(t)
            .bind(text(b, "after", 64)?)
            .fetch_one(&mut *db)
            .await?
    };
    let ts = now();
    let counts_sql = format!("{BACKLOG} SELECT state, count(*) FROM backlog GROUP BY state");
    let counts: Vec<(String, i64)> = sqlx::query_as(sqlx::AssertSqlSafe(counts_sql))
        .bind(t)
        .bind(ts)
        .bind(topic)
        .fetch_all(&mut *db)
        .await?;
    let mut totals = json!({});
    for &key in STATES {
        totals[key] = json!(0);
    }
    for (state, n) in counts {
        totals[state] = json!(n);
    }
    let rows_sql = format!(
        "{BACKLOG}
        SELECT m.id, m.topic, substr(m.body,1,240) AS preview, m.created_at,
               m.actor, m.claimed_by, m.attempt, b.state, b.subscribers, b.online
        FROM backlog b JOIN messages m ON m.seq=b.seq
        WHERE b.seq>?4 AND (?5 IS NULL OR b.state=?5)
        ORDER BY b.seq LIMIT ?6"
    );
    let mut requests: Vec<Request> = sqlx::query_as(sqlx::AssertSqlSafe(rows_sql))
        .bind(t)
        .bind(ts)
        .bind(topic)
        .bind(after)
        .bind(state)
        .bind(WINDOW as i64 + 1)
        .fetch_all(db)
        .await?;
    let more = requests.len() > WINDOW;
    requests.truncate(WINDOW);
    Ok(json!({"counts":totals,"requests":requests,"more":more}))
}
