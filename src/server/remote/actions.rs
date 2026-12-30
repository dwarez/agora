use super::sessions::{Activity, Grant};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    model: String,
    serial: u32,
    status: Option<String>,
}

fn model(value: &str) -> bool {
    value.len() <= 256
        && !value.chars().any(char::is_control)
        && value
            .split_once('/')
            .is_some_and(|(provider, id)| !provider.is_empty() && !id.is_empty())
}

impl Snapshot {
    pub fn busy(&self) -> bool {
        matches!(self.status.as_deref(), Some("switching" | "compacting"))
    }

    pub fn validate(&self) -> Result<()> {
        if !model(&self.model)
            || !matches!(
                self.status.as_deref(),
                None | Some("switching" | "compacting" | "switched" | "compacted" | "failed")
            )
        {
            return Err(Error::bad("Invalid session controls"));
        }
        Ok(())
    }
}

pub(super) fn ready(activity: &Activity, expected: &Value) -> bool {
    matches!(activity.state.as_str(), "idle" | "finished")
        && activity.history
        && activity
            .actions
            .as_ref()
            .is_some_and(|s| !s.busy() && expected == s.model.as_str())
}

pub(super) fn authorize(grant: &mut Grant, request: &Value) -> Option<Value> {
    if !(grant.connected && grant.steer && grant.history) {
        return None;
    }
    let mut action = json!({"kind":request["kind"],"expected":request["expected"]});
    match request["kind"].as_str()? {
        "models" => {
            let offset = request["offset"]
                .as_u64()
                .filter(|n| *n <= u32::MAX as u64)?;
            action["offset"] = offset.into();
            return Some(action);
        }
        "switch" => {
            let target = request["model"].as_str()?;
            if !model(target) || request["expected"] == target {
                return None;
            }
            action["model"] = target.into();
        }
        "compact" => (),
        _ => return None,
    }
    grant.take_ticket(request).then_some(action)
}

pub(super) fn response(value: &Value) -> Result<Value> {
    let invalid = || Error::bad("Invalid session action response");
    match value["result"].as_str() {
        Some("models") => {
            let models = value["models"].as_array().ok_or_else(invalid)?;
            let more = value["more"].as_bool().ok_or_else(invalid)?;
            if models.len() > 128
                || (more && models.len() != 128)
                || !models.iter().all(|v| v.as_str().is_some_and(model))
            {
                return Err(invalid());
            }
            Ok(json!({"result":"models","models":models,"more":more}))
        }
        Some(result @ ("started" | "busy" | "unavailable")) => Ok(json!({"result":result})),
        _ => Err(invalid()),
    }
}
