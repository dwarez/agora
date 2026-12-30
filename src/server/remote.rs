mod channel;
mod history;
mod images;
mod markdown;
mod pump;
mod sessions;
mod store;
#[cfg(test)]
mod tests;

use super::{App, bearer};
use crate::{
    Error, Result, id, identity, now,
    remote::{self, Deployment},
    text,
};
use axum::{
    Json,
    extract::{Path as ApiPath, State as ApiState},
    http::HeaderMap,
};
use channel::{Frame, Key};
pub(super) use history::history;
pub(super) use pump::run;
use serde::Deserialize;
use serde_json::{Value, json};
pub(super) use sessions::activity;
use sessions::{Activity, Grant};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};
use tokio::sync::{Mutex, Notify};

const MAX_DEVICES: usize = 8;
const PAIR_MS: i64 = 5 * 60 * 1000;

pub(super) struct Remote {
    path: PathBuf,
    storage: store::Storage,
    state: Mutex<State>,
    changed: Notify,
    reading: Notify,
}

#[derive(Default)]
struct State {
    deployment: Option<Deployment>,
    connected: bool,
    issue: Option<&'static str>,
    invite: Option<(Key, i64)>,
    devices: HashMap<String, Device>,
    activity: HashMap<String, Activity>,
    read: Option<history::Read>,
    generation: u64,
    awake_until: i64,
}

struct Device {
    key: Key,
    name: String,
    check: String,
    expires: i64,
    last_seen: i64,
    grants: Vec<Grant>,
    revision: String,
}

impl Remote {
    pub fn new(home: &Path, owner_hash: &[u8; 32]) -> Self {
        let path = home.join("remote.json");
        let storage = store::Storage::new(owner_hash);
        let mut state = State::default();
        match fs::read(&path) {
            Ok(bytes) => {
                if storage.load(&bytes, &mut state).is_err() {
                    state.issue = Some("Cannot verify remote.json. Remote access is off.");
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(_) => state.issue = Some("Cannot read remote.json. Remote access is off."),
        }
        Self {
            path,
            storage,
            state: Mutex::new(state),
            changed: Notify::new(),
            reading: Notify::new(),
        }
    }

    fn save<'a>(
        &self,
        deployment: &Deployment,
        devices: impl Iterator<Item = &'a Device>,
    ) -> Result<()> {
        let persist = || -> anyhow::Result<()> {
            let mut file = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
            self.storage.write(&mut file, deployment, devices)?;
            file.as_file().sync_all()?;
            file.persist(&self.path)?;
            Ok(())
        };
        persist().map_err(|_| Error::bad("Cannot save Remote settings in the workspace"))
    }

    pub async fn sharing(&self, connection: &str) -> bool {
        self.state.lock().await.sharing(connection)
    }

    pub async fn sweep(&self) {
        let mut state = self.state.lock().await;
        state.expire();
        state.activity.retain(|_, a| a.updated > now() - 90000);
    }
}

impl State {
    fn enabled(&self) -> bool {
        self.deployment.as_ref().is_some_and(|d| d.enabled)
    }

    fn expire(&mut self) {
        let ts = now();
        self.devices.retain(|_, d| d.expires > ts);
        if self.invite.as_ref().is_some_and(|(_, until)| *until <= ts) {
            self.invite = None;
        }
    }

    fn pair(&mut self, frame: &Frame) -> Option<Value> {
        let (invite, _) = self.invite.as_ref().filter(|(k, _)| k.id == frame.id)?;
        let request = invite.open(frame)?;
        let name = text(&request, "name", 64).ok()?;
        let key = Key::decode(request["key"].as_str()?)?;
        if request["op"] != "pair"
            || name.chars().any(char::is_control)
            || key.id == invite.id
            || self.devices.contains_key(&key.id)
            || self.devices.len() >= MAX_DEVICES
        {
            return None;
        }
        let check = channel::check();
        let result = invite.respond(frame, &json!({"ok":true,"check":check}))?;
        self.invite = None;
        self.devices.insert(
            key.id.clone(),
            Device {
                key,
                name: name.into(),
                check,
                expires: now() + PAIR_MS,
                last_seen: now(),
                grants: Vec::new(),
                revision: id(),
            },
        );
        Some(result)
    }

    async fn status(&self, app: &App) -> Result<Value> {
        let deployment = self.deployment.as_ref();
        let sessions = if self.enabled() {
            sessions::live(app)
                .await?
                .into_iter()
                .filter_map(|mut session| {
                    session.history_available = self.activity.get(&session.session)?.history;
                    Some(session)
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let devices:Vec<_>=self.devices.values().map(|d| {
            let grants: Vec<_> = d.grants.iter().map(|g| {
                let mut value = json!(g);
                if let Some(folder) = &g.images.folder {
                    value["imageFolder"] = json!(folder.path);
                }
                value
            }).collect();
            json!({"id":d.key.id,"name":d.name,"pending":d.grants.is_empty(),"check":d.check,"expires":d.expires,"lastSeen":d.last_seen,"grants":grants})
        }).collect();
        Ok(
            json!({"enabled":self.enabled(),"connected":self.connected,"space":deployment.map(|d|&d.space),"sha":deployment.map(|d|&d.sha),"url":deployment.map(|d|format!("https://huggingface.co/spaces/{}",d.space)),"issue":self.issue,"devices":devices,"sessions":sessions,"inviteExpires":self.invite.as_ref().map(|i|i.1)}),
        )
    }

    async fn approve(&mut self, app: &App, body: &Value) -> Result<()> {
        #[derive(Deserialize)]
        struct Permission {
            session: String,
            steer: bool,
            #[serde(default)]
            history: bool,
            #[serde(rename = "imageFolder")]
            folder: Option<String>,
        }
        let hours = match body.get("hours") {
            None => 24,
            Some(value) => value
                .as_i64()
                .filter(|hours| matches!(hours, 1 | 24 | 168 | 720))
                .ok_or_else(|| Error::bad("Choose 1 hour, 24 hours, 7 days or 30 days"))?,
        };
        let permissions: Vec<Permission> = serde_json::from_value(body["grants"].clone())?;
        if !(1..=4).contains(&permissions.len()) {
            return Err(Error::bad("Choose one to four live sessions"));
        }
        let mut live = sessions::live(app).await?;
        let mut grants = Vec::new();
        for p in permissions {
            let index = live
                .iter()
                .position(|s| {
                    s.session == p.session
                        && self
                            .activity
                            .get(&s.session)
                            .is_some_and(|a| !p.history || a.history)
                })
                .ok_or_else(|| Error::conflict("Session changed. Review access again."))?;
            let mut grant = Grant::new(live.swap_remove(index), p.steer, p.history);
            grant.images.folder = p
                .folder
                .as_deref()
                .map(images::Folder::approve)
                .transpose()?;
            grants.push(grant);
        }
        let device_id = text(body, "id", 32)?;
        let device = self
            .devices
            .get_mut(device_id)
            .filter(|d| d.grants.is_empty() && d.expires > now())
            .ok_or_else(|| Error::conflict("Approval is no longer pending"))?;
        let pending_until = device.expires;
        device.grants = grants;
        device.expires = now() + hours * 3_600_000;
        if let Err(error) = app
            .remote
            .save(self.deployment.as_ref().unwrap(), self.devices.values())
        {
            let device = self.devices.get_mut(device_id).unwrap();
            device.grants.clear();
            device.expires = pending_until;
            return Err(error);
        }
        Ok(())
    }
}

pub(super) async fn control(
    ApiState(app): ApiState<App>,
    headers: HeaderMap,
    ApiPath(action): ApiPath<String>,
    Json(body): Json<Value>,
) -> Result<Json<Value>> {
    identity::authenticate(&app.pool, &app.owner_hash, bearer(&headers)?)
        .await?
        .require_owner()?;
    let remote = &app.remote;
    let mut state = remote.state.lock().await;
    state.expire();
    match action.as_str() {
        "status" => {
            if state.enabled() {
                if !state.awake() {
                    remote.changed.notify_one()
                }
                state.awake_until = now() + 45000;
            }
            return state.status(&app).await.map(Json);
        }
        "setup" => {
            let deployment = Deployment {
                space: text(&body, "space", 193)?.into(),
                sha: text(&body, "sha", 64)?.into(),
                enabled: true,
            };
            if state.deployment.as_ref().is_some_and(|d| {
                d.enabled
                    || d.space != deployment.space
                    || (d.sha != deployment.sha && body["previous"] != d.sha)
            }) || (state.deployment.is_none() && !body["previous"].is_null())
            {
                return Err(Error::conflict(
                    "Disable or remove the current Remote Space first",
                ));
            }
            let generation = state.generation;
            drop(state);
            let http =
                remote::client().map_err(|_| Error::bad("Cannot initialize HF connection"))?;
            deployment.verify(&http, true).await.map_err(|_| {
                Error::bad(
                    "Cannot verify the private Space, bundled release and service user's HF login",
                )
            })?;
            state = remote.state.lock().await;
            if generation != state.generation {
                return Err(Error::conflict("Remote settings changed"));
            }
            remote.save(&deployment, std::iter::empty())?;
            state.deployment = Some(deployment);
            state.issue = None;
            state.generation += 1;
            state.awake_until = now() + 45000;
            remote.changed.notify_one();
        }
        "disable" => {
            if let Some(deployment) = state.deployment.as_ref() {
                let mut disabled = deployment.clone();
                disabled.enabled = false;
                remote.save(&disabled, std::iter::empty())?;
                state.deployment = Some(disabled);
            }
            state.generation += 1;
            state.devices.clear();
            state.invite = None;
            state.issue = None;
            state.connected = false;
            remote.changed.notify_one();
            state.read = None;
        }
        "forget" => {
            if !state
                .deployment
                .as_ref()
                .is_some_and(|d| !d.enabled && d.space == body["space"] && d.sha == body["sha"])
            {
                return Err(Error::conflict("Remote settings changed"));
            }
            fs::remove_file(&remote.path)
                .map_err(|_| Error::bad("Cannot remove Remote settings"))?;
            state.deployment = None;
            state.generation += 1;
        }
        "cancel" => state.invite = None,
        "images" => {
            let device = text(&body, "id", 32)?;
            let session = text(&body, "session", 64)?;
            let folder = if body["imageFolder"].is_null() {
                None
            } else {
                Some(images::Folder::approve(text(&body, "imageFolder", 2048)?)?)
            };
            let grant = state
                .devices
                .get_mut(device)
                .and_then(|d| d.grant(session))
                .ok_or_else(|| Error::conflict("Session not shared with this browser"))?;
            let old = std::mem::replace(&mut grant.images.folder, folder);
            let saved = remote.save(state.deployment.as_ref().unwrap(), state.devices.values());
            let browser = state.devices.get_mut(device).unwrap();
            let grant = browser.grant(session).unwrap();
            if let Err(error) = saved {
                grant.images.folder = old;
                return Err(error);
            }
            grant.images.clear();
            browser.revision = id();
            state.cancel_read(device, session);
        }
        "history" => {
            let device = text(&body, "id", 32)?;
            let session = text(&body, "session", 64)?;
            let history = body["history"]
                .as_bool()
                .ok_or_else(|| Error::bad("Choose a conversation permission"))?;
            if history
                && (!state.activity.get(session).is_some_and(|a| a.history)
                    || !sessions::live(&app)
                        .await?
                        .iter()
                        .any(|s| s.session == session))
            {
                return Err(Error::conflict(
                    "Conversation unavailable. Check the linked omp session.",
                ));
            }
            let browser = state
                .devices
                .get_mut(device)
                .filter(|d| d.expires > now())
                .ok_or_else(|| Error::conflict("Browser access ended"))?;
            let grant = browser
                .grant(session)
                .ok_or_else(|| Error::conflict("Session not shared with this browser"))?;
            if grant.history != history {
                grant.history = history;
                let folder = grant.images.folder.take();
                let saved = remote.save(state.deployment.as_ref().unwrap(), state.devices.values());
                let browser = state.devices.get_mut(device).unwrap();
                let grant = browser.grant(session).unwrap();
                if let Err(error) = saved {
                    grant.history = !history;
                    grant.images.folder = folder;
                    return Err(error);
                }
                grant.clear_shared_content();
                browser.revision = id();
            }
            if !history {
                state.cancel_read(device, session);
            }
        }
        "revoke" => {
            let device = text(&body, "id", 32)?;
            if state
                .devices
                .get(device)
                .is_some_and(|d| !d.grants.is_empty())
            {
                remote.save(
                    state.deployment.as_ref().unwrap(),
                    state.devices.values().filter(|d| d.key.id != device),
                )?;
            }
            state.devices.remove(device);
            if state
                .read
                .as_ref()
                .is_some_and(|read| read.device == device)
            {
                state.read = None;
            }
        }
        _ if !state.connected || !state.enabled() => {
            return Err(Error::conflict("Wait for the private Space to connect"));
        }
        "invite" => {
            if state.devices.len() >= MAX_DEVICES
                || state.devices.values().any(|d| d.grants.is_empty())
            {
                return Err(Error::conflict(
                    "Review existing browsers before pairing another",
                ));
            }
            let (code, key) = Key::invite();
            let expires = now() + PAIR_MS;
            state.invite = Some((key, expires));
            return Ok(Json(json!({"code":code,"expires":expires})));
        }
        "approve" => state.approve(&app, &body).await?,
        _ => return Err(Error::missing("Unknown Remote operation")),
    }
    Ok(Json(json!({"ok":true})))
}
