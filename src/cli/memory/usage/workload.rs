use serde_json::Value;
use sha2::{Digest, Sha256};

// Keep only a streaming comparison key. Neither the text nor the key is report data.
#[derive(Default)]
pub(super) struct Workload {
    key: Sha256,
    users: usize,
    initialized: bool,
    unknown: bool,
    interrupted: bool,
    stopped: bool,
}

impl Workload {
    pub(super) fn turns(&self) -> usize {
        // A child can record its task only in session_init, or repeat it as a user message.
        self.users.max(usize::from(self.initialized))
    }

    pub(super) fn matches(&self, other: &Self) -> Option<bool> {
        if self.unknown || other.unknown || self.turns() == 0 || other.turns() == 0 {
            return None;
        }
        Some(
            self.turns() == other.turns()
                && self.key.clone().finalize() == other.key.clone().finalize(),
        )
    }

    pub(super) fn completed(&self) -> bool {
        self.stopped && !self.interrupted
    }

    pub(super) fn assistant(&mut self, call: &Value) {
        self.unknown |= self.turns() == 0;
        let reason = call["stopReason"].as_str();
        self.stopped = reason == Some("stop");
        self.interrupted |= !matches!(reason, Some("stop" | "toolUse"));
    }

    // Length framing distinguishes ["ab", "c"] from ["a", "bc"], including inside a turn.
    fn part(&mut self, kind: u8, text: &str) {
        self.key.update([kind]);
        self.key.update((text.len() as u64).to_le_bytes());
        self.key.update(text.as_bytes());
    }

    pub(super) fn init(&mut self, entry: &Value) {
        self.initialized = true;
        let task = entry["task"].as_str().unwrap_or_default();
        self.unknown |= task.trim().is_empty();
        self.part(b'i', task);
        if let Some(context) = entry["context"].as_str() {
            self.part(b'c', context);
        }
    }

    pub(super) fn message(&mut self, message: &Value) {
        let custom = message["role"] != "user";
        if message["synthetic"] == true
            || message["attribution"] == "agent"
            || message["excludeFromContext"] == true
            || (custom && message["attribution"] != "user")
        {
            return;
        }
        self.users += 1;
        self.stopped = false;
        self.unknown |=
            !message["historyRewriteAt"].is_null() || !message["shakeRewriteAt"].is_null();
        let kind = message["customType"].as_str().unwrap_or("user");
        self.part(b'u', kind);
        let content = &message["content"];
        let mut has_text = false;
        let blocks = content
            .as_array()
            .map_or(std::slice::from_ref(content), Vec::as_slice);
        for block in blocks {
            let text = if block["type"] == "text" {
                &block["text"]
            } else {
                block
            };
            if let Some(text) = text.as_str() {
                self.part(b't', text);
                has_text |= !text.trim().is_empty();
            } else {
                self.unknown = true;
            }
        }
        self.unknown |= !has_text;
        // A structured draft can carry additional input not represented by the displayed text.
        let rich = if custom {
            &message["details"]["richText"]
        } else {
            &message["richText"]
        };
        if let Some(parts) = rich.as_array() {
            for part in parts {
                if let Some(text) = part.as_str() {
                    self.part(b'r', text);
                } else if part["type"] == "md"
                    && let Some(text) = part["data"].as_str()
                {
                    self.part(b'm', text);
                } else {
                    self.unknown = true;
                }
            }
        } else if !rich.is_null() {
            self.unknown = true;
        }
    }
}
