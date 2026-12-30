use super::{App, Frame, Remote, State, actions, sessions};
use crate::{Actor, Error, Result, id, now, text};
use serde_json::{Value, json};
use tokio::{
    sync::oneshot,
    time::{self, Duration},
};

// The outbound relay takes one frame at a time. Hold only its outstanding read,
// never a transcript or a queue of requests for a future connection.
pub(super) struct Read {
    pub(super) device: String,
    session: String,
    id: String,
    request: Option<Value>,
    answering: bool,
    expected: Option<Value>,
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
            .filter(|d| d.active(now()))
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
        let mut request = device.key.open(frame)?;
        device.last_seen = now();
        if request["op"] == "push" {
            let response = match self.configure_push(&mut state, &frame.id, &request) {
                Ok(alerts) => json!({"alerts":alerts}),
                Err(error) => json!({"error":error}),
            };
            return state.devices.get(&frame.id)?.key.respond(frame, &response);
        }
        if request["op"] == "view"
            && let Some(link) = request["link"].as_str()
            && let Some(grant) = device.grants.iter().find(|g| g.history && g.link == link)
        {
            request["conversation"] = json!({"session":grant.session.session});
        }
        let mut conversation = None;
        let answering = request["op"] == "answer";
        let managing = request["op"] == "action";
        let query = if answering || managing {
            &request
        } else {
            &request["conversation"]
        };
        if (answering || managing || (request["op"] == "view" && !query.is_null()))
            && !device.grants.is_empty()
        {
            let session = text(query, "session", 64).ok()?;
            let grant = device.grant(session);
            let matches_question = answering
                && valid_answer(query)
                && grant
                    .as_ref()
                    .is_some_and(|g| g.question.as_deref() == query["id"].as_str());
            let can_ask = grant.is_some_and(|g| g.history && g.steer)
                && state
                    .activity
                    .get(session)
                    .is_some_and(|a| a.state == "waiting");
            if answering && !(can_ask && matches_question) {
                return state
                    .devices
                    .get(&frame.id)?
                    .key
                    .respond(frame, &json!({"error":"Question no longer available."}));
            }
            let action = if managing {
                let ready = state
                    .activity
                    .get(session)
                    .is_some_and(|a| actions::ready(a, &query["expected"]));
                let device = state.devices.get_mut(&frame.id)?;
                let action = device
                    .grant(session)
                    .filter(|_| ready)
                    .and_then(|g| actions::authorize(g, query));
                if action.is_none() {
                    return device.key.respond(frame, &json!({"result":"busy"}));
                }
                action
            } else {
                None
            };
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
                if can_ask {
                    args["questions"] = true.into();
                }
                if let Some(action) = action {
                    args["action"] = action;
                } else if answering {
                    state.devices.get_mut(&frame.id)?.grant(session)?.question = None;
                    args["answer"] = json!({"id":query["id"], "data":query["data"]});
                } else {
                    for key in ["before", "since"] {
                        if !query[key].is_null() {
                            args[key] = text(query, key, 128).ok()?.into();
                        }
                    }
                }
                let (reply, result) = oneshot::channel();
                state.read = Some(Read {
                    device: frame.id.clone(),
                    session: session.into(),
                    id,
                    request: Some(args),
                    answering,
                    expected: managing.then(|| query["expected"].clone()),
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
            if managing {
                let device = state.devices.get_mut(&frame.id)?;
                if !device.grant(session).is_some_and(|g| g.history && g.steer) {
                    return None;
                }
                return device.key.respond(frame, &page);
            }
            if answering {
                let result = if page == true {
                    json!({"ok":true})
                } else if page == false {
                    json!({"error":"Answer not accepted. Check the current question."})
                } else {
                    json!({"error":"Answer not confirmed. Check the conversation before trying again."})
                };
                return state.devices.get(&frame.id)?.key.respond(frame, &result);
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
        if let Some(mut page) = conversation
            && let Some(grant) = device.grant(page["session"].as_str()?)
            && grant.connected
            && grant.history
        {
            if !grant.steer
                || activity
                    .get(&grant.session.session)
                    .is_none_or(|a| a.state != "waiting")
            {
                page.as_object_mut()?.remove("question");
            }
            if activity
                .get(&grant.session.session)
                .is_none_or(|a| a.state != "working")
            {
                page.as_object_mut()?.remove("task");
            }
            if page["before"].is_null()
                && let Some(messages) = page.get_mut("messages").and_then(Value::as_array_mut)
                && messages.len() > 6
            {
                messages.drain(..messages.len() - 6);
                page["more"] = true.into();
            }
            grant.question = page["question"]["id"].as_str().map(str::to_owned);
            result["conversation"] = page;
        }
        super::markdown::render(&mut result);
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
                if read.answering
                    && state
                        .activity
                        .get(conn)
                        .is_none_or(|a| a.state != "waiting")
                {
                    return Err(Error::conflict("Question closed"));
                }
                if let Some(expected) = &read.expected
                    && (!state
                        .activity
                        .get(conn)
                        .is_some_and(|a| actions::ready(a, expected))
                        || !state.devices[&read.device]
                            .grants
                            .iter()
                            .any(|g| g.session.session == conn && g.steer && g.connected))
                {
                    return Err(Error::conflict("Session no longer idle"));
                }
                sessions::connection(app, actor, body).await?;
                if let Some(request) = state.read.as_mut().and_then(|r| r.request.take()) {
                    return Ok(json!({"ok":true,"request":request}));
                }
            } else if read.request.is_none() && body["id"] == read.id {
                let response = if read.expected.is_some() {
                    actions::response(&body["action"])?
                } else if read.answering {
                    body["answered"]
                        .as_bool()
                        .ok_or_else(|| Error::bad("Expected answer confirmation"))?
                        .into()
                } else {
                    validate(&body["page"])?;
                    let mut page = body["page"].clone();
                    if let Some(task) = body["task"].as_str()
                        && !task.is_empty()
                        && task.len() <= 192
                        && !task.chars().any(char::is_control)
                    {
                        page["task"] = task.into();
                    }
                    if !body["question"].is_null() {
                        validate_question(&body["question"])?;
                        page["question"] = body["question"].clone();
                    }
                    page
                };
                let read = state.read.as_mut().unwrap();
                let _ = read.reply.take().unwrap().send(response);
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

fn valid_answer(query: &Value) -> bool {
    text(query, "id", 128).is_ok()
        && query["data"].as_object().is_some_and(|data| {
            data.len() <= 24
                && data.iter().all(|(name, v)| {
                    !name.is_empty()
                        && name.len() <= 128
                        && (v.is_string()
                            || v.is_number()
                            || v.is_boolean()
                            || v.as_array().is_some_and(|values| {
                                values.len() <= 65 && values.iter().all(Value::is_string)
                            }))
                })
        })
        && serde_json::to_vec(&query["data"]).is_ok_and(|bytes| bytes.len() <= 12288)
}

fn validate_question(question: &Value) -> Result<()> {
    let invalid = || Error::bad("Invalid question");
    text(question, "id", 128)?;
    let fields = question["fields"].as_array().ok_or_else(invalid)?;
    if !(1..=24).contains(&fields.len())
        || serde_json::to_vec(question)?.len() > 24576
        || !question.as_object().is_some_and(|obj| {
            obj.keys()
                .all(|k| matches!(k.as_str(), "id" | "intro" | "fields"))
        })
        || !(question["intro"].is_null() || question["intro"].is_string())
    {
        return Err(invalid());
    }
    for field in fields {
        text(field, "name", 128)?;
        if !field["label"].is_string()
            || !matches!(
                field["type"].as_str(),
                Some(
                    "radio"
                        | "checkbox"
                        | "select"
                        | "multiple"
                        | "text"
                        | "textarea"
                        | "number"
                        | "boolean"
                )
            )
        {
            return Err(invalid());
        }
        for (key, value) in field.as_object().ok_or_else(invalid)? {
            let valid = match key.as_str() {
                "type" | "label" | "name" | "value" | "placeholder" => value.is_string(),
                "required" | "other" => value.is_boolean(),
                "options" => value.as_array().is_some_and(|items| {
                    items.len() <= 64
                        && items.iter().all(|item| {
                            item["label"].is_string()
                                && item["value"].is_string()
                                && item.as_object().is_some_and(|obj| {
                                    obj.iter().all(|(k, v)| match k.as_str() {
                                        "label" | "value" => v.is_string(),
                                        "disabled" | "selected" => v.is_boolean(),
                                        _ => false,
                                    })
                                })
                        })
                }),
                _ => false,
            };
            if !valid {
                return Err(invalid());
            }
        }
    }
    Ok(())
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
