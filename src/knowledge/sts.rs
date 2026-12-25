use crate::{Error, Result};
use serde_json::Value;

const MAX_BYTES: usize = 8 * 1024 * 1024;

pub(crate) fn validate(jsonl: &str) -> Result<()> {
    if jsonl.len() > MAX_BYTES {
        return Err(Error::bad("STS trace exceeds 8 MiB"));
    }
    let mut lines = jsonl.lines();
    let header = parse(lines.next().unwrap_or_default(), 1)?;
    if header["type"] != "session"
        || !nonempty(&header["harness"])
        || !nonempty(&header["id"])
        || !optional_text(&header, "name")
    {
        return Err(Error::bad(
            "STS line 1: expected a session with harness, id and optional name",
        ));
    }
    let mut messages = 0;
    for line in lines {
        let number = messages + 2;
        let envelope = parse(line, number)?;
        if envelope["type"] != "message" {
            return Err(Error::bad(format!(
                "STS line {number}: expected a message envelope"
            )));
        }
        validate_message(&envelope["message"])
            .map_err(|why| Error::bad(format!("STS line {number}: {why}")))?;
        messages += 1;
    }
    if messages == 0 {
        return Err(Error::bad("STS trace needs at least one message"));
    }
    Ok(())
}

fn parse(line: &str, number: usize) -> Result<Value> {
    serde_json::from_str(line).map_err(|_| Error::bad(format!("STS line {number}: invalid JSON")))
}

fn nonempty(value: &Value) -> bool {
    value.as_str().is_some_and(|s| !s.trim().is_empty())
}

fn optional_text(object: &Value, key: &str) -> bool {
    object.get(key).is_none_or(Value::is_string)
}

fn validate_message(message: &Value) -> Result<(), &'static str> {
    let role = message["role"].as_str();
    if !matches!(role, Some("user" | "assistant" | "system" | "tool")) {
        return Err("expected a user, assistant, system or tool role");
    }
    if !message["content"].is_string()
        || !optional_text(message, "reasoningContent")
        || !optional_text(message, "model")
    {
        return Err("expected content and optional reasoningContent and model as text");
    }
    if message.get("timestamp").is_some_and(|t| !t.is_i64()) {
        return Err("timestamp must be epoch milliseconds");
    }
    if let Some(id) = message.get("toolCallId")
        && (role != Some("tool") || !nonempty(id))
    {
        return Err("toolCallId must be a nonempty string on a tool result");
    }
    if let Some(calls) = message.get("toolCalls") {
        let calls = calls
            .as_array()
            .filter(|_| role == Some("assistant"))
            .ok_or("toolCalls must be an array on an assistant message")?;
        for call in calls {
            let function = &call["function"];
            if !nonempty(&call["id"]) || !nonempty(&function["name"]) {
                return Err("tool calls require id and function.name");
            }
            if function["arguments"]
                .as_str()
                .is_none_or(|s| serde_json::from_str::<Value>(s).is_err())
            {
                return Err("function.arguments must contain JSON encoded as a string");
            }
        }
    }
    Ok(())
}
