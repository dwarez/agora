use crate::{Error, Result};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
use tokio::time::Instant;

#[derive(Default)]
pub(super) struct Presence {
    sessions: BTreeMap<(String, &'static str), Instant>,
}

#[derive(Deserialize)]
struct Heartbeat {
    id: String,
    active: bool,
}

impl Presence {
    pub(super) fn update(&mut self, body: Value, now: Instant) -> Result<()> {
        let harness = match body.get("harness") {
            None => "omp",
            Some(h) if h == "omp" => "omp",
            Some(h) if h == "pi" => "pi",
            _ => return Err(Error::bad("Expected omp or pi")),
        };
        let Heartbeat { id, active } = serde_json::from_value(body)?;
        if id.len() != 32 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(Error::bad("id must be 32 lowercase hexadecimal digits"));
        }
        let key = (id, harness);
        if active {
            self.sessions.insert(key, now + Duration::from_secs(45));
        } else {
            self.sessions.remove(&key);
        }
        Ok(())
    }

    pub(super) fn expire(&mut self, now: Instant) {
        self.sessions.retain(|_, expires| *expires > now);
    }

    pub(super) fn labels(&mut self, now: Instant) -> Value {
        // A snapshot can arrive between lease sweeps.
        self.expire(now);
        Value::Array(
            self.sessions
                .keys()
                .map(|(id, harness)| Value::String(format!("{harness}-{}", &id[..8])))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn expiry_follows_each_terminals_last_heartbeat() -> Result<()> {
        let mut presence = Presence::default();
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let heartbeat = |digit: &str| json!({"id": digit.repeat(32), "active": true});
        presence.update(heartbeat("a"), start)?;
        presence.update(heartbeat("b"), start)?;
        presence.update(heartbeat("b"), at(12))?;
        assert_eq!(presence.labels(at(45)), json!(["omp-bbbbbbbb"]));
        assert_eq!(presence.labels(at(57)), json!([]));
        Ok(())
    }
}
