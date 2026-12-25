use super::VISIBLE;
use crate::{Actor, Db, Error, Result, text};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::FromRow;

#[derive(FromRow, Serialize)]
struct Entry {
    id: String,
    reply_to: Option<String>,
    depth: i64,
    actor: String,
    kind: String,
    topic: String,
    status: String,
    claimed_by: Option<String>,
    attempt: i64,
    preview: String,
    created_at: i64,
}

async fn origin(db: &mut Db, actor: &Actor, thread: &str, id: &str) -> Result<(String, i64)> {
    let query = format!(
        "WITH RECURSIVE ancestors(seq,id,parent,start) AS (
            SELECT m.seq,m.id,m.reply_to,m.seq FROM messages m
             WHERE m.thread=? AND m.id=? AND {VISIBLE}
            UNION ALL
            SELECT m.seq,m.id,m.reply_to,a.start FROM ancestors a JOIN messages m ON m.id=a.parent
             WHERE m.thread=? AND m.seq<a.seq AND {VISIBLE}
         ) SELECT id,start FROM ancestors WHERE parent IS NULL"
    );
    Ok(sqlx::query_as(&query)
        .bind(thread)
        .bind(id)
        .bind(&actor.id)
        .bind(&actor.id)
        .bind(actor.owner())
        .bind(thread)
        .bind(&actor.id)
        .bind(&actor.id)
        .bind(actor.owner())
        .fetch_one(db)
        .await?)
}

pub(super) async fn page(db: &mut Db, actor: &Actor, thread: &str, body: &Value) -> Result<Value> {
    let (root, _) = origin(db, actor, thread, text(body, "id", 64)?).await?;
    let after = if body["after"].is_null() {
        0
    } else {
        let (other, seq) = origin(db, actor, thread, text(body, "after", 64)?).await?;
        if root != other {
            return Err(Error::missing("Message is not in this trail"));
        }
        seq
    };
    let query = format!(
        "WITH RECURSIVE trail(seq,id,depth) AS (
            SELECT seq,id,0 FROM messages WHERE thread=? AND id=?
            UNION ALL
            SELECT m.seq,m.id,t.depth+1 FROM trail t JOIN messages m ON m.reply_to=t.id
             WHERE m.thread=? AND m.seq>t.seq AND {VISIBLE}
         ), page AS (
            SELECT seq,depth FROM trail WHERE seq>? ORDER BY seq LIMIT 41
         ) SELECT m.id,m.reply_to,p.depth,m.actor,m.kind,m.topic,m.claimed_by,m.attempt,m.created_at,
                  CASE WHEN m.withdrawal IS NOT NULL THEN 'withdrawn' ELSE m.status END AS status,
                  substr(m.body,1,160) AS preview
             FROM page p JOIN messages m ON m.seq=p.seq ORDER BY p.seq"
    );
    let mut messages: Vec<Entry> = sqlx::query_as(&query)
        .bind(thread)
        .bind(&root)
        .bind(thread)
        .bind(&actor.id)
        .bind(&actor.id)
        .bind(actor.owner())
        .bind(after)
        .fetch_all(db)
        .await?;
    let more = messages.len() > 40;
    messages.truncate(40);
    Ok(json!({"root":root,"messages":messages,"more":more}))
}
