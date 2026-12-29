mod journal;
pub mod links;
mod lookup;
pub use lookup::lookup;
mod search;
mod sessions;
#[cfg(test)]
mod tests;

use crate::{Actor, Db, Error, Result, id, now, record, text};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;

#[derive(Debug, Clone, sqlx::FromRow, Serialize, Deserialize)]
pub struct Document {
    pub seq: i64,
    pub id: String,
    pub revision: i64,
    pub thread: Option<String>,
    pub path: String,
    pub kind: String,
    pub body: String,
    pub actor: String,
    pub created_at: i64,
    pub current: bool,
    pub deleted: bool,
    pub collection: String,
    pub origin: Option<String>,
    pub meta: Json<Value>,
}

impl Document {
    pub fn new(path: String, kind: String, body: String) -> Self {
        Self {
            seq: 0,
            id: String::new(),
            revision: 0,
            thread: None,
            path,
            kind,
            body,
            actor: "owner".into(),
            created_at: 0,
            current: true,
            deleted: false,
            collection: String::new(),
            origin: None,
            meta: Json(json!({})),
        }
    }
}

pub fn validate_collection(label: &str) -> Result<()> {
    if label.len() > 64
        || !label.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err(Error::bad(
            "Use a 1-64 character collection label starting with a letter or digit; only ASCII letters, digits, dot, dash and underscore",
        ));
    }
    Ok(())
}

pub fn validate_path(path: &str) -> Result<()> {
    if path.len() > 1024
        || path.contains(['\\', ':'])
        || path.chars().any(char::is_control)
        || path.split('/').any(|p| matches!(p, "" | "." | ".."))
    {
        return Err(Error::bad(
            "Use a relative path without traversal, backslashes, colons or control characters",
        ));
    }
    Ok(())
}

pub async fn append(db: &mut Db, previous: Option<&Document>, next: &Document) -> Result<Document> {
    validate_path(&next.path)?;
    if !matches!(
        next.kind.as_str(),
        "note" | "guide" | "journal" | "decision" | "policy" | "preference" | "attachment"
    ) {
        return Err(Error::bad("Unknown memory kind"));
    }
    if matches!(next.kind.as_str(), "policy" | "preference")
        && (next.thread.is_some() || !next.collection.is_empty() || next.actor != "owner")
    {
        return Err(Error::forbidden(
            "Policy and preferences require a private owner document",
        ));
    }
    if next.collection.len() > 64
        || !next.meta.is_object()
        || serde_json::to_vec(&next.meta)?.len() > 256 * 1024
    {
        return Err(Error::bad("Invalid memory collection or metadata"));
    }
    validate_meta(&next.meta)?;
    let max = if next.kind == "attachment" {
        (16usize * 1024 * 1024).div_ceil(3) * 4
    } else {
        4 * 1024 * 1024
    };
    if next.body.len() > max || next.body.contains('\0') {
        return Err(Error::bad(
            "Document contains NUL or exceeds the size limit",
        ));
    }
    let (key, revision) = if let Some(prev) = previous {
        let reclassified = next.actor == "owner:import" && !next.collection.is_empty();
        if prev.thread != next.thread
            || prev.collection != next.collection
            || (!reclassified && prev.kind != next.kind)
        {
            return Err(Error::conflict(
                "Cannot change a document's scope, collection or kind",
            ));
        }
        let changed = sqlx::query(
            "UPDATE memory SET current=0 WHERE id=? AND revision=? AND current=1 AND thread IS ?",
        )
        .bind(&prev.id)
        .bind(prev.revision)
        .bind(&prev.thread)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() != 1 {
            return Err(Error::conflict(
                "Memory revision changed; reload before saving",
            ));
        }
        (prev.id.clone(), prev.revision + 1)
    } else {
        (
            if next.id.is_empty() {
                id()
            } else {
                next.id.clone()
            },
            1,
        )
    };
    Ok(sqlx::query_as("INSERT INTO memory(id,revision,thread,path,kind,body,actor,created_at,current,deleted,collection,origin,meta) VALUES(?,?,?,?,?,?,?,?,1,?,?,?,?) RETURNING *")
        .bind(key).bind(revision).bind(&next.thread).bind(&next.path).bind(&next.kind).bind(&next.body).bind(&next.actor).bind(now()).bind(next.deleted).bind(&next.collection).bind(&next.origin).bind(&next.meta).fetch_one(db).await?)
}

fn validate_meta(meta: &Value) -> Result<()> {
    for name in ["type", "day", "status", "owner", "next", "source"] {
        if meta.get(name).is_some_and(|v| !v.is_string()) {
            return Err(Error::bad(format!("{name} must be a string")));
        }
    }
    for name in ["aliases", "links", "tags", "paths", "repos"] {
        if meta
            .get(name)
            .is_some_and(|v| v.as_array().is_none_or(|a| !a.iter().all(Value::is_string)))
        {
            return Err(Error::bad(format!("{name} must be a list of strings")));
        }
    }
    if let Some(entries) = meta.get("entries") {
        for entry in entries
            .as_array()
            .ok_or_else(|| Error::bad("Expected journal entries"))?
        {
            if !entry.is_object()
                || ["actor", "status", "source", "owner", "next"]
                    .iter()
                    .any(|key| entry.get(*key).is_some_and(|v| !v.is_string()))
            {
                return Err(Error::bad("Invalid journal entry"));
            }
        }
    }
    Ok(())
}

async fn read(
    db: &mut Db,
    scope: Option<&str>,
    key: &str,
    revision: Option<i64>,
) -> Result<Document> {
    if let Some(doc)=sqlx::query_as("SELECT * FROM memory WHERE thread IS ?1 AND id=?2 AND ((?3 IS NULL AND current=1) OR revision=?3)")
        .bind(scope).bind(key).bind(revision).fetch_optional(&mut *db).await? {return Ok(doc);}
    Ok(sqlx::query_as("SELECT seq,id,revision,thread,key AS path,'fact' AS kind,value AS body,actor,created_at,searchable IS NOT NULL AS current,0 AS deleted,'' AS collection,NULL AS origin,json_object('source',source) AS meta FROM facts WHERE thread=? AND id=? AND (?3 IS NULL OR revision=?3)")
        .bind(scope).bind(key).bind(revision).fetch_one(db).await?)
}

fn integer(body: &Value, name: &str) -> Result<Option<i64>> {
    if body[name].is_null() {
        return Ok(None);
    }
    body[name]
        .as_i64()
        .filter(|n| *n >= 0)
        .map(Some)
        .ok_or_else(|| Error::bad(format!("Invalid {name}")))
}

async fn history(db: &mut Db, scope: Option<&str>, body: &Value) -> Result<Value> {
    let mut items:Vec<Value>=sqlx::query_scalar("SELECT json_object('id',id,'revision',revision,'thread',thread,'path',path,'kind',kind,'actor',actor,'created_at',created_at,'collection',collection,'meta',json(meta),'snippet',CASE WHEN kind='attachment' THEN '' ELSE substr(body,1,160) END,'reason',CASE WHEN deleted THEN 'Deleted' WHEN current THEN 'Current' ELSE 'Superseded' END,'deleted',json(iif(deleted,'true','false'))) FROM memory WHERE thread IS ? AND id=? ORDER BY revision DESC LIMIT 31 OFFSET ?")
        .bind(scope).bind(text(body,"id",64)?).bind(integer(body,"offset")?.unwrap_or(0)).fetch_all(db).await?;
    let more = items.len() > 30;
    items.truncate(30);
    Ok(json!({"items":items,"more":more}))
}

fn validate_routes(meta: &Value) -> Result<()> {
    for name in ["paths", "repos"] {
        let Some(items) = meta[name].as_array() else {
            continue;
        };
        for item in items.iter().filter_map(Value::as_str) {
            if item.trim().is_empty() || item.chars().any(char::is_control) {
                return Err(Error::bad(format!("Invalid {name} entry")));
            }
            if name == "paths"
                && (!(item.starts_with('/') || item.starts_with("~/"))
                    || item.starts_with("~//")
                    || item.strip_suffix('*').unwrap_or(item).contains('*')
                    || item.split('/').any(|part| matches!(part, "." | "..")))
            {
                return Err(Error::bad(
                    "Use absolute or ~/ project paths with an optional trailing *",
                ));
            }
        }
    }
    Ok(())
}

async fn check_destination(
    db: &mut Db,
    collection: &str,
    path: &str,
    existing: Option<&Document>,
) -> Result<()> {
    // Reconciliation reserves the last import source even after adoption or a local move.
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM memory WHERE thread IS NULL AND collection=?1 AND current=1 AND path=?2
            UNION ALL
            SELECT 1 FROM memory i WHERE i.thread IS NULL AND i.collection=?1 AND i.id IS NOT ?3
              AND i.actor IN ('owner:import','owner:import-local')
              AND CASE WHEN i.actor='owner:import-local' THEN i.meta->>'$.import_review.path' ELSE i.path END=?2
              AND NOT EXISTS(SELECT 1 FROM memory newer WHERE newer.id=i.id
                AND newer.revision>i.revision AND newer.actor IN ('owner:import','owner:import-local'))
        )",
    )
    .bind(collection)
    .bind(path)
    .bind(existing.map(|doc| &doc.id))
    .fetch_one(db)
    .await?;
    if taken {
        return Err(Error::conflict(
            "Path already tracked in this collection; review the existing document",
        ));
    }
    Ok(())
}

fn header(body: &str) -> &str {
    let mut lines = body.split_inclusive('\n');
    if lines
        .next()
        .is_none_or(|s| s.trim_start_matches('\u{feff}').trim_end() != "---")
    {
        return "";
    }
    let mut end = body.find('\n').map_or(body.len(), |i| i + 1);
    for line in lines {
        end += line.len();
        if matches!(line.trim_end(), "---" | "...") {
            return &body[..end];
        }
    }
    body
}

async fn amend(db: &mut Db, previous: &Document, patch: &Value) -> Result<Document> {
    if previous.deleted
        || previous.thread.is_some()
        || previous.collection.is_empty()
        || previous.origin.is_some()
        || previous.actor != "owner"
        || !matches!(previous.kind.as_str(), "note" | "decision")
    {
        return Err(Error::forbidden(
            "Expected a current SQL-native project note",
        ));
    }
    lookup::check(db, text(patch, "policy", 128)?, &previous.collection).await?;
    let snippet = |key: &str| {
        patch[key]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 4096)
            .ok_or_else(|| Error::bad("Supply nonempty before and after text up to 4096 bytes"))
    };
    let before = snippet("before")?;
    let after = snippet("after")?;
    let start = previous
        .body
        .find(before)
        .filter(|&i| previous.body.rfind(before) == Some(i))
        .ok_or_else(|| Error::conflict("Expected a unique exact match in the routed note"))?;
    if before == after {
        return Err(Error::bad("Expected a change"));
    }
    let mut next = Document::new(
        previous.path.clone(),
        previous.kind.clone(),
        previous.body.clone(),
    );
    next.body.replace_range(start..start + before.len(), after);
    if header(&previous.body) != header(&next.body) {
        return Err(Error::forbidden("Project frontmatter is owner-managed"));
    }
    next.collection.clone_from(&previous.collection);
    next.meta.clone_from(&previous.meta);
    next.meta["links"] = json!(links::links(&next.path, &next.body));
    append(db, Some(previous), &next).await
}

async fn save(
    db: &mut Db,
    actor: &Actor,
    scope: Option<&str>,
    body: &Value,
    delete: bool,
) -> Result<Document> {
    let collection = if let Some(value) = body.get("collection") {
        actor.require_owner()?;
        if scope.is_some() {
            return Err(Error::forbidden("Named collections are private"));
        }
        let label = value
            .as_str()
            .ok_or_else(|| Error::bad("Expected a collection label"))?;
        validate_collection(label)?;
        Some(label)
    } else {
        None
    };
    let expected = integer(body, "expected")?;
    let previous = if !body["id"].is_null() {
        let doc = read(db, scope, text(body, "id", 64)?, None).await?;
        if collection.is_some_and(|label| label != doc.collection) {
            return Err(Error::conflict("Cannot change a document's collection"));
        }
        if doc.kind == "fact" {
            return Err(Error::bad("Use remember to update a fact"));
        }
        if !actor.owner()
            && (doc.actor != actor.id
                || sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM memory WHERE id=? AND actor<>?)",
                )
                .bind(&doc.id)
                .bind(&actor.id)
                .fetch_one(&mut *db)
                .await?)
        {
            return Err(Error::forbidden(
                "Only the owner can edit another author's work",
            ));
        }
        if expected != Some(doc.revision) || (delete && doc.deleted) {
            return Err(Error::conflict(
                "Memory changed; review the latest revision before saving",
            ));
        }
        Some(doc)
    } else {
        if expected.is_some() || delete {
            return Err(Error::bad("Expected an existing document id"));
        }
        None
    };
    if body["adopt"] == true {
        actor.require_owner()?;
        let prev = previous
            .as_ref()
            .ok_or_else(|| Error::bad("Expected an imported project note"))?;
        if delete
            || collection.is_none()
            || prev.deleted
            || prev.origin.is_none()
            || !matches!(prev.kind.as_str(), "note" | "decision")
        {
            return Err(Error::bad(
                "Only current imported project notes can be adopted",
            ));
        }
        let mut next = prev.clone();
        next.actor = actor.id.clone();
        next.origin = None;
        return append(db, Some(prev), &next).await;
    }
    if let Some(patch) = body.get("patch") {
        actor.require_owner()?;
        if delete || collection.is_none() {
            return Err(Error::bad(
                "Project corrections require a private collection",
            ));
        }
        return amend(
            db,
            previous
                .as_ref()
                .ok_or_else(|| Error::bad("Expected an existing project note"))?,
            patch,
        )
        .await;
    }
    let mut doc = if delete {
        let prev = previous.as_ref().unwrap();
        let mut d = Document::new(prev.path.clone(), prev.kind.clone(), String::new());
        d.deleted = true;
        d
    } else {
        let kind = text(body, "kind", 20)?;
        if kind == "attachment" {
            return Err(Error::bad("Use the reviewed importer for attachments"));
        }
        let path = text(body, "path", 1024)?;
        let content = body["body"]
            .as_str()
            .ok_or_else(|| Error::bad("Expected document text"))?;
        let mut d = Document::new(path.into(), kind.into(), content.into());
        if let Some(meta) = body.get("meta") {
            if !meta.is_object() {
                return Err(Error::bad("Expected metadata object"));
            }
            d.meta = Json(meta.clone());
        } else if let Some(prev) = &previous {
            d.meta = prev.meta.clone();
        }
        if let Some(prev) = &previous
            && prev.origin.is_some()
            && body.get("meta").is_some()
        {
            for field in [
                "frontmatter",
                "source",
                "source_modified_ms",
                "source_lines",
                "paths",
                "repos",
                "import_review",
            ] {
                if let Some(value) = prev.meta.get(field) {
                    d.meta[field] = value.clone();
                } else {
                    d.meta.as_object_mut().unwrap().remove(field);
                }
            }
        }
        d.meta["links"] = json!(links::links(path, content));
        d
    };
    if let Some(prev) = &previous {
        if prev.origin.is_some() && prev.path != doc.path {
            return Err(Error::conflict(
                "Rename imported documents in the source collection",
            ));
        }
        doc.collection.clone_from(&prev.collection);
        doc.origin.clone_from(&prev.origin);
    } else if let Some(label) = collection {
        doc.collection = label.into();
    }
    if !doc.collection.is_empty() && doc.origin.is_none() {
        validate_routes(&doc.meta)?;
        if previous.as_ref().is_none_or(|prev| prev.path != doc.path) {
            check_destination(db, &doc.collection, &doc.path, previous.as_ref()).await?;
        }
    }
    doc.actor = actor.id.clone();
    doc.thread = scope.map(String::from);
    append(db, previous.as_ref(), &doc).await
}

pub(crate) async fn handle(
    db: &mut Db,
    actor: &Actor,
    scope: Option<&str>,
    op: &str,
    body: &Value,
) -> Result<Value> {
    match op {
        "memory_search" => {
            let selected = crate::access::Scope::resolve(db, actor, scope, body).await?;
            search::search(db, selected, body).await
        }
        "memory_history" => history(db, scope, body).await,
        "memory_get" => {
            let crate::access::Scope::One(selected) =
                crate::access::Scope::resolve(db, actor, scope, body).await?
            else {
                return Err(Error::bad(
                    "Use the thread ID from the search result, not all",
                ));
            };
            let doc = read(
                db,
                selected,
                text(body, "id", 64)?,
                integer(body, "revision")?,
            )
            .await?;
            if selected != scope && (!doc.current || doc.deleted || doc.kind == "attachment") {
                return Err(Error::missing("No current shared text at that citation"));
            }
            let mut item = serde_json::to_value(&doc)?;
            if selected.is_some() {
                item["source"] = doc.meta["source"].clone();
            }
            Ok(item)
        }
        "memory_sessions" | "memory_attached" => sessions::handle(db, actor, scope, op, body).await,
        "memory_save" | "memory_delete" | "memory_log" => {
            let doc = if op == "memory_log" {
                journal::log(db, actor, scope, body).await?
            } else {
                save(db, actor, scope, body, op == "memory_delete").await?
            };
            if let Some(thread) = scope {
                record(
                    db,
                    thread,
                    &actor.id,
                    &format!("memory.{}", &op[7..]),
                    &format!("agora:memory:{}:{}", doc.id, doc.revision),
                )
                .await?;
            }
            Ok(json!({"id":doc.id,"revision":doc.revision,"path":doc.path}))
        }
        _ => Err(Error::missing("Unknown memory operation")),
    }
}
