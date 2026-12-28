use super::*;
use std::fmt::Write;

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
        lookup::check(db, text(grant, "policy", 64)?, collection).await?;
        let current: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM memory WHERE id=? AND revision=? AND collection=? AND current=1 AND deleted=0 AND thread IS NULL AND kind!='attachment')")
            .bind(text(grant,"id",64)?).bind(grant["revision"].as_i64()).bind(collection).fetch_one(&mut *db).await?;
        if !current {
            return Err(Error::missing(
                "No current text at that citation in the approved collection",
            ));
        }
    }
    let day = text(body, "day", 10)?;
    if day.len() != 10 || chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_err() {
        return Err(Error::bad("Use a local calendar date YYYY-MM-DD"));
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
    writeln!(
        entry.body,
        "- [{}] {}",
        actor.id,
        summary.replace('\n', "\n  ")
    )
    .unwrap();
    let mut fields = json!({"actor":actor.id,"line":line});
    for key in ["status", "source", "owner", "next"] {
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
