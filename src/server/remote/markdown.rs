use super::{Device, images::Images};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use serde_json::{Value, json};

fn html_image(html: &str) -> Option<(&str, &str, Option<u16>)> {
    let tag = html.trim().strip_suffix('>')?;
    let mut attrs = tag.strip_suffix('/').unwrap_or(tag).strip_prefix("<img")?;
    let (mut src, mut alt, mut width) = (None, "", None);
    while !attrs.trim().is_empty() {
        if !attrs.starts_with(char::is_whitespace) {
            return None;
        }
        let (key, value) = attrs.trim_start().split_once('=')?;
        let value = value.trim_start();
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, rest) = value[1..].split_once(quote)?;
        match key.trim_end() {
            "src" if src.is_none() => src = Some(value),
            "alt" => alt = value,
            "width" => width = value.parse::<u16>().ok().filter(|w| *w > 0),
            "height" => (),
            _ => return None,
        }
        attrs = rest;
    }
    Some((src?, alt, width))
}

// Only the host emits formatting instructions. Strings are literal text, arrays
// open a node or insert a leaf, and null closes the current node.
fn format(text: &str, budget: &mut usize, mut images: Option<&mut Images>) -> Option<Value> {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut tokens = Vec::new();
    let mut depth = 0;
    let mut header = false;
    let mut size = 0;
    let mut events = Parser::new_ext(text, options);
    while let Some(event) = events.next() {
        if tokens.len() >= 2048 {
            return None;
        }
        let token = match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                let mut alt = String::new();
                let mut nested = 0;
                for child in events.by_ref() {
                    match child {
                        Event::Start(Tag::Image { .. }) => nested += 1,
                        Event::End(TagEnd::Image) if nested == 0 => break,
                        Event::End(TagEnd::Image) => nested -= 1,
                        Event::Text(text) | Event::Code(text) => alt.push_str(&text),
                        _ => (),
                    }
                }
                size += alt.len() * 6 + 64;
                let key = images.as_deref_mut().and_then(|i| i.register(&dest_url));
                json!(["image", key, alt])
            }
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
            Event::Html(s) | Event::InlineHtml(s) => {
                if let Some((src, alt, width)) = html_image(&s) {
                    size += alt.len() * 6 + 64;
                    let key = images.as_deref_mut().and_then(|i| i.register(src));
                    json!(["image", key, alt, width])
                } else {
                    size += s.len() * 6;
                    Value::String(s.into_string())
                }
            }
            Event::Text(s) => {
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

pub(super) fn render(view: &mut Value, device: &mut Device) {
    // Leave room for the original text, receipts and encryption in the relay frame.
    let mut budget = 384 * 1024;
    let mut attach = |section: &mut Value, field: &str| {
        let Some(grant) = section["session"].as_str().and_then(|s| device.grant(s)) else {
            return;
        };
        let Some(items) = section.get_mut(field).and_then(Value::as_array_mut) else {
            return;
        };
        for item in items.iter_mut().rev() {
            let eligible = grant.connected && (field == "replies" || item["role"] == "assistant");
            if let Some(text) = item["text"].as_str()
                && let Some(tokens) =
                    format(text, &mut budget, eligible.then_some(&mut grant.images))
            {
                item["markdown"] = tokens;
            }
        }
    };
    if let Some(page) = view.get_mut("conversation") {
        attach(page, "messages");
    }
    if let Some(sessions) = view.get_mut("sessions").and_then(Value::as_array_mut) {
        for session in sessions {
            attach(session, "replies");
        }
    }
}
