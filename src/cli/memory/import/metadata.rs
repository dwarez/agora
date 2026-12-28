use agora::memory::links::links;
use anyhow::Result;
use chrono::NaiveDate;
use serde_json::{Value, json};
use std::path::Path;

const MAX_META: usize = 256 * 1024;

fn fields(raw: &str) -> Option<Value> {
    if let Ok(value) = serde_yaml_ng::from_str::<Value>(raw) {
        return Some(value);
    }
    let mut quoted = String::new();
    for line in raw.lines() {
        if let Some((key, value)) = line.split_once(": ") {
            let value = value.trim();
            let template = value.starts_with("{{") && value.ends_with("}}");
            let prose = matches!(key, "summary" | "description" | "title")
                && value.contains(": ")
                && !value.starts_with(['"', '\'', '[', '{']);
            if template || prose {
                quoted.push_str(key);
                quoted.push_str(": ");
                quoted.push_str(&serde_json::to_string(value).ok()?);
                quoted.push('\n');
                continue;
            }
        }
        quoted.push_str(line);
        quoted.push('\n');
    }
    serde_yaml_ng::from_str(&quoted).ok()
}

fn frontmatter(body: &str, warnings: &mut Vec<&'static str>) -> Option<Value> {
    let mut lines = body.trim_start_matches('\u{feff}').split_inclusive('\n');
    if lines.next()?.trim_end() != "---" {
        return None;
    }
    let mut end = 0;
    for line in lines {
        if matches!(line.trim_end(), "---" | "...") {
            let start = body.find('\n')? + 1;
            if end > MAX_META {
                warnings.push("large frontmatter preserved as text only");
                return None;
            }
            return match fields(&body[start..start + end]) {
                Some(map @ Value::Object(_)) => Some(map),
                Some(Value::Null) => Some(json!({})),
                _ => {
                    warnings.push("unsupported YAML frontmatter preserved as text");
                    None
                }
            };
        }
        end += line.len();
    }
    warnings.push("unterminated frontmatter preserved as text");
    None
}

fn properties(meta: &mut Value, fields: Value, warnings: &mut Vec<&'static str>) {
    for (key, names) in [
        ("aliases", &["aliases", "alias"][..]),
        ("paths", &["paths", "path"][..]),
        (
            "repos",
            &[
                "repos",
                "repo",
                "remotes",
                "remote",
                "repository",
                "repositories",
            ][..],
        ),
        ("tags", &["tags", "tag"][..]),
    ] {
        let mut values = Vec::new();
        for name in names {
            let Some(value) = fields.get(*name) else {
                continue;
            };
            let list = value
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(value));
            for item in list {
                if let Some(text) = item.as_str() {
                    let text = text.trim();
                    if !text.is_empty() {
                        values.push(text);
                    }
                } else if !item.is_null() && !warnings.contains(&"non-text frontmatter list item") {
                    warnings.push("non-text frontmatter list item");
                }
            }
        }
        if !values.is_empty() {
            meta[key] = json!(values);
        }
    }
    for key in ["type", "owner", "next", "created", "updated", "date"] {
        if let Some(text) = fields[key].as_str() {
            meta[key] = json!(text);
        }
    }
    if matches!(
        fields["status"].as_str(),
        Some("open" | "blocked" | "done" | "decided")
    ) {
        meta["status"] = fields["status"].clone();
    }
    meta["frontmatter"] = fields;
}

fn day(text: &str) -> bool {
    text.len() == 10 && NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
}

fn classify(path: &Path, meta: &mut Value) -> &'static str {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let kind = meta["type"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let daily = day(stem);
    if daily {
        meta["day"] = json!(stem);
    } else if let Some(date) = ["day", "date"]
        .iter()
        .filter_map(|key| meta["frontmatter"][*key].as_str())
        .find(|s| day(s))
    {
        meta["day"] = json!(date);
    }
    if daily || matches!(kind.as_str(), "daily" | "journal" | "daily-note") {
        return "journal";
    }
    if kind == "decision" {
        return "decision";
    }
    if matches!(
        kind.as_str(),
        "guide" | "folder guide" | "folder-guide" | "index" | "moc"
    ) || matches!(
        stem.to_ascii_lowercase().as_str(),
        "index" | "readme" | "guide" | "kb"
    ) || path
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|s| s == stem)
    {
        return "guide";
    }
    "note"
}

pub(super) fn extract(
    path: &str,
    bytes: &[u8],
    modified: i64,
    warnings: &mut Vec<&'static str>,
) -> Result<(&'static str, Value)> {
    let file = Path::new(path);
    let mut meta = json!({"source": path, "source_modified_ms": modified});
    let markdown = file
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"));
    if !markdown {
        meta["mime"] = json!(
            mime_guess::from_path(file)
                .first_or_octet_stream()
                .essence_str()
        );
        return Ok(("attachment", meta));
    }
    let Ok(body) = std::str::from_utf8(bytes) else {
        warnings.push("non-UTF-8 Markdown preserved as attachment");
        return Ok(("attachment", meta));
    };
    if bytes.len() > 4 * 1024 * 1024 || body.contains('\0') {
        warnings.push("oversized or binary Markdown preserved as attachment");
        return Ok(("attachment", meta));
    }
    if !body.is_empty() {
        meta["source"] = json!(format!("{path}:1-{}", body.lines().count()));
    }
    if let Some(fields) = frontmatter(body, warnings) {
        properties(&mut meta, fields, warnings);
    }
    let kind = classify(file, &mut meta);
    if body.contains("```dataview") || body.contains("<%") || body.contains("```query") {
        warnings.push("dynamic content preserved as text, not evaluated");
    }
    let targets = links(path, body);
    if !targets.is_empty() {
        meta["links"] = json!(targets);
    }
    if serde_json::to_vec(&meta)?.len() > MAX_META {
        warnings.push("large metadata preserved in original Markdown");
        meta.as_object_mut().unwrap().remove("frontmatter");
        if serde_json::to_vec(&meta)?.len() > MAX_META {
            meta.as_object_mut()
                .unwrap()
                .retain(|key, _| matches!(key.as_str(), "source" | "source_modified_ms" | "day"));
        }
    }
    Ok((kind, meta))
}
