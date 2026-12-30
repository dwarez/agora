use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde_json::{Value, json};

// Only the host emits formatting instructions. Strings are literal text, arrays
// open a node or insert a leaf, and null closes the current node.
fn format(text: &str, budget: &mut usize) -> Option<Value> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut tokens = Vec::new();
    let mut depth = 0;
    let mut header = false;
    let mut size = 0;
    for event in Parser::new_ext(text, options) {
        if tokens.len() >= 2048 {
            return None;
        }
        let token = match event {
            Event::Start(tag) => {
                depth += 1;
                if depth > 32 {
                    return None;
                }
                match tag {
                    Tag::Paragraph => json!(["p"]),
                    Tag::Heading { level, .. } => json!([level.to_string()]),
                    Tag::BlockQuote(_) => json!(["blockquote"]),
                    Tag::CodeBlock(_) => json!(["pre"]),
                    Tag::HtmlBlock => json!(["p"]),
                    Tag::List(Some(start)) => json!(["ol", start]),
                    Tag::List(None) => json!(["ul"]),
                    Tag::Item => json!(["li"]),
                    Tag::Table(_) => json!(["table"]),
                    Tag::TableHead => {
                        header = true;
                        json!(["tr"])
                    }
                    Tag::TableRow => json!(["tr"]),
                    Tag::TableCell if header => json!(["th"]),
                    Tag::TableCell => json!(["td"]),
                    Tag::Emphasis => json!(["em"]),
                    Tag::Strong => json!(["strong"]),
                    Tag::Strikethrough => json!(["del"]),
                    Tag::Link { dest_url, .. } => {
                        size += dest_url.len() * 6;
                        json!(["a", dest_url.as_ref()])
                    }
                    Tag::Image { .. } => json!(["span"]),
                    _ => return None,
                }
            }
            Event::End(tag) => {
                depth -= 1;
                if tag == TagEnd::TableHead {
                    header = false;
                }
                Value::Null
            }
            Event::Html(s) | Event::InlineHtml(s) if s.trim_start().starts_with("<img ") => {
                let alt = s
                    .split_once(" alt=")
                    .and_then(|(_, value)| {
                        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
                        value[1..].split_once(quote).map(|(alt, _)| alt)
                    })
                    .filter(|alt| !alt.is_empty())
                    .unwrap_or("Image");
                size += alt.len() * 6;
                json!(alt)
            }
            Event::Text(s) | Event::Html(s) | Event::InlineHtml(s) => {
                size += s.len() * 6;
                Value::String(s.into_string())
            }
            Event::Code(s) => {
                size += s.len() * 6;
                json!(["code", s.as_ref()])
            }
            Event::SoftBreak => Value::String("\n".into()),
            Event::HardBreak => json!(["br"]),
            Event::Rule => json!(["hr"]),
            Event::TaskListMarker(checked) => json!(["task", checked]),
            _ => return None,
        };
        size += 24;
        if size > *budget {
            return None;
        }
        tokens.push(token);
    }
    if tokens.len() == 3 && tokens[1] == text && tokens[0][0] == "p" {
        return None;
    }
    *budget -= size;
    Some(Value::Array(tokens))
}

pub(super) fn render(view: &mut Value) {
    // Leave room for the original text, receipts and encryption in the relay frame.
    let mut budget = 384 * 1024;
    let mut attach = |items: &mut [Value]| {
        for item in items.iter_mut().rev() {
            if let Some(text) = item["text"].as_str()
                && let Some(tokens) = format(text, &mut budget)
            {
                item["markdown"] = tokens;
            }
        }
    };
    if let Some(messages) = view
        .pointer_mut("/conversation/messages")
        .and_then(Value::as_array_mut)
    {
        attach(messages);
    }
    if let Some(sessions) = view.get_mut("sessions").and_then(Value::as_array_mut) {
        for session in sessions {
            if let Some(replies) = session["replies"].as_array_mut() {
                attach(replies);
            }
        }
    }
}
