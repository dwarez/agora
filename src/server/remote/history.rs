use super::{App, Frame, Remote, State, sessions};
use crate::{Actor, Error, Result, id, now, text};
use serde_json::{Value, json};
use tokio::{
    sync::oneshot,
    time::{self, Duration},
};

// The outbound relay takes one frame at a time. Hold only its outstanding read,
// never a transcript or a queue of requests for a future connection.
pub(super) struct Read {
    device: String,
    session: String,
    id: String,
    request: Option<Value>,
    reply: Option<oneshot::Sender<Value>>,
}

impl State {
    pub(super) fn cancel_read(&mut self, device: &str, session: &str) {
        if self
            .read
            .as_ref()
            .is_some_and(|r| r.session == session && r.device == device)
        {
            self.read = None;
        }
    }

    fn allowed(&self, device: &str, session: &str) -> bool {
        self.devices
            .get(device)
            .filter(|d| d.expires > now())
            .is_some_and(|d| {
                d.grants
                    .iter()
                    .any(|g| g.history && g.session.session == session)
            })
            && self.activity.get(session).is_some_and(|a| a.history)
    }
}

impl Remote {
    pub(super) async fn exchange(
        &self,
        app: &App,
        frame: &Frame,
        generation: u64,
    ) -> Option<Value> {
        let mut state = self.state.lock().await;
        if !state.awake() || state.generation != generation {
            return None;
        }
        state.expire();
        let Some(device) = state.devices.get_mut(&frame.id) else {
            return state.pair(frame);
        };
        let request = device.key.open(frame)?;
        device.last_seen = now();
        let mut conversation = None;
        let query = &request["conversation"];
        if request["op"] == "view" && !query.is_null() && !device.grants.is_empty() {
            let session = text(query, "session", 64).ok()?;
            let mut page = json!({"unavailable":true});
            if state.allowed(&frame.id, session)
                && sessions::live(app)
                    .await
                    .ok()?
                    .iter()
                    .any(|s| s.session == session)
            {
                let id = id();
                let mut args = json!({"id":id});
                for key in ["before", "since"] {
                    if !query[key].is_null() {
                        args[key] = text(query, key, 128).ok()?.into();
                    }
                }
                let (reply, result) = oneshot::channel();
                state.read = Some(Read {
                    device: frame.id.clone(),
                    session: session.into(),
                    id,
                    request: Some(args),
                    reply: Some(reply),
                });
                drop(state);
                self.reading.notify_waiters();
                let result = time::timeout(Duration::from_millis(1500), result).await;
                state = self.state.lock().await;
                state.expire();
                if state.generation != generation {
                    return None;
                }
                if state.read.take().is_some()
                    && state.allowed(&frame.id, session)
                    && let Ok(Ok(response)) = result
                {
                    page = response;
                }
            }
            page["session"] = session.into();
            if !query["before"].is_null() {
                page["before"] = query["before"].clone();
            }
            conversation = Some(page);
        }
        let State {
            devices, activity, ..
        } = &mut *state;
        let device = devices.get_mut(&frame.id)?;
        let mut result = match device.request(app, activity, &request).await {
            Ok(v) => v,
            Err(e) if e.0.is_client_error() => {
                json!({"error":"Not sent. Refresh the session and check its permissions."})
            }
            Err(_) => return None,
        };
        if let Some(page) = conversation
            && let Some(grant) = device.grant(page["session"].as_str()?)
            && grant.connected
            && grant.history
        {
            result["conversation"] = page;
        }
        device.key.respond(frame, &result)
    }
}

pub(in crate::server) async fn history(app: &App, actor: &Actor, body: &Value) -> Result<Value> {
    let remote = &app.remote;
    let deadline = time::Instant::now() + Duration::from_secs(20);
    let conn = sessions::connection(app, actor, body).await?;
    loop {
        let notified = remote.reading.notified();
        let mut state = remote.state.lock().await;
        if let Some(read) = state
            .read
            .as_ref()
            .filter(|r| r.session == conn && r.reply.as_ref().is_some_and(|tx| !tx.is_closed()))
        {
            if !state.allowed(&read.device, conn) {
                return Err(Error::conflict("History grant expired"));
            }
            if body["wait"] == true {
                sessions::connection(app, actor, body).await?;
                if let Some(request) = state.read.as_mut().and_then(|r| r.request.take()) {
                    return Ok(json!({"ok":true,"request":request}));
                }
            } else if read.request.is_none() && body["id"] == read.id {
                validate(&body["page"])?;
                let read = state.read.as_mut().unwrap();
                let _ = read.reply.take().unwrap().send(body["page"].clone());
                return Ok(json!({"ok":true}));
            }
        }
        if body["wait"] != true {
            return Err(Error::conflict("No matching history request"));
        }
        drop(state);
        if time::timeout_at(deadline, notified).await.is_err() {
            return Ok(json!({"ok":true}));
        }
    }
}

fn validate(page: &Value) -> Result<()> {
    let invalid = || Error::bad("Invalid conversation page");
    let count = page.as_object().ok_or_else(invalid)?.len();
    if count == 1
        && ["unchanged", "reset", "unavailable"]
            .iter()
            .any(|k| page[*k] == true)
    {
        return Ok(());
    }
    let messages = page["messages"].as_array().ok_or_else(invalid)?;
    text(page, "revision", 128)?;
    if count != 3
        || !page["more"].is_boolean()
        || messages.len() > 24
        || serde_json::to_vec(messages)?.len() > 65536
    {
        return Err(invalid());
    }
    for message in messages {
        text(message, "id", 128)?;
        let fields = message.as_object().ok_or_else(invalid)?;
        if !matches!(message["role"].as_str(), Some("assistant" | "user"))
            || message["at"]
                .as_u64()
                .is_none_or(|at| at > 8_640_000_000_000_000)
            || !message["text"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && s.len() <= 16384)
            || !(fields.len() == 4 || (fields.len() == 5 && message["clipped"].is_boolean()))
        {
            return Err(invalid());
        }
    }
    Ok(())
}
