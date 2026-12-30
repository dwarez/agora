#![forbid(unsafe_code)]

mod access;
pub mod archive;
mod budget;
mod identity;
mod knowledge;
pub mod memory;
mod messaging;
mod queue;
pub mod remote;
pub mod report;
mod review;
mod server;
mod views;
mod worker;

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
pub use messaging::{matches_topic, validate_topic};
use serde_json::{Value, json};
pub use server::serve;
use sha2::{Digest, Sha256};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
};
use std::{path::Path, time::Duration};

pub type Db = sqlx::SqliteConnection;
pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug)]
pub struct Error(StatusCode, String, Box<report::Origin>);
impl Error {
    #[track_caller]
    fn new(status: StatusCode, message: String) -> Self {
        Self(status, message, Box::new(report::Origin::capture()))
    }

    fn frame(mut self, name: &'static str) -> Self {
        self.2.stack.push(name);
        self
    }

    #[track_caller]
    pub fn bad(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, msg.into())
    }
    #[track_caller]
    pub fn forbidden(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, msg.into())
    }
    #[track_caller]
    pub fn missing(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, msg.into())
    }
    #[track_caller]
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, msg.into())
    }
    fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "Invalid or revoked credential".into(),
        )
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}
impl std::error::Error for Error {}
impl From<sqlx::Error> for Error {
    #[track_caller]
    fn from(err: sqlx::Error) -> Self {
        if matches!(err, sqlx::Error::RowNotFound) {
            return Self::missing("Record not found");
        }
        if err
            .as_database_error()
            .is_some_and(|db| db.is_unique_violation())
        {
            return Self::conflict("Already exists");
        }
        tracing::error!(%err,"Storage failure");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "Storage failure".into())
    }
}
impl From<serde_json::Error> for Error {
    fn from(err: serde_json::Error) -> Self {
        Self::bad(format!("Invalid JSON: {err}"))
    }
}
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let diagnostic = self.2.diagnostic(self.0.as_u16(), &self.1);
        (
            self.0,
            Json(json!({"error":self.1,"diagnostic":diagnostic})),
        )
            .into_response()
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Actor {
    pub id: String,
    pub name: String,
    pub thread: Option<String>,
}
impl Actor {
    pub fn owner(&self) -> bool {
        self.id == "owner"
    }
    pub fn require_owner(&self) -> Result<()> {
        if self.owner() {
            Ok(())
        } else {
            Err(Error::forbidden("Workspace owner required"))
        }
    }
    fn allows(&self, thread: &str) -> bool {
        self.owner() || self.thread.as_deref() == Some(thread)
    }
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
pub fn id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
pub fn text<'a>(body: &'a Value, key: &str, max: usize) -> Result<&'a str> {
    body[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= max && !s.contains('\0'))
        .ok_or_else(|| Error::bad(format!("{key} must contain 1..{max} bytes")))
}

const SCHEMAS: &[&[&str]] = &[
    &[
        include_str!("schema.sql"),
        budget::SCHEMA,
        knowledge::SCHEMA,
    ],
    &[worker::SCHEMA],
    &[review::SCHEMA],
    &[budget::workspace::SCHEMA],
    &[
        "CREATE INDEX IF NOT EXISTS replies ON messages(thread,reply_to,seq); PRAGMA user_version=5;",
    ],
    &[
        "CREATE INDEX IF NOT EXISTS active_requests ON messages(thread,seq) WHERE kind='request' AND status!='acked'; PRAGMA user_version=6;",
    ],
    &[include_str!("messaging/attempts.sql")],
    &[include_str!("budget/revisions.sql")],
    &[include_str!("memory/schema.sql")],
    &[access::SCHEMA],
    &[include_str!("memory/field.sql")],
    &["CREATE TABLE session_names (
        actor TEXT NOT NULL REFERENCES actors(id),
        launch TEXT NOT NULL,
        name TEXT NOT NULL,
        PRIMARY KEY(actor,launch)
    ) STRICT; PRAGMA user_version=12;"],
];

pub fn schema_version() -> i64 {
    SCHEMAS.len() as i64
}

async fn apply_schemas(db: &mut Db, versions: std::ops::Range<usize>) -> Result<()> {
    for version in &SCHEMAS[versions] {
        for &schema in *version {
            sqlx::raw_sql(schema).execute(&mut *db).await?;
        }
    }
    Ok(())
}

pub async fn open(path: &Path) -> Result<SqlitePool> {
    let opts = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .busy_timeout(Duration::from_secs(8));
    let pool = SqlitePoolOptions::new()
        .max_connections(6)
        .connect_with(opts)
        .await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let app: i64 = sqlx::query_scalar("PRAGMA application_id")
        .fetch_one(&mut *tx)
        .await?;
    let version: i64 = sqlx::query_scalar("PRAGMA user_version")
        .fetch_one(&mut *tx)
        .await?;
    if !matches!(app, 0 | 1095192402) || !(0..=SCHEMAS.len() as i64).contains(&version) {
        return Err(Error::bad("Unsupported database version or application"));
    }
    apply_schemas(&mut tx, version as usize..SCHEMAS.len()).await?;
    tx.commit().await?;
    Ok(pool)
}

pub async fn record(
    db: &mut Db,
    thread: &str,
    actor: &str,
    kind: &str,
    detail: &str,
) -> Result<()> {
    sqlx::query("INSERT INTO events(thread,actor,kind,detail,created_at) VALUES(?,?,?,?,?)")
        .bind(thread)
        .bind(actor)
        .bind(kind)
        .bind(detail)
        .bind(now())
        .execute(db)
        .await?;
    Ok(())
}

pub fn workspace_operation(op: &str) -> bool {
    matches!(
        op,
        "workspace" | "workspace_budget" | "pause_all" | "resume_all"
    )
}

pub fn readonly(op: &str) -> bool {
    matches!(
        op,
        "journal"
            | "review"
            | "workspace"
            | "snapshot"
            | "inbox"
            | "queue"
            | "message"
            | "trail"
            | "history"
            | "context"
            | "search"
            | "revisions"
            | "get_trace"
            | "traces"
            | "rules"
            | "memory_search"
            | "memory_sources"
            | "memory_get"
            | "memory_history"
            | "memory_sessions"
    )
}

pub async fn dispatch(
    pool: &SqlitePool,
    actor: &Actor,
    op: &str,
    body: impl std::borrow::Borrow<Value>,
) -> Result<Value> {
    let body = body.borrow();
    let mut tx = if readonly(op) {
        pool.begin().await?
    } else {
        pool.begin_with("BEGIN IMMEDIATE").await?
    };
    if !actor.owner() {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM actors WHERE id=? AND thread=? AND revoked=0)",
        )
        .bind(&actor.id)
        .bind(&actor.thread)
        .fetch_one(&mut *tx)
        .await?;
        if !active {
            return Err(Error::unauthorized());
        }
    }
    if !body.is_object() {
        return Err(Error::bad("Expected an object"));
    }
    if body.get("scope").is_some() && !matches!(op, "memory_search" | "memory_get" | "search") {
        return Err(Error::bad(
            "scope is only valid for knowledge search and citation reads",
        ));
    }
    let global = workspace_operation(op);
    if global {
        actor.require_owner()?;
        if !body["thread"].is_null() {
            return Err(Error::bad(
                "Workspace operations apply to every thread; omit thread",
            ));
        }
    }
    let thread = match body.get("thread") {
        Some(v) if !v.is_null() => Some(text(body, "thread", 64)?),
        _ if global => None,
        _ if op.starts_with("memory_") => {
            actor.require_owner()?;
            None
        }
        _ if matches!(op, "journal" | "review" | "snapshot" | "create_thread") => {
            actor.thread.as_deref()
        }
        _ => return Err(Error::bad("Missing thread")),
    };
    if let Some(t) = thread {
        if !actor.allows(t) {
            return Err(Error::forbidden("Outside your thread"));
        }
        sqlx::query("SELECT 1 FROM threads WHERE id=?")
            .bind(t)
            .fetch_one(&mut *tx)
            .await?;
    }
    if !matches!(op, "heartbeat" | "disconnect" | "register") && !body["connection"].is_null() {
        identity::live(&mut tx, actor, text(body, "connection", 64)?).await?;
    }
    let stamp = if readonly(op) || matches!(op, "heartbeat" | "disconnect") {
        None
    } else {
        let nonce = text(body, "nonce", 128)?;
        let digest = Sha256::digest(serde_json::to_vec(body)?);
        let prev: Option<(String, Vec<u8>, String)> =
            sqlx::query_as("SELECT op,digest,response FROM receipts WHERE actor=? AND nonce=?")
                .bind(&actor.id)
                .bind(nonce)
                .fetch_optional(&mut *tx)
                .await?;
        if let Some((old, hash, response)) = prev {
            if old != op || hash[..] != digest[..] {
                return Err(Error::conflict("Nonce reused with a different command"));
            }
            if op == "enroll" {
                return Err(Error::conflict(
                    "Already enrolled. Tokens are shown only once. Revoke and enroll again if lost.",
                ));
            }
            return Ok(serde_json::from_str(&response)?);
        }
        Some((nonce, digest))
    };
    let t = thread.unwrap_or_default();
    let mut result = match op {
        _ if global => budget::workspace::handle(&mut tx, op, body).await?,
        "memory_sources" | "memory_access" => {
            let home = thread.ok_or_else(|| Error::bad("Select a reader thread"))?;
            if op == "memory_sources" {
                access::sources(&mut tx, home).await?
            } else {
                access::change(&mut tx, actor, home, body).await?
            }
        }
        _ if op.starts_with("memory_") => memory::handle(&mut tx, actor, thread, op, body)
            .await
            .map_err(|e| e.frame("memory::handle"))?,
        "snapshot" => views::snapshot(&mut tx, actor, thread).await?,
        "review" => review::summary(&mut tx, actor, thread).await?,
        "reviewed" => review::mark(&mut tx, actor, t, body).await?,
        "worker" => worker::configure(&mut tx, actor, t, body).await?,
        "journal" => json!({"events":views::events(&mut tx,thread,body).await?}),
        "create_thread" | "enroll" | "revoke" | "rename_session" | "register" | "heartbeat"
        | "disconnect" | "subscribe" => identity::handle(&mut tx, actor, t, op, body)
            .await
            .map_err(|e| e.frame("identity::handle"))?,
        "queue" => queue::page(&mut tx, t, body).await?,
        "send" | "inbox" | "message" | "trail" | "history" | "claim" | "ack" | "finish"
        | "resolve" | "withdraw" => messaging::handle(&mut tx, actor, t, op, body)
            .await
            .map_err(|e| e.frame("messaging::handle"))?,
        "remember" | "context" | "revisions" | "search" | "trace" | "get_trace" | "traces"
        | "delete_trace" => knowledge::handle(&mut tx, actor, t, op, body)
            .await
            .map_err(|e| e.frame("knowledge::handle"))?,
        "budget" | "reserve" | "settle" | "pause" | "resume" | "rule" | "rules" => {
            budget::handle(&mut tx, actor, t, op, body)
                .await
                .map_err(|e| e.frame("budget::handle"))?
        }
        _ => return Err(Error::missing("Unknown operation")),
    };
    if let Some(scope) = body.get("scope") {
        result["scope"] = scope.clone();
    }
    if let Some((nonce, digest)) = stamp {
        let encoded = if op == "enroll" {
            String::new()
        } else {
            serde_json::to_string(&result)?
        };
        sqlx::query("INSERT INTO receipts(actor,nonce,op,digest,response) VALUES(?,?,?,?,?)")
            .bind(&actor.id)
            .bind(nonce)
            .bind(op)
            .bind(&digest[..])
            .bind(encoded)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(result)
}
