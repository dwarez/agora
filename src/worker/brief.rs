use crate::{Db, Result};
use sqlx::FromRow;

fn excerpt(text: &str, max: usize) -> String {
    let end = text.floor_char_boundary(max);
    let mut line = text[..end].split_whitespace().collect::<Vec<_>>().join(" ");
    if end < text.len() {
        line.push('…')
    }
    line
}

#[derive(FromRow)]
struct Citation {
    key: String,
    value: String,
    source: Option<String>,
    revision: i64,
    name: String,
}

async fn evidence(db: &mut Db, t: &str, query: &str, limit: i64) -> Result<String> {
    let rows: Vec<Citation> = sqlx::query_as(
        "SELECT f.key,f.value,f.source,f.revision,a.name FROM facts f JOIN actors a ON a.id=f.actor
         WHERE f.thread=? AND f.searchable IS NOT NULL AND (?2='' OR instr(f.searchable,?2))
         ORDER BY f.seq DESC LIMIT ?3",
    )
    .bind(t)
    .bind(query.to_lowercase())
    .bind(limit)
    .fetch_all(db)
    .await?;
    if rows.is_empty() {
        return Ok(if query.is_empty() {
            "No shared facts yet."
        } else {
            "No matching current facts. Try another term or check Knowledge."
        }
        .into());
    }
    let mut result = String::new();
    for row in rows {
        result.push_str(&format!(
            "\n- {} (r{}, {}): {}",
            excerpt(&row.key, 140),
            row.revision,
            row.name,
            excerpt(&row.value, 520)
        ));
        if let Some(source) = row.source {
            result.push_str(&format!("\n  Source: {}", excerpt(&source, 360)));
        }
    }
    Ok(result)
}

pub(super) async fn lookup(db: &mut Db, t: &str, query: &str) -> Result<String> {
    if query.len() > 200 {
        return Ok(
            "Search needs a shorter query. Send a term of at most 200 UTF-8 bytes to agora.lookup."
                .into(),
        );
    }
    let evidence = evidence(db, t, query, 8).await?;
    Ok(format!(
        "Current facts matching “{}”\n{}",
        excerpt(query, 200),
        evidence.trim_start()
    ))
}

pub(super) async fn handoff(db: &mut Db, t: &str, request: i64) -> Result<String> {
    let (title,actions,max,remaining,held,spent):(String,i64,i64,i64,i64,i64)=sqlx::query_as(
        "SELECT t.title,b.actions,b.max_actions,b.limit_micros-b.reserved_micros-b.spent_micros,b.reserved_micros,b.spent_micros
         FROM threads t JOIN budgets b ON t.id=b.thread WHERE t.id=?")
        .bind(t).fetch_one(&mut *db).await?;
    let (open,claimed,uncertain):(i64,i64,i64)=sqlx::query_as(
        "SELECT count(*) FILTER(WHERE status='open'),count(*) FILTER(WHERE status='claimed'),count(*) FILTER(WHERE status='uncertain')
         FROM messages WHERE thread=? AND kind='request' AND status!='acked' AND seq<>?")
        .bind(t).bind(request).fetch_one(&mut *db).await?;
    let mut result =
        format!("{title}\n{open} open, {claimed} claimed, {uncertain} need human review.");
    let tasks:Vec<(String,String,String,Option<String>)>=sqlx::query_as(
        "SELECT m.topic,m.status,m.body,a.name FROM messages m LEFT JOIN actors a ON a.id=m.claimed_by
         WHERE m.thread=? AND m.kind='request' AND m.status!='acked' AND m.seq<>?
         ORDER BY (m.status='uncertain') DESC,m.seq ASC LIMIT 5")
        .bind(t).bind(request).fetch_all(&mut *db).await?;
    for (topic, status, body, assignee) in tasks {
        result.push_str(&format!(
            "\n- {topic} [{status}{}]: {}",
            assignee.map(|s| format!(", {s}")).unwrap_or_default(),
            excerpt(&body, 220)
        ));
    }
    let recent:Vec<(String,String,String)>=sqlx::query_as(
        "SELECT m.topic,m.body,coalesce(a.name,'Owner') FROM messages m LEFT JOIN actors a ON a.id=m.claimed_by
         WHERE m.thread=? AND m.kind='request' AND m.status='acked' AND m.withdrawal IS NULL
           AND NOT EXISTS(SELECT 1 FROM local_runs r WHERE r.request=m.seq AND r.status='completed')
         ORDER BY m.seq DESC LIMIT 3")
        .bind(t).fetch_all(&mut *db).await?;
    if !recent.is_empty() {
        result.push_str("\n\nClosed requests");
    }
    for (topic, body, name) in recent {
        result.push_str(&format!("\n- {topic} ({name}): {}", excerpt(&body, 180)));
    }
    let facts = evidence(db, t, "", 5).await?;
    result.push_str(&format!("\n\nCurrent shared facts\n{}", facts.trim_start()));
    let usd = |amount: i64| format!("${}.{:06}", amount / 1_000_000, amount % 1_000_000);
    result.push_str(&format!("\n\nThread budget: {actions}/{max} actions, {} remaining, {} held, {} settled. External spend is not tracked automatically.",usd(remaining),usd(held),usd(spent)));
    Ok(result)
}
