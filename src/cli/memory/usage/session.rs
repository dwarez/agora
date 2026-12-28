use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{Mode, OFlags, open};
use serde::Deserialize;
use serde_json::Value;

use super::{Arm, Metrics, context::BriefState};

const MAX_RECORD: u64 = 16 * 1024 * 1024;

#[derive(Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Model {
    provider: String,
    model: String,
    upstream_provider: Option<String>,
    upstream_model: Option<String>,
}

#[derive(Default)]
pub(super) struct Session {
    pub(super) child: bool,
    pub(super) models: HashSet<Model>,
    pub(super) unknown_model: bool,
    pub(super) side_models: HashSet<Model>,
    pub(super) unknown_side_model: bool,
    requests: usize,
    briefs: BriefState,
    after_retrieval: bool,
    after_repeat: bool,
    retrievals: HashSet<String>,
    tasks: HashSet<String>,
}

fn text(value: &Value) -> Result<&str> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .context("Expected a non-empty omp identifier")
}

fn next(reader: &mut BufReader<File>, buf: &mut Vec<u8>) -> Result<Option<Value>> {
    buf.clear();
    let n = reader
        .take(MAX_RECORD + 1)
        .read_until(b'\n', buf)
        .ok()
        .context("Cannot read session")?;
    if n == 0 {
        return Ok(None);
    }
    ensure!(n <= MAX_RECORD as usize, "Session record exceeds 16 MiB");
    Ok(Some(
        serde_json::from_slice(buf)
            .ok()
            .context("Invalid session JSONL")?,
    ))
}

impl Session {
    pub(super) fn read(
        path: &Path,
        root: Option<&Path>,
        arm: &mut Arm,
        seen: &mut HashSet<String>,
    ) -> Result<Self> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let file = File::from(
            open(path, flags, Mode::empty())
                .ok()
                .context("Cannot open session")?,
        );
        ensure!(
            file.metadata().is_ok_and(|m| m.is_file()),
            "Expected a regular session file"
        );
        let mut reader = BufReader::new(file);
        let mut buf = Vec::new();
        let mut header = next(&mut reader, &mut buf)?.context("Empty session")?;
        if header["type"] == "title" {
            ensure!(header["v"] == 1, "Unsupported omp title slot");
            header = next(&mut reader, &mut buf)?.context("Missing session header")?;
        }
        ensure!(
            header["type"] == "session" && header["version"] == 3,
            "Expected an omp v3 session JSONL header"
        );
        ensure!(
            seen.insert(text(&header["id"])?.to_owned()),
            "Duplicate session; use a distinct fresh session per arm and task"
        );
        let child = header["forkTrigger"] == "task";
        let linked = header["forkTrigger"] == "linked";
        ensure!(
            (child
                || linked
                || (header["parentSession"].is_null() && header["forkTrigger"].is_null()))
                && [
                    "forkBaseline",
                    "branchOf",
                    "inheritedThroughEntryId",
                    "continuationOf",
                    "forkedAt"
                ]
                .iter()
                .all(|key| header.get(key).is_none()),
            "Forks and continuations may double-count inherited usage; use fresh sessions"
        );
        let mut session = Self {
            child,
            ..Self::default()
        };
        if root.is_some() {
            arm.context.kb_reads.get_or_insert(0);
        }
        let mut ids = HashSet::new();
        while let Some(entry) = next(&mut reader, &mut buf)? {
            if let Some(id) = entry.get("id") {
                ensure!(ids.insert(text(id)?.to_owned()), "Repeated session entry");
            }
            session.entry(&entry, root, arm)?;
        }
        ensure!(session.requests > 0, "No assistant requests in session");
        for _ in &session.tasks {
            Self::task(&Value::Null, arm)?;
        }
        Ok(session)
    }

    fn entry(&mut self, entry: &Value, root: Option<&Path>, arm: &mut Arm) -> Result<()> {
        match text(&entry["type"])? {
            "message" => {
                let m = &entry["message"];
                match text(&m["role"])? {
                    "assistant" => self.assistant(m, root, arm)?,
                    "toolResult" => {
                        let id = text(&m["toolCallId"])?;
                        if self.retrievals.remove(id) {
                            arm.context.result(m)?;
                            self.after_retrieval = true;
                        }
                        if text(&m["toolName"])? == "task" {
                            ensure!(self.tasks.remove(id), "Unmatched task usage");
                            Self::task(&m["details"], arm)?;
                        }
                    }
                    "custom" | "hookMessage" => {
                        self.after_repeat |= arm.context.brief(m, &mut self.briefs)?
                    }
                    "user" | "developer" | "bashExecution" | "pythonExecution" | "fileMention"
                    | "branchSummary" | "compactionSummary" => (),
                    _ => bail!("Unsupported omp message role"),
                }
            }
            "model_usage" => {
                Self::model(entry, &mut self.side_models, &mut self.unknown_side_model)?;
                let record = Metrics::record(entry)?;
                arm.side_requests.add(record)?;
                arm.total.add(record)?;
            }
            "custom_message" => self.after_repeat |= arm.context.brief(entry, &mut self.briefs)?,
            "custom" if entry["customType"] == "agora.brief" => {
                self.after_repeat |= arm.context.brief(entry, &mut self.briefs)?
            }
            "custom" if entry["customType"] == "committed-head" => {
                arm.context.prompt(&entry["data"]["systemPrompt"])?
            }
            "session_init" => {
                self.child = true;
                arm.context.prompt(&entry["systemPrompt"])?;
            }
            "custom"
            | "thinking_level_change"
            | "model_change"
            | "sampling_change"
            | "service_tier_change"
            | "model_preset"
            | "compaction"
            | "branch_summary"
            | "reset_boundary"
            | "label"
            | "title_change"
            | "ttsr_injection"
            | "credential_pin"
            | "mode_change" => (),
            _ => bail!("Unsupported omp session entry"),
        }
        Ok(())
    }

    fn model(call: &Value, models: &mut HashSet<Model>, unknown: &mut bool) -> Result<()> {
        if call["provider"].is_null() || call["model"].is_null() {
            *unknown = true;
        } else {
            text(&call["provider"])?;
            text(&call["model"])?;
            models.insert(
                Model::deserialize(call)
                    .ok()
                    .context("Invalid model identity")?,
            );
        }
        Ok(())
    }

    fn assistant(&mut self, call: &Value, root: Option<&Path>, arm: &mut Arm) -> Result<()> {
        Self::model(call, &mut self.models, &mut self.unknown_model)?;
        let record = Metrics::record(call)?;
        if self.requests == 0 {
            arm.first_request.add(record)?;
        } else {
            arm.later_requests.add(record)?;
        }
        self.requests += 1;
        arm.total.add(record)?;
        if std::mem::take(&mut self.after_retrieval) {
            arm.after_retrieval.add(record)?;
        }
        if std::mem::take(&mut self.after_repeat) {
            arm.after_repeated_brief.add(record)?;
        }
        for block in call["content"]
            .as_array()
            .context("Expected assistant content blocks")?
        {
            match text(&block["type"])? {
                "text"
                | "image"
                | "thinking"
                | "redactedThinking"
                | "fallback"
                | "anthropicServerTool" => continue,
                "toolCall" => (),
                _ => bail!("Unsupported assistant content block"),
            }
            let name = text(&block["name"])?;
            let id = text(&block["id"])?;
            if arm.context.tool(name, &block["arguments"], root) {
                ensure!(
                    self.retrievals.insert(id.to_owned()),
                    "Duplicate outstanding retrieval"
                );
            } else if name == "task" {
                ensure!(
                    self.tasks.insert(id.to_owned()),
                    "Duplicate outstanding task"
                );
            }
        }
        Ok(())
    }

    fn task(details: &Value, arm: &mut Arm) -> Result<()> {
        let record = Metrics::record(details)?;
        arm.task_rollups.add(record)?;
        arm.total.add(record)
    }
}
