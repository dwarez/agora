use std::path::{Component, Path};

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;

#[derive(Default, Serialize)]
struct Size {
    chars: usize,
    bytes: usize,
}

impl Size {
    fn add(&mut self, text: &str) {
        self.chars += text.chars().count();
        self.bytes += text.len();
    }
}

#[derive(Default, Serialize)]
struct Briefs {
    count: usize,
    text: Size,
    repeats: usize,
    repeated_text: Size,
}

impl Briefs {
    fn add(&mut self, content: &Value, seen: &mut bool) -> Result<bool> {
        let repeat = *seen;
        let mut add = |text: &str| {
            self.text.add(text);
            if repeat {
                self.repeated_text.add(text);
            }
        };
        if let Some(text) = content.as_str() {
            add(text);
        } else {
            for block in content.as_array().context("Invalid briefing")? {
                add(block["text"].as_str().context("Expected text briefing")?);
            }
        }
        self.count += 1;
        self.repeats += usize::from(repeat);
        *seen = true;
        Ok(repeat)
    }
}

#[derive(Default, Serialize)]
struct Routed {
    blocks: usize,
    frame: Size,
    guides: Size,
    note: Size,
    siblings: Size,
    lean: Size,
}

impl Routed {
    fn block(&mut self, block: &str) -> Result<()> {
        self.blocks += 1;
        if block.starts_with("<kb-context mode=\"lean\">") {
            self.lean.add(block);
            return Ok(());
        }
        let (prefix, rest) = block
            .strip_suffix("\n\n</kb-context>")
            .and_then(|b| b.split_once("\n\n<note path="))
            .context("Unsupported routed KB block")?;
        self.frame.add(prefix);
        self.frame.add("\n\n</kb-context>");
        let notes = if let Some((notes, siblings)) = rest.rsplit_once("</note>\n\nOther notes in ")
        {
            self.siblings.add("\n\nOther notes in ");
            self.siblings.add(siblings);
            notes
        } else {
            rest.strip_suffix("</note>")
                .context("Incomplete routed KB block")?
        };
        let mut parts = notes.split("</note>\n\n<note path=").peekable();
        while let Some(note) = parts.next() {
            let section = if parts.peek().is_some() {
                &mut self.guides
            } else {
                &mut self.note
            };
            section.add("\n\n<note path=");
            section.add(note);
            section.add("</note>");
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct BriefState {
    thread: bool,
    personal: bool,
}

#[derive(Default, Serialize)]
pub(super) struct ContextUsage {
    thread: Briefs,
    personal: Briefs,
    routed_snapshots: Option<Routed>,
    tool_calls: usize,
    memory_reads: usize,
    memory_writes: usize,
    thread_reads: usize,
    pub(super) kb_reads: Option<usize>,
    retrieval_results: usize,
    retrieval_errors: usize,
    recorded_result_text: Size,
}

impl ContextUsage {
    pub(super) fn brief(&mut self, entry: &Value, state: &mut BriefState) -> Result<bool> {
        if entry["excludeFromContext"] == true {
            return Ok(false);
        }
        match entry["customType"]
            .as_str()
            .context("Missing custom message type")?
        {
            "agora.thread" => self.thread.add(&entry["content"], &mut state.thread),
            "agora.personal" => self.personal.add(&entry["content"], &mut state.personal),
            _ => Ok(false),
        }
    }

    pub(super) fn prompt(&mut self, prompt: &Value) -> Result<()> {
        let blocks = match prompt {
            Value::String(_) => std::slice::from_ref(prompt),
            Value::Array(values) => values.as_slice(),
            _ => anyhow::bail!("Missing system prompt blocks"),
        };
        for block in blocks {
            let text = block.as_str().context("Invalid system prompt block")?;
            if text.starts_with("<kb-context ") {
                ensure!(
                    text.ends_with("</kb-context>"),
                    "Incomplete routed KB block"
                );
                self.routed_snapshots.get_or_insert_default().block(text)?;
            }
        }
        Ok(())
    }

    pub(super) fn tool(&mut self, name: &str, args: &Value, root: Option<&Path>) -> bool {
        self.tool_calls += 1;
        match name.strip_prefix("mcp__").unwrap_or(name) {
            "agora_memory_get"
            | "agora_memory_search"
            | "agora_memory_history"
            | "agora_search"
            | "recall"
            | "reflect" => self.memory_reads += 1,
            "agora_inbox" | "agora_history" | "agora_message" | "agora_trail" => {
                self.thread_reads += 1
            }
            "agora_memory_log" | "agora_memory_save" | "agora_remember" | "retain"
            | "memory_edit" | "learn" => {
                self.memory_writes += 1;
                return false;
            }
            "read" | "grep" | "glob"
                if root.is_some_and(|root| {
                    args["path"].as_str().is_some_and(|paths| {
                        paths.split(';').any(|p| {
                            let path = Path::new(p);
                            path.starts_with(root)
                                && !path.components().any(|c| c == Component::ParentDir)
                        })
                    })
                }) =>
            {
                *self.kb_reads.get_or_insert(0) += 1
            }
            _ => return false,
        }
        true
    }

    pub(super) fn result(&mut self, message: &Value) -> Result<()> {
        self.retrieval_results += 1;
        self.retrieval_errors += usize::from(
            message["isError"]
                .as_bool()
                .context("Missing tool result status")?,
        );
        for block in message["content"]
            .as_array()
            .context("Invalid tool result")?
        {
            if block["type"] == "text" {
                self.recorded_result_text
                    .add(block["text"].as_str().context("Invalid tool result text")?);
            }
        }
        Ok(())
    }
}
