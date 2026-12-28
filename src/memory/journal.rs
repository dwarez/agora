use super::*;
use std::fmt::Write;

pub(super) async fn log(
    db: &mut Db,
    actor: &Actor,
    scope: Option<&str>,
    body: &Value,
) -> Result<Document> {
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
