use std::path::{Component, Path};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize, Serialize)]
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

#[derive(Default, Deserialize, Serialize)]
struct Briefs {
    count: usize,
    text: Size,
    repeats: usize,
    repeated_text: Size,
}

impl Briefs {
    fn add(&mut self, content: &Value, seen: &mut bool) -> Result<bool> {
        let mut size = Size::default();
        if let Some(text) = content.as_str() {
            size.add(text);
        } else {
            for block in content.as_array().context("Invalid briefing")? {
                size.add(block["text"].as_str().context("Expected text briefing")?);
            }
        }
        Ok(self.record(size, seen))
    }

    fn record(&mut self, size: Size, seen: &mut bool) -> bool {
        let repeat = *seen;
        self.text.bytes += size.bytes;
        self.text.chars += size.chars;
        if repeat {
            self.repeated_text.bytes += size.bytes;
            self.repeated_text.chars += size.chars;
            self.repeats += 1;
        }
        self.count += 1;
        *seen = true;
        repeat
    }
}

#[derive(Default, Deserialize, Serialize)]
struct Routed {
    blocks: usize,
    frame: Size,
    guides: Size,
    note: Size,
    siblings: Size,
    lean: Size,
}

impl Routed {
    fn bytes(&self) -> usize {
        self.frame.bytes
            + self.guides.bytes
            + self.note.bytes
            + self.siblings.bytes
            + self.lean.bytes
    }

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

#[derive(Default, Deserialize, Serialize)]
pub(super) struct ContextUsage {
    thread: Briefs,
    personal: Briefs,
    routed_snapshots: Option<Routed>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) live_vault: bool,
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
    pub(super) fn private_brief(&self) -> bool {
        self.personal.count > 0 && self.personal.text.bytes > 0
    }

    pub(super) fn vault_observed(&self) -> bool {
        self.live_vault
            || self.kb_reads.is_some_and(|n| n > 0)
            || self.routed_snapshots.as_ref().is_some_and(|r| r.blocks > 0)
    }

    pub(super) fn delta(&self, baseline: &Self) -> Value {
        let diff = |a: usize, b: usize| a as i128 - b as i128;
        let routed = self
            .routed_snapshots
            .as_ref()
            .zip(baseline.routed_snapshots.as_ref())
            .map(|(a, b)| diff(a.bytes(), b.bytes()));
        json!({
            "routed_snapshot_bytes": routed,
            "personal_brief_bytes": diff(self.personal.text.bytes, baseline.personal.text.bytes),
            "thread_brief_bytes": diff(self.thread.text.bytes, baseline.thread.text.bytes),
            "memory_reads": diff(self.memory_reads, baseline.memory_reads),
            "thread_reads": diff(self.thread_reads, baseline.thread_reads),
            "kb_reads": self.kb_reads.zip(baseline.kb_reads).map(|(a, b)| diff(a, b)),
            "retrieval_results": diff(self.retrieval_results, baseline.retrieval_results),
            "retrieval_errors": diff(self.retrieval_errors, baseline.retrieval_errors),
            "recorded_result_bytes": diff(self.recorded_result_text.bytes, baseline.recorded_result_text.bytes),
        })
    }

    pub(super) fn brief(&mut self, entry: &Value, state: &mut BriefState) -> Result<bool> {
        if entry["type"] == "custom" && entry["customType"] == "agora.brief" {
            let data = &entry["data"];
            let (total, seen) = match data["customType"].as_str() {
                Some("agora.thread") => (&mut self.thread, &mut state.thread),
                Some("agora.personal") => (&mut self.personal, &mut state.personal),
                _ => anyhow::bail!("Unknown Agora briefing kind"),
            };
            let size = Size::deserialize(data)
                .ok()
                .context("Invalid briefing size")?;
            ensure!(
                size.chars <= size.bytes && size.bytes <= 1024 * 1024,
                "Invalid briefing size"
            );
            return Ok(total.record(size, seen));
        }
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
            Value::Array(values) => {
                // A recorded block list with no route is evidence of zero, unlike a missing snapshot.
                self.routed_snapshots.get_or_insert_default();
                values.as_slice()
            }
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
            | "agora_journal_read"
            | "agora_search"
            | "recall"
            | "reflect" => self.memory_reads += 1,
            "agora_inbox" | "agora_history" | "agora_message" | "agora_trail" => {
                self.thread_reads += 1
            }
            "agora_memory_log"
            | "agora_memory_save"
            | "agora_remember"
            | "retain"
            | "agora_journal_append"
            | "agora_note_amend"
            | "memory_edit"
            | "learn" => {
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

    pub(super) fn result(&mut self, message: &Value, live: bool) -> Result<()> {
        self.retrieval_results += 1;
        self.retrieval_errors += usize::from(
            message["isError"]
                .as_bool()
                .context("Missing tool result status")?,
        );
        if live {
            let size = Size::deserialize(&message["size"])
                .ok()
                .context("Missing result size")?;
            ensure!(
                size.chars <= size.bytes && size.bytes <= 16 * 1024 * 1024,
                "Invalid result size"
            );
            self.recorded_result_text.bytes += size.bytes;
            self.recorded_result_text.chars += size.chars;
            return Ok(());
        }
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
