use crate::{Actor, Db, Error, Result, record, text};
use serde_json::{Value, json};
use sqlx::{QueryBuilder, Sqlite};

pub(crate) const SCHEMA: &str = "
CREATE TABLE memory_access (
    reader TEXT NOT NULL REFERENCES threads(id),
    source TEXT NOT NULL REFERENCES threads(id),
    PRIMARY KEY (reader, source),
    CHECK (reader <> source)
) STRICT;
PRAGMA user_version=10;";

#[derive(Clone, Copy)]
pub(crate) enum Scope<'a> {
    One(Option<&'a str>),
    AllShared,
    Authorized(&'a str),
}

impl<'a> From<Option<&'a str>> for Scope<'a> {
    fn from(thread: Option<&'a str>) -> Self {
        Self::One(thread)
    }
}

impl<'a> Scope<'a> {
    pub(crate) async fn resolve(
        db: &mut Db,
        actor: &Actor,
        thread: Option<&'a str>,
        body: &'a Value,
    ) -> Result<Self> {
        if body.get("scope").is_none() {
            return Ok(Self::One(thread));
        }
        let home = thread.ok_or_else(|| Error::bad("Select a work thread before using scope"))?;
        if !body["collection"].is_null() {
            return Err(Error::bad(
                "Private collections cannot be combined with a thread scope",
            ));
        }
        let target = text(body, "scope", 64)?;
        if target == "current" || target == home {
            return Ok(Self::One(Some(home)));
        }
        if target == "all" {
            return Ok(if actor.owner() {
                Self::AllShared
            } else {
                Self::Authorized(home)
            });
        }
        let allowed: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM threads WHERE id=?1 AND (?2 OR EXISTS(SELECT 1 FROM memory_access WHERE reader=?3 AND source=?1)))")
            .bind(target).bind(actor.owner()).bind(home).fetch_one(db).await?;
        if !allowed {
            return Err(Error::forbidden(
                "Thread unavailable for knowledge retrieval",
            ));
        }
        Ok(Self::One(Some(target)))
    }

    pub(crate) fn predicate(self, sql: &mut QueryBuilder<'a, Sqlite>) {
        match self {
            Self::One(thread) => {
                sql.push("thread IS ").push_bind(thread);
            }
            Self::AllShared => {
                sql.push("thread IS NOT NULL");
            }
            Self::Authorized(home) => {
                sql.push("thread IN (SELECT ")
                    .push_bind(home)
                    .push(" UNION ALL SELECT source FROM memory_access WHERE reader=")
                    .push_bind(home)
                    .push(")");
            }
        }
    }
}

pub(crate) async fn sources(db: &mut Db, reader: &str) -> Result<Value> {
    let threads: Vec<Value> = sqlx::query_scalar("SELECT json_object('id',id,'title',title) FROM threads WHERE id=?1 OR id IN (SELECT source FROM memory_access WHERE reader=?1) ORDER BY id=?1 DESC, title, id")
        .bind(reader).fetch_all(db).await?;
    Ok(json!({"current":reader,"threads":threads}))
}

pub(crate) async fn change(
    db: &mut Db,
    actor: &Actor,
    reader: &str,
    body: &Value,
) -> Result<Value> {
    actor.require_owner()?;
    let source = text(body, "source", 64)?;
    if source == reader {
        return Err(Error::bad("The current thread is always readable"));
    }
    let title: String = sqlx::query_scalar("SELECT title FROM threads WHERE id=?")
        .bind(source)
        .fetch_one(&mut *db)
        .await?;
    let action = text(body, "action", 16)?;
    let statement = match action {
        "allow" => "INSERT INTO memory_access(reader,source) VALUES (?,?) ON CONFLICT DO NOTHING",
        "remove" => "DELETE FROM memory_access WHERE reader=? AND source=?",
        _ => return Err(Error::bad("Expected allow or remove")),
    };
    let changed = sqlx::query(statement)
        .bind(reader)
        .bind(source)
        .execute(&mut *db)
        .await?
        .rows_affected()
        != 0;
    if changed {
        record(
            db,
            reader,
            &actor.id,
            "memory.access",
            &format!("{action} reads from {title} ({source})"),
        )
        .await?;
    }
    Ok(json!({"reader":reader,"source":source,"action":action,"changed":changed}))
}
