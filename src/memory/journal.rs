use super::*;
use sha2::{Digest, Sha256};
use std::fmt::Write;

fn digest(collection: &str, text: &str) -> String {
    format!(
        "{:x}",
        Sha256::new()
            .chain_update(collection)
            .chain_update([0])
            .chain_update(text)
            .finalize()
    )
}

const FIELDS: [&str; 5] = ["status", "source", "owner", "next", "supersedes"];

fn changed() -> Error {
    Error::conflict("Journal changed outside append. Review it in the owner workspace")
}

fn verified<'a>(collection: &str, text: &'a str, entry: &Value) -> Result<&'a str> {
    entry["start"]
        .as_u64()
        .zip(entry["end"].as_u64())
        .and_then(|(start, end)| text.get(start as usize..end as usize))
        .filter(|s| entry["digest"] == digest(collection, s))
        .ok_or_else(changed)
}

fn summary<'a>(block: &'a str, entry: &Value) -> Result<&'a str> {
    let mut body = block.strip_prefix("- [owner] ").ok_or_else(changed)?;
    for key in FIELDS.into_iter().rev() {
        if let Some(value) = entry[key].as_str() {
            body = body
                .strip_suffix(&format!("  - {key}: {value}\n"))
                .ok_or_else(changed)?;
        }
    }
    body.strip_suffix('\n').ok_or_else(changed)
}

#[derive(sqlx::FromRow)]
struct Daily {
    id: String,
    revision: i64,
    day: String,
    body: String,
    meta: Json<Value>,
}

fn calendar(day: &str) -> Result<()> {
    if day.len() != 10 || chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_err() {
        return Err(Error::bad("Use a local calendar date YYYY-MM-DD"));
    }
    Ok(())
}

async fn visit(
    db: &mut Db,
    collection: &str,
    day: Option<&str>,
    source: Option<&str>,
    mut handle: impl FnMut(&Daily, &Value, &str, &str) -> Result<bool>,
) -> Result<()> {
    use std::{collections::HashSet, future::poll_fn};
    if let Some(day) = day {
        calendar(day)?;
    }
    let prefix = source.map(|id| format!("agora:memory:{id}:"));
    let mut replaced = HashSet::new();
    let mut rows = sqlx::query_as::<_, Daily>(
        "SELECT id,revision,meta->>'day' AS day,body,meta FROM memory
         WHERE thread IS NULL AND collection='' AND kind='journal' AND current=1 AND deleted=0
           AND path='Journal/'||substr(meta->>'day',1,7)||'/'||(meta->>'day')||'.md'
           AND (?1 IS NULL OR meta->>'day' >= ?1)
           AND EXISTS (SELECT 1 FROM json_each(meta,'$.entries')
               WHERE value->>'collection'=?2 AND (?1 IS NULL OR meta->>'day'=?1 OR value->>'supersedes' IS NOT NULL))
         ORDER BY path DESC"
    ).bind(day).bind(collection).fetch(db);
    while let Some(row) = poll_fn(|cx| rows.as_mut().poll_next(cx))
        .await
        .transpose()?
    {
        for entry in row.meta["entries"].as_array().into_iter().flatten().rev() {
            if entry["collection"] != collection
                || prefix
                    .as_ref()
                    .is_some_and(|p| !entry["source"].as_str().is_some_and(|s| s.starts_with(p)))
            {
                continue;
            }
            let selected = day.is_none_or(|d| d == row.day);
            if !selected && entry["supersedes"].is_null() {
                continue;
            }
            let block = verified(collection, &row.body, entry)?;
            if let Some(old) = entry["supersedes"].as_str() {
                if !block.ends_with(&format!("  - supersedes: {old}\n")) {
                    return Err(changed());
                }
                replaced.insert(old.to_owned());
            }
            if selected {
                let token = format!(
                    "{}:{}:{}",
                    row.day,
                    entry["start"],
                    entry["digest"].as_str().ok_or_else(changed)?
                );
                if !replaced.remove(&token) && handle(&row, entry, block, &token)? {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}

pub(super) async fn recall(
    db: &mut Db,
    collection: &str,
    day: Option<&str>,
    source: Option<&str>,
    offset: u32,
    structured: bool,
) -> Result<Value> {
    let mut items = Vec::new();
    let mut index = 0u64;
    let mut next = None;
    visit(db, collection, day, source, |row, entry, block, token| {
        if items.len() == 5 {
            next = Some(index);
            return Ok(true);
        }
        index += 1;
        if index > u64::from(offset) {
            items.push(if structured {
                json!({"id":row.id,"revision":row.revision,"status":entry["status"],"summary":summary(block, entry)?.replace("\n  ", "\n")})
            } else {
                json!({"id":row.id,"revision":row.revision,"day":row.day,"entry":token,"text":block})
            });
        }
        Ok(false)
    }).await?;
    Ok(json!({"items":items,"next":next}))
}

pub(super) fn preview<'a, 'b>(
    body: &'a str,
    meta: &'b Value,
    status: Option<&str>,
    source: Option<&str>,
) -> Option<(&'a str, &'b Value)> {
    let source = source.filter(|s| !s.is_empty()).map(str::to_lowercase);
    let entry = meta["entries"].as_array()?.iter().rev().find(|e| {
        status.is_none_or(|s| e["status"] == s)
            && source.as_ref().is_none_or(|s| {
                e["source"]
                    .as_str()
                    .is_some_and(|v| v.to_lowercase().contains(s))
            })
    })?;
    let line = usize::try_from(entry["line"].as_u64()?).ok()?;
    if !(2..=body.len()).contains(&line) {
        return None;
    }
    let (_, tail) = body.split_at(body.match_indices('\n').nth(line - 2)?.0 + 1);
    let actor = tail.strip_prefix("- [")?.split_once("] ")?.0;
    if entry["actor"] != actor {
        return None;
    }
    Some((
        tail.split_once("\n- [").map_or(tail, |(block, _)| block),
        entry,
    ))
}

pub(super) async fn log(
    db: &mut Db,
    actor: &Actor,
    scope: Option<&str>,
    body: &Value,
) -> Result<Document> {
    if let Some(grant) = body.get("grant") {
        actor.require_owner()?;
        if scope.is_some() {
            return Err(Error::bad("Journal grants are private"));
        }
        let collection = text(grant, "collection", 64)?;
        lookup::check(db, text(grant, "policy", 128)?, collection).await?;
        let current: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM memory WHERE id=? AND revision=? AND collection=? AND current=1 AND deleted=0 AND thread IS NULL AND kind!='attachment')")
            .bind(text(grant,"id",64)?).bind(grant["revision"].as_i64()).bind(collection).fetch_one(&mut *db).await?;
        if !current {
            return Err(Error::missing(
                "No current text at that citation in the approved collection",
            ));
        }
    }
    let day = text(body, "day", 10)?;
    calendar(day)?;
    if !body["supersedes"].is_null() {
        let target = text(body, "supersedes", 96)?;
        let (old_day, _) = target
            .split_once(':')
            .ok_or_else(|| Error::bad("Expected a journal entry reference"))?;
        let grant = &body["grant"];
        let mut found = false;
        visit(
            db,
            text(grant, "collection", 64)?,
            Some(old_day),
            Some(text(grant, "id", 64)?),
            |_, _, _, token| {
                found = token == target;
                Ok(found)
            },
        )
        .await?;
        if !found || old_day > day {
            return Err(Error::conflict(
                "Expected a current journal entry for this citation",
            ));
        }
    }
    let path = format!("Journal/{}/{day}.md", &day[..7]);
    let previous:Option<Document>=sqlx::query_as("SELECT * FROM memory WHERE thread IS ? AND collection='' AND path=? AND current=1 AND deleted=0").bind(scope).bind(&path).fetch_optional(&mut *db).await?;
    if previous.as_ref().is_some_and(|p| p.kind != "journal") {
        return Err(Error::conflict("Journal path occupied by a different kind"));
    }
    let mut entry = Document::new(path, "journal".into(), format!("# {day}\n"));
    if let Some(prev) = &previous {
        entry.meta = prev.meta.clone();
        entry.body.clone_from(&prev.body);
    }
    entry.actor.clone_from(&actor.id);
    entry.thread = scope.map(String::from);
    entry.meta["day"] = json!(day);
    let summary = text(body, "body", 16384)?;
    let line = entry.body.lines().count() + 1;
    if !entry.body.ends_with('\n') {
        entry.body.push('\n');
    }
    let start = entry.body.len();
    writeln!(
        entry.body,
        "- [{}] {}",
        actor.id,
        summary.replace('\n', "\n  ")
    )
    .unwrap();
    let mut fields = json!({"actor":actor.id,"line":line});
    for key in FIELDS {
        if !body[key].is_null() {
            let value = text(body, key, 2048)?;
            if key == "status" && !matches!(value, "open" | "blocked" | "done" | "decided") {
                return Err(Error::bad("Invalid journal status"));
            }
            if value.contains(['\n', '\r']) {
                return Err(Error::bad("Journal fields must be single lines"));
            }
            fields[key] = json!(value);
            writeln!(entry.body, "  - {key}: {value}").unwrap();
        }
    }
    if let Some(collection) = body["grant"]["collection"].as_str() {
        fields["collection"] = json!(collection);
        fields["start"] = json!(start);
        fields["end"] = json!(entry.body.len());
        fields["digest"] = json!(digest(collection, &entry.body[start..]));
    }
    let entries = entry
        .meta
        .as_object_mut()
        .unwrap()
        .entry("entries")
        .or_insert_with(|| json!([]));
    entries
        .as_array_mut()
        .ok_or_else(|| Error::conflict("Invalid journal entry metadata"))?
        .push(fields);
    entry.meta["links"] = json!(links::links(&entry.path, &entry.body));
    append(db, previous.as_ref(), &entry).await
}
