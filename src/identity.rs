use crate::{Actor, Db, Error, Result, id, now, record, text, validate_topic};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

const LEASE_MS: i64 = 45_000;
pub(crate) const OMP_STEERING: &str = "omp+steer";
pub(crate) const PI_STEERING: &str = "pi+steer";

pub(crate) async fn authenticate(
    pool: &SqlitePool,
    owner_hash: &[u8],
    token: &str,
) -> Result<Actor> {
    let hash = Sha256::digest(token.as_bytes());
    if hash[..] == *owner_hash {
        return Ok(Actor {
            id: "owner".into(),
            name: "You".into(),
            thread: None,
        });
    }
    sqlx::query_as("SELECT id,name,thread FROM actors WHERE token_hash=? AND revoked=0")
        .bind(&hash[..])
        .fetch_optional(pool)
        .await?
        .ok_or_else(Error::unauthorized)
}

fn label<'a>(body: &'a Value, key: &str, len: usize) -> Result<&'a str> {
    let name = text(body, key, len)?;
    if name.chars().any(char::is_control) {
        return Err(Error::bad("Control characters not allowed"));
    }
    Ok(name)
}

fn topics(body: &Value) -> Result<Vec<&str>> {
    let list = body["topics"]
        .as_array()
        .filter(|v| v.len() <= 64)
        .ok_or_else(|| Error::bad("Supply up to 64 topic patterns"))?;
    let mut result = Vec::new();
    for v in list {
        let pat = v
            .as_str()
            .ok_or_else(|| Error::bad("Invalid topic pattern"))?;
        validate_topic(pat, true).map_err(|e| e.frame("messaging::validate_topic"))?;
        if !result.contains(&pat) {
            result.push(pat)
        }
    }
    Ok(result)
}

pub(crate) async fn live(db: &mut Db, actor: &Actor, connection: &str) -> Result<()> {
    let found: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM connections WHERE actor=? AND id=? AND expires>?)",
    )
    .bind(&actor.id)
    .bind(connection)
    .bind(now())
    .fetch_one(db)
    .await?;
    if !found {
        return Err(Error::conflict(
            "Connection lost or expired. Register again.",
        ));
    }
    Ok(())
}

async fn retire(db: &mut Db, thread: &str, agent: &str, reason: &str) -> Result<()> {
    let changed=sqlx::query("UPDATE messages SET status='uncertain',connection=NULL WHERE thread=? AND claimed_by=? AND status='claimed'")
        .bind(thread).bind(agent).execute(&mut *db).await?.rows_affected();
    sqlx::query("DELETE FROM connections WHERE actor=?")
        .bind(agent)
        .execute(&mut *db)
        .await?;
    record(
        db,
        thread,
        agent,
        "agent.offline",
        &format!("{reason}; {changed} claims need review"),
    )
    .await
}

pub(crate) async fn expire(db: &mut Db, all: bool) -> Result<bool> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT a.thread,a.id FROM connections c JOIN actors a ON c.actor=a.id WHERE c.expires<=?",
    )
    .bind(if all { i64::MAX } else { now() })
    .fetch_all(&mut *db)
    .await?;
    for (thread, agent) in &rows {
        retire(
            db,
            thread,
            agent,
            if all {
                "Server restarted"
            } else {
                "Connection expired"
            },
        )
        .await?;
    }
    Ok(!rows.is_empty())
}

async fn rename_session(db: &mut Db, thread: &str, body: &Value) -> Result<Value> {
    let session = text(body, "session", 64)?;
    let name = label(body, "name", 120)?;
    if ["owner", "you", crate::worker::NAME, "local assistant"]
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
        || name.contains(['\u{2028}', '\u{2029}'])
        || name
            .chars()
            .any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return Err(Error::bad("Choose a different session name"));
    }
    let (actor, launch, original): (String, String, String) = sqlx::query_as(
        "SELECT a.id,c.session,a.name FROM connections c JOIN actors a ON a.id=c.actor
         WHERE c.id=? AND c.expires>? AND a.thread=? AND a.harness IN (?,?) AND NOT a.revoked",
    )
    .bind(session)
    .bind(now())
    .bind(thread)
    .bind(OMP_STEERING)
    .bind(PI_STEERING)
    .fetch_optional(&mut *db)
    .await?
    .ok_or_else(|| Error::conflict("Session disconnected. Choose a live session."))?;
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM actors a
         LEFT JOIN connections c ON c.actor=a.id AND c.expires>?
         LEFT JOIN session_names n ON n.actor=a.id AND n.launch=c.session
         WHERE a.thread=? AND NOT a.revoked AND a.id<>? AND
         (a.name=? COLLATE NOCASE OR n.name=? COLLATE NOCASE))",
    )
    .bind(now())
    .bind(thread)
    .bind(&actor)
    .bind(name)
    .bind(name)
    .fetch_one(&mut *db)
    .await?;
    if taken {
        return Err(Error::conflict(
            "That name is already in use in this work thread",
        ));
    }
    if name == original {
        sqlx::query("DELETE FROM session_names WHERE actor=? AND launch=?")
            .bind(&actor)
            .bind(launch)
            .execute(&mut *db)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO session_names(actor,launch,name) VALUES(?,?,?)
            ON CONFLICT(actor,launch) DO UPDATE SET name=excluded.name",
        )
        .bind(&actor)
        .bind(launch)
        .bind(name)
        .execute(&mut *db)
        .await?;
    }
    record(db, thread, "owner", "agent.renamed", &original).await?;
    Ok(json!({"name":name}))
}

pub(crate) async fn handle(
    db: &mut Db,
    actor: &Actor,
    t: &str,
    op: &str,
    b: &Value,
) -> Result<Value> {
    match op {
        "create_thread" => {
            actor.require_owner()?;
            let title = label(b, "title", 120)?;
            let key = id();
            let ts = now();
            sqlx::query("INSERT INTO threads VALUES (?,?,?)")
                .bind(&key)
                .bind(title)
                .bind(ts)
                .execute(&mut *db)
                .await?;
            record(db, &key, &actor.id, "thread.created", title).await?;
            Ok(json!({"id":key,"title":title,"created_at":ts}))
        }
        "enroll" => {
            actor.require_owner()?;
            let name = label(b, "name", 64)?;
            if ["owner", "you", crate::worker::NAME]
                .iter()
                .any(|reserved| name.eq_ignore_ascii_case(reserved))
            {
                return Err(Error::bad("Reserved actor name"));
            }
            let topics = topics(b).map_err(|e| e.frame("identity::topics"))?;
            let agent = id();
            let token = format!("ag_{}{}", id(), id());
            let hash = Sha256::digest(token.as_bytes());
            sqlx::query("INSERT INTO actors(id,thread,name,topics,token_hash) VALUES(?,?,?,?,?)")
                .bind(&agent)
                .bind(t)
                .bind(name)
                .bind(serde_json::to_string(&topics)?)
                .bind(&hash[..])
                .execute(&mut *db)
                .await?;
            crate::messaging::bind_requests(db, t, &agent, &topics).await?;
            record(db, t, &actor.id, "agent.enrolled", name).await?;
            Ok(json!({"id":agent,"name":name,"token":token,"thread":t}))
        }
        "rename_session" => {
            actor.require_owner()?;
            rename_session(db, t, b).await
        }
        "revoke" => {
            actor.require_owner()?;
            let agent = text(b, "agent", 64)?;
            let name:String=sqlx::query_scalar("UPDATE actors SET revoked=1,token_hash=NULL WHERE thread=? AND id=? AND revoked=0
                AND NOT EXISTS(SELECT 1 FROM local_workers w WHERE w.actor=actors.id) RETURNING name")
                .bind(t).bind(agent).fetch_one(&mut *db).await?;
            retire(db, t, agent, "Access revoked").await?;
            sqlx::query(
                "UPDATE local_runs SET status='released' WHERE thread=? AND status='queued'
                AND request IN (SELECT seq FROM messages WHERE thread=? AND actor=?)",
            )
            .bind(t)
            .bind(t)
            .bind(agent)
            .execute(&mut *db)
            .await?;
            sqlx::query("DELETE FROM candidates WHERE actor=?")
                .bind(agent)
                .execute(&mut *db)
                .await?;
            record(db, t, &actor.id, "agent.revoked", &name).await?;
            Ok(json!({"id":agent}))
        }
        _ if actor.owner() => Err(Error::forbidden("Use an enrolled agent credential")),
        "register" => {
            let session = label(b, "session", 256)?;
            let harness = label(b, "harness", 64)?;
            expire(db, false).await?;
            let conn = id();
            let ts = now();
            if sqlx::query("INSERT INTO connections(id,actor,session,expires) VALUES (?,?,?,?) ON CONFLICT(actor) DO NOTHING")
                .bind(&conn).bind(&actor.id).bind(session).bind(ts+LEASE_MS).execute(&mut *db).await?.rows_affected()==0 {
                return Err(Error::conflict("Agent already connected. Disconnect the previous session or wait for its lease to expire."))
            }
            sqlx::query("UPDATE actors SET last_seen=?,harness=? WHERE id=?")
                .bind(ts)
                .bind(harness)
                .bind(&actor.id)
                .execute(&mut *db)
                .await?;
            record(db, t, &actor.id, "agent.online", harness).await?;
            Ok(json!({"connection":conn, "steering":matches!(harness, OMP_STEERING | PI_STEERING)}))
        }
        "subscribe" => {
            let topics = topics(b).map_err(|e| e.frame("identity::topics"))?;
            sqlx::query("UPDATE actors SET topics=? WHERE id=?")
                .bind(serde_json::to_string(&topics)?)
                .bind(&actor.id)
                .execute(&mut *db)
                .await?;
            crate::messaging::bind_requests(db, t, &actor.id, &topics).await?;
            record(db, t, &actor.id, "agent.subscribed", &topics.join(", ")).await?;
            Ok(json!({"topics":topics}))
        }
        "disconnect" | "heartbeat" => {
            let conn = text(b, "connection", 64)?;
            live(db, actor, conn).await?;
            if op == "disconnect" {
                retire(db, t, &actor.id, "Disconnected").await?;
            } else {
                let ts = now();
                sqlx::query("UPDATE connections SET expires=? WHERE id=?")
                    .bind(ts + LEASE_MS)
                    .bind(conn)
                    .execute(&mut *db)
                    .await?;
                sqlx::query("UPDATE actors SET last_seen=? WHERE id=?")
                    .bind(ts)
                    .bind(&actor.id)
                    .execute(&mut *db)
                    .await?;
            }
            Ok(json!({"ok":true}))
        }
        _ => Err(Error::missing("Unknown identity operation")),
    }
}
