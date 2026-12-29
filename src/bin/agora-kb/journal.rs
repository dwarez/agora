use super::{current, digest, save};
use agora::Db;
use anyhow::{Context, Result, ensure};
use chrono::{Local, NaiveDate};
use serde_json::{Value, json};

const START: &str = "<!-- slack-journal:start -->";
const END: &str = "<!-- slack-journal:end -->";

fn section(body: &str) -> Result<Option<&str>> {
    if !body.contains(START) && !body.contains(END) {
        return Ok(None);
    }
    let (begin, end) = (
        body.find(START).context("Missing Slack start")?,
        body.find(END).context("Missing Slack end")?,
    );
    ensure!(
        begin < end && body.matches(START).count() == 1 && body.matches(END).count() == 1,
        "Ambiguous Slack section"
    );
    Ok(Some(&body[begin..end + END.len()]))
}

pub(super) fn seal(body: &str, meta: &mut Value) -> Result<()> {
    if let Some(block) = section(body)? {
        meta["generated_sha256"] = json!(digest(block));
    }
    Ok(())
}

pub(super) async fn write(db: &mut Db, slack: Option<NaiveDate>, text: &str) -> Result<Value> {
    let today = Local::now().date_naive();
    let day = slack.unwrap_or(today);
    ensure!(day <= today, "Cannot write a future day");
    let path = format!("Work/Journal/{}/{day}.md", day.format("%Y-%m"));
    let old = current(db, &path).await?;
    let mut body = if let Some(doc) = &old {
        ensure!(
            doc.kind == "journal" && doc.meta["day"] == day.to_string(),
            "Unexpected daily record"
        );
        ensure!(
            doc.meta["sha256"] == digest(&doc.body),
            "Daily record changed outside the journal. Review before writing"
        );
        doc.body.clone()
    } else {
        format!(
            "---\ntype: log\nsummary: Work journal {day}\ntags: [journal]\nupdated: {today}\n---\n# {day}\n"
        )
    };
    let lines: Vec<String> = if slack.is_some() {
        serde_json::from_str(text)?
    } else {
        text.lines().map(str::to_owned).collect()
    };
    ensure!(
        !lines.is_empty()
            && lines.iter().all(|line| line.starts_with("- ")
                && line.trim().len() > 1
                && !line.contains(['\n', '\r'])
                && !line.contains(START)
                && !line.contains(END)),
        "Expected one top-level bullet per line"
    );
    let block = section(&body)?;
    if slack.is_some() {
        let new = format!("{START}\n## Slack\n\n{}\n{END}", lines.join("\n"));
        if let Some(block) = block {
            ensure!(
                old.as_ref().unwrap().meta["generated_sha256"] == digest(block),
                "Slack section changed outside delivery"
            );
            body = body.replacen(block, &new, 1);
        } else {
            body.push_str(&format!("\n{new}\n"));
        }
    } else {
        let visible = block.map_or_else(
            || std::borrow::Cow::Borrowed(body.as_str()),
            |b| std::borrow::Cow::Owned(body.replacen(b, "", 1)),
        );
        let mut existing: std::collections::HashSet<_> = visible.lines().collect();
        let mut additions = String::new();
        for line in &lines {
            if existing.insert(line) {
                additions.push_str(line);
                additions.push('\n');
            }
        }
        if !additions.is_empty() {
            if !body.ends_with('\n') {
                body.push('\n');
            }
            body.push_str(&additions);
        }
    }
    save(db, old.as_ref(), &path, body, true).await
}
