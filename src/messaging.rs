mod decision;
mod trail;

use crate::{Actor, Db, Error, Result, budget, id, now, record, text};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, types::Json};

pub fn validate_topic(topic: &str, pattern: bool) -> Result<()> {
    if topic.is_empty()
        || topic.len() > 128
        || !topic.split('.').all(|segment| {
            !segment.is_empty()
                && ((pattern && matches!(segment, "#" | "*"))
                    || segment
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')))
        })
    {
        if topic.split('.').any(str::is_empty) {
            return Err(Error::bad("Topic contains an empty segment"));
        }
        return Err(Error::bad(
            "Topics use dot-separated letters, digits, _ or -. Patterns also accept * and # segments.",
        ));
    }
    Ok(())
}

pub fn matches_topic(pattern: &str, topic: &str) -> bool {
    if pattern == "#" || pattern == topic {
        return true;
    }
    let mut keys = topic.split('.');
    let mut parts = pattern.split('.');
    let mut backtrack = None;
    loop {
        let saved = keys.clone();
        match (parts.next(), keys.next()) {
            (None, None) => return true,
            (Some("#"), _) => {
                keys = saved;
                backtrack = Some((parts.clone(), keys.clone()));
            }
            (Some(p), Some(k)) if p == "*" || p == k => {}
            _ => {
                let Some((tail, remaining)) = &mut backtrack else {
                    return false;
                };
                if remaining.next().is_none() {
                    return false;
                }
                parts = tail.clone();
                keys = remaining.clone();
            }
        }
    }
}

#[derive(Serialize, FromRow)]
pub(crate) struct Message {
    id: String,
    thread: String,
    actor: String,
    #[sqlx(rename = "display_kind")]
    kind: String,
    topic: String,
    body: String,
    #[sqlx(rename = "recipient")]
    to: Option<String>,
    reply_to: Option<String>,
    created_at: i64,
    #[sqlx(rename = "display_status")]
    status: String,
    attempt: i64,
    withdrawal: Option<String>,
    claimed_by: Option<String>,
    acks: Json<Vec<String>>,
    recipients: Json<Vec<String>>,
}
const FIELDS:&str="SELECT m.*,
    CASE WHEN m.kind='direct' AND m.connection IS NOT NULL THEN 'steer' ELSE m.kind END AS display_kind,
    CASE WHEN m.withdrawal IS NOT NULL THEN 'withdrawn'
         WHEN m.kind='direct' AND m.connection IS NOT NULL AND m.status='open'
              AND NOT EXISTS(SELECT 1 FROM connections WHERE id=m.connection) THEN 'expired'
         ELSE m.status END AS display_status,
    (SELECT json_group_array(actor) FROM deliveries WHERE message=m.id AND acked=1) AS acks,
    (SELECT json_group_array(actor) FROM deliveries WHERE message=m.id) AS recipients FROM messages m ";

const VISIBLE: &str = "(m.recipient IS NULL OR m.recipient=? OR m.actor=? OR ?)";

async fn one(db: &mut Db, a: &Actor, t: &str, key: &str) -> Result<Message> {
    let q = format!("{FIELDS} WHERE m.thread=? AND m.id=? AND {VISIBLE}");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(q))
        .bind(t)
        .bind(key)
        .bind(&a.id)
        .bind(&a.id)
        .bind(a.owner())
        .fetch_one(db)
        .await?)
}

async fn cursor(
    db: &mut Db,
    a: &Actor,
    t: &str,
    before: Option<&str>,
    parent: Option<&str>,
) -> Result<i64> {
    let Some(key) = before else {
        return Ok(i64::MAX);
    };
    let query = format!(
        "SELECT m.seq FROM messages m WHERE m.thread=? AND m.id=? AND {VISIBLE}
                         AND (?6 IS NULL OR m.reply_to=?6)"
    );
    Ok(sqlx::query_scalar(sqlx::AssertSqlSafe(query))
        .bind(t)
        .bind(key)
        .bind(&a.id)
        .bind(&a.id)
        .bind(a.owner())
        .bind(parent)
        .fetch_one(db)
        .await?)
}

async fn conversation(db: &mut Db, a: &Actor, t: &str, m: Message, body: &Value) -> Result<Value> {
    let before = if body["before"].is_null() {
        None
    } else {
        Some(text(body, "before", 64)?)
    };
    let position = cursor(db, a, t, before, Some(&m.id)).await?;
    let query = format!(
        "{FIELDS} WHERE m.thread=? AND m.reply_to=? AND m.seq<? AND {VISIBLE}
                         ORDER BY m.seq DESC LIMIT 21"
    );
    let mut replies: Vec<Message> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(t)
        .bind(&m.id)
        .bind(position)
        .bind(&a.id)
        .bind(&a.id)
        .bind(a.owner())
        .fetch_all(db)
        .await?;
    let more = replies.len() > 20;
    replies.truncate(20);
    Ok(json!({"message":m,"replies":replies,"more":more}))
}

pub(crate) async fn history(
    db: &mut Db,
    a: &Actor,
    t: &str,
    filter: Option<&Value>,
) -> Result<Vec<Message>> {
    let b = filter.unwrap_or(&Value::Null);
    let optional = |key: &str, max| {
        if b[key].is_null() {
            Ok(None)
        } else {
            text(b, key, max).map(Some)
        }
    };
    let cursor = cursor(db, a, t, optional("before", 64)?, None).await?;
    let archived_by = match b["archived"] {
        Value::Bool(true) => Some(a.id.as_str()),
        Value::Null | Value::Bool(false) => None,
        _ => return Err(Error::bad("Expected archived to be a boolean")),
    };
    let query = optional("query", 200)?;
    let kind = optional("kind", 16)?;
    if !matches!(kind, None | Some("event" | "request" | "direct" | "steer")) {
        return Err(Error::bad("Expected event, request, direct or steer"));
    }
    let topic = optional("topic", 128)?;
    if let Some(topic) = topic {
        validate_topic(topic, false)?;
    }
    let q = format!(
        "{FIELDS} WHERE m.thread=? AND m.seq<? AND {VISIBLE}
         AND (?6 IS NULL OR display_kind=?6) AND (?7 IS NULL OR m.topic=?7)
         AND (?8 IS NULL OR EXISTS (SELECT 1 FROM deliveries d WHERE d.message=m.id AND d.actor=?8 AND d.acked=1))
         AND (?9 IS NULL OR instr(lower(m.topic),lower(?9)) OR instr(lower(m.body),lower(?9)))
         ORDER BY m.seq DESC LIMIT 200"
    );
    let mut rows = sqlx::query_as(sqlx::AssertSqlSafe(q))
        .bind(t)
        .bind(cursor)
        .bind(&a.id)
        .bind(&a.id)
        .bind(a.owner())
        .bind(kind)
        .bind(topic)
        .bind(archived_by)
        .bind(query)
        .fetch_all(db)
        .await?;
    rows.reverse();
    Ok(rows)
}

pub(crate) async fn uncertain(db: &mut Db, t: &str) -> Result<Vec<Message>> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{FIELDS} WHERE m.thread=? AND status='uncertain' ORDER BY m.seq"
    )))
    .bind(t)
    .fetch_all(db)
    .await?)
}

pub(crate) async fn bind_requests(
    db: &mut Db,
    t: &str,
    agent: &str,
    patterns: &[&str],
) -> Result<()> {
    sqlx::query("DELETE FROM candidates WHERE actor=?")
        .bind(agent)
        .execute(&mut *db)
        .await?;
    if patterns.is_empty() {
        return Ok(());
    }
    let pending:Vec<(i64,String)>=sqlx::query_as("SELECT seq,topic FROM messages WHERE thread=? AND actor<>? AND kind='request' AND status!='acked'").bind(t).bind(agent).fetch_all(&mut *db).await?;
    for (seq, topic) in pending {
        if patterns.iter().any(|pat| matches_topic(pat, &topic)) {
            sqlx::query("INSERT INTO candidates VALUES(?,?)")
                .bind(agent)
                .bind(seq)
                .execute(&mut *db)
                .await?;
        }
    }
    Ok(())
}

async fn inbox(db: &mut Db, a: &Actor, t: &str, b: &Value) -> Result<Value> {
    if b["kind"] == "steer" {
        let connection = text(b, "connection", 64)?;
        let q = format!(
            "{FIELDS} WHERE m.thread=? AND m.status='open' AND m.kind='direct' AND m.actor='owner'
             AND m.recipient=? AND m.connection=? ORDER BY m.seq LIMIT 1"
        );
        let messages: Vec<Message> = sqlx::query_as(sqlx::AssertSqlSafe(q))
            .bind(t)
            .bind(&a.id)
            .bind(connection)
            .fetch_all(db)
            .await?;
        return Ok(json!({"messages":messages,"more":false}));
    }
    let after = if b["after"].is_null() {
        0
    } else {
        cursor(db, a, t, Some(text(b, "after", 64)?), None).await?
    };
    let key = if b["id"].is_null() {
        None
    } else {
        Some(text(b, "id", 64)?)
    };
    let topic = if b["topic"].is_null() {
        None
    } else {
        let t = text(b, "topic", 128)?;
        validate_topic(t, false)?;
        Some(t)
    };
    let kind = if b["kind"].is_null() {
        None
    } else {
        Some(text(b, "kind", 16)?)
    };
    if !matches!(kind, None | Some("event" | "direct" | "request")) {
        return Err(Error::bad("Expected event, request or direct"));
    }
    let parent = if b["reply_to"].is_null() {
        None
    } else {
        Some(text(b, "reply_to", 64)?)
    };
    let q=format!("{FIELDS} WHERE m.thread=?1 AND m.seq>?2 AND (?3 IS NULL OR m.id=?3)
        AND (?5 IS NULL OR m.topic=?5) AND (?6 IS NULL OR m.kind=?6)
        AND (?7 IS NULL OR m.reply_to=?7) AND m.seq IN (
        SELECT m.seq FROM deliveries d JOIN messages m ON m.id=d.message WHERE d.actor=?4 AND d.acked=0
        UNION SELECT c.request FROM candidates c JOIN messages m ON m.seq=c.request WHERE c.actor=?4 AND m.status='open'
          AND NOT EXISTS(SELECT 1 FROM local_runs r WHERE r.request=c.request AND r.status='queued')
        UNION SELECT seq FROM messages WHERE claimed_by=?4 AND status='claimed'
    ) ORDER BY m.seq LIMIT 201");
    let mut messages: Vec<Message> = sqlx::query_as(sqlx::AssertSqlSafe(q))
        .bind(t)
        .bind(after)
        .bind(key)
        .bind(&a.id)
        .bind(topic)
        .bind(kind)
        .bind(parent)
        .fetch_all(db)
        .await?;
    let more = messages.len() > 200;
    messages.truncate(200);
    Ok(json!({"messages":messages,"more":more}))
}

struct Outgoing<'a> {
    kind: &'a str,
    topic: &'a str,
    body: &'a str,
    to: Option<&'a str>,
    reply_to: Option<&'a str>,
}
impl Outgoing<'_> {
    async fn publish(&self, db: &mut Db, a: &Actor, t: &str) -> Result<String> {
        let key = id();
        let status = if self.kind == "event" {
            "published"
        } else {
            "open"
        };
        let seq=sqlx::query("INSERT INTO messages(id,thread,actor,kind,topic,body,recipient,reply_to,created_at,status) VALUES(?,?,?,?,?,?,?,?,?,?)")
            .bind(&key).bind(t).bind(&a.id).bind(self.kind).bind(self.topic).bind(self.body).bind(self.to).bind(self.reply_to).bind(now()).bind(status).execute(&mut *db).await?.last_insert_rowid();
        if let Some(to) = self.to {
            sqlx::query("INSERT INTO deliveries(message,actor) VALUES(?,?)")
                .bind(&key)
                .bind(to)
                .execute(&mut *db)
                .await?;
        } else {
            let subscribers: Vec<(String, Json<Vec<String>>)> = sqlx::query_as(
                "SELECT id,topics FROM actors WHERE thread=? AND revoked=0 AND id<>?",
            )
            .bind(t)
            .bind(&a.id)
            .fetch_all(&mut *db)
            .await?;
            for (agent, patterns) in subscribers {
                if !patterns.iter().any(|pat| matches_topic(pat, self.topic)) {
                    continue;
                }
                if self.kind == "request" {
                    sqlx::query("INSERT INTO candidates VALUES(?,?)")
                        .bind(agent)
                        .bind(seq)
                        .execute(&mut *db)
                        .await?;
                } else {
                    sqlx::query("INSERT INTO deliveries(message,actor) VALUES(?,?)")
                        .bind(&key)
                        .bind(agent)
                        .execute(&mut *db)
                        .await?;
                }
            }
        }
        if self.kind == "request" {
            crate::worker::enqueue(db, t, seq, self.topic).await?;
        }
        let detail = if self.to.is_some() {
            "Private message".to_owned()
        } else {
            format!(
                "{}: {}",
                self.topic,
                self.body.chars().take(240).collect::<String>()
            )
        };
        record(db, t, &a.id, &format!("message.{}", self.kind), &detail).await?;
        Ok(key)
    }
}

async fn steer(db: &mut Db, a: &Actor, t: &str, b: &Value) -> Result<String> {
    a.require_owner()?;
    if !b["reply_to"].is_null() {
        return Err(Error::bad("Steering cannot be a reply"));
    }
    let key = id();
    let result = sqlx::query(
        "INSERT INTO messages(id,thread,actor,kind,topic,body,recipient,created_at,status,connection)
         SELECT ?,a.thread,'owner','direct','agora.steer',?,a.id,?3,'open',c.id
         FROM connections c JOIN actors a ON a.id=c.actor
         WHERE a.thread=?4 AND a.id=?5 AND c.id=?6 AND c.expires>?3 AND a.harness IN (?7,?8) AND a.revoked=0
           AND NOT EXISTS(SELECT 1 FROM local_workers WHERE actor=a.id)"
    )
    .bind(&key).bind(text(b,"body",16384)?).bind(now()).bind(t)
    .bind(text(b,"to",64)?).bind(text(b,"session",64)?)
    .bind(crate::identity::OMP_STEERING).bind(crate::identity::PI_STEERING)
    .execute(&mut *db).await?;
    if result.rows_affected() != 1 {
        return Err(Error::conflict(
            "That agent session is no longer available. Select a connected session.",
        ));
    }
    record(db, t, &a.id, "message.direct", "Private message").await?;
    Ok(key)
}

pub(crate) async fn send(db: &mut Db, a: &Actor, t: &str, b: &Value) -> Result<String> {
    let kind = text(b, "kind", 16)?;
    if kind == "steer" {
        return steer(db, a, t, b).await;
    }
    let topic = text(b, "topic", 128)?;
    validate_topic(topic, false)?;
    let body = text(b, "body", 16384)?;
    let to = match kind {
        "direct" => {
            let target = text(b, "to", 64)?;
            if target == a.id {
                return Err(Error::bad("Choose a different recipient"));
            }
            if target != "owner" {
                sqlx::query(
                    "SELECT 1 FROM actors WHERE thread=? AND id=? AND revoked=0
                    AND NOT EXISTS(SELECT 1 FROM local_workers w WHERE w.actor=actors.id)",
                )
                .bind(t)
                .bind(target)
                .fetch_one(&mut *db)
                .await?;
            }
            Some(target)
        }
        "event" | "request" if b["to"].is_null() => None,
        _ => {
            return Err(Error::bad(
                "Use event or request without a recipient, or direct with a recipient",
            ));
        }
    };
    let reply_to = if b["reply_to"].is_null() {
        None
    } else {
        let parent = text(b, "reply_to", 64)?;
        let original = one(db, a, t, parent).await?;
        if original.to.is_some()
            && (original.to.as_deref() != Some(&a.id) || to != Some(original.actor.as_str()))
        {
            return Err(Error::forbidden(
                "Direct replies must go back to the sender",
            ));
        }
        Some(parent)
    };
    let outgoing = Outgoing {
        kind,
        topic,
        body,
        to,
        reply_to,
    };
    let key = outgoing.publish(db, a, t).await?;
    if kind == "event"
        && let Some(dest) = budget::route(db, t, a, topic).await?
    {
        Outgoing {
            kind: "request",
            topic: &dest,
            reply_to: Some(&key),
            ..outgoing
        }
        .publish(db, a, t)
        .await?;
    }
    Ok(key)
}

async fn claim(db: &mut Db, a: &Actor, t: &str, b: &Value, m: &Message) -> Result<()> {
    let conn = text(b, "connection", 64)?;
    if m.kind != "request" || m.status != "open" {
        return Err(Error::conflict("Request is not open"));
    }
    if let Some(attempt) = b.get("attempt")
        && attempt.as_i64() != Some(m.attempt)
    {
        return Err(Error::conflict(
            "Request was requeued. Review the current attempt first.",
        ));
    }
    let eligible:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM candidates c JOIN messages m ON c.request=m.seq WHERE m.id=? AND c.actor=?
        AND NOT EXISTS(SELECT 1 FROM local_runs r WHERE r.request=c.request AND r.status='queued'))")
        .bind(&m.id).bind(&a.id).fetch_one(&mut *db).await?;
    if !eligible {
        return Err(Error::forbidden(
            "This request is not available to your subscription",
        ));
    }
    sqlx::query("UPDATE messages SET status='claimed',claimed_by=?,connection=?,attempt=attempt+1 WHERE id=?")
        .bind(&a.id)
        .bind(conn)
        .bind(&m.id)
        .execute(&mut *db)
        .await?;
    record(
        db,
        t,
        &a.id,
        "request.claimed",
        &format!("{} [{}] attempt {}", m.topic, m.id, m.attempt + 1),
    )
    .await
}

async fn ack(db: &mut Db, a: &Actor, t: &str, b: &Value, m: &Message) -> Result<()> {
    if m.kind == "steer" {
        let changed = sqlx::query(
            "UPDATE messages SET status='acked' WHERE id=? AND actor='owner' AND recipient=?
             AND connection=? AND status='open'",
        )
        .bind(&m.id)
        .bind(&a.id)
        .bind(text(b, "connection", 64)?)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(Error::conflict(
                "Steering is no longer pending for this session",
            ));
        }
    } else if m.kind == "request" {
        let conn = text(b, "connection", 64)?;
        let count=sqlx::query("UPDATE messages SET status='acked',connection=NULL WHERE id=? AND claimed_by=? AND connection=? AND status='claimed'")
            .bind(&m.id).bind(&a.id).bind(conn).execute(&mut *db).await?.rows_affected();
        if count != 1 {
            return Err(Error::conflict("A live claim is required"));
        }
        sqlx::query("INSERT INTO deliveries VALUES(?,?,1)")
            .bind(&m.id)
            .bind(&a.id)
            .execute(&mut *db)
            .await?;
    } else {
        let count =
            sqlx::query("UPDATE deliveries SET acked=1 WHERE message=? AND actor=? AND acked=0")
                .bind(&m.id)
                .bind(&a.id)
                .execute(&mut *db)
                .await?
                .rows_affected();
        if count != 1 {
            return Err(Error::conflict("No pending delivery"));
        }
        if m.kind == "direct" {
            sqlx::query("UPDATE messages SET status='acked' WHERE id=?")
                .bind(&m.id)
                .execute(&mut *db)
                .await?;
        }
    }
    record(
        db,
        t,
        &a.id,
        "message.acked",
        if m.to.is_some() {
            "Private message"
        } else {
            &m.topic
        },
    )
    .await
}

pub(crate) async fn handle(db: &mut Db, a: &Actor, t: &str, op: &str, b: &Value) -> Result<Value> {
    let key = match op {
        "send" => send(db, a, t, b).await?,
        "history" => return Ok(json!({"messages":history(db,a,t,Some(b)).await?})),
        "inbox" => return inbox(db, a, t, b).await,
        "trail" => return trail::page(db, a, t, b).await,
        _ => {
            let m = one(db, a, t, text(b, "id", 64)?).await?;
            match op {
                "message" => return conversation(db, a, t, m, b).await,
                "claim" => claim(db, a, t, b, &m).await?,
                "ack" => ack(db, a, t, b, &m).await?,
                "finish" => {
                    if m.kind != "request" {
                        return Err(Error::bad("Only claimed requests can be finished"));
                    }
                    ack(db, a, t, b, &m).await?;
                    let reply_id = send(
                        db,
                        a,
                        t,
                        &json!({
                            "kind":"direct","topic":m.topic,"to":m.actor,
                            "body":text(b,"body",16384)?,"reply_to":m.id
                        }),
                    )
                    .await?;
                    return Ok(json!({"id":m.id,"status":"acked","reply_id":reply_id}));
                }
                "resolve" | "withdraw" => decision::apply(db, a, op, b, &m).await?,
                _ => return Err(Error::missing("Unknown operation")),
            }
            m.id
        }
    };
    Ok(serde_json::to_value(one(db, a, t, &key).await?)?)
}
