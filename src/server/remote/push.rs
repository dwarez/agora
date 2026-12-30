mod protocol;

use super::{App, Device, Remote, State};
use crate::{id, now, remote};
use protocol::{SigningKey, Subscription};
use reqwest::{Client, Request, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Config {
    signer: SigningKey,
    subscription: Option<Subscription>,
}

pub(super) struct Alerts {
    pub(super) config: Option<Config>,
    token: String,
    instance: String,
    last_test: i64,
    issue: Option<&'static str>,
}

impl Default for Alerts {
    fn default() -> Self {
        Self::new(None)
    }
}

impl Alerts {
    pub(super) fn new(config: Option<Config>) -> Self {
        Self {
            config,
            token: id(),
            instance: id(),
            last_test: 0,
            issue: None,
        }
    }

    fn enabled(&self) -> bool {
        self.config
            .as_ref()
            .is_some_and(|c| c.subscription.is_some())
    }

    pub(super) fn view(&self) -> Value {
        let mut view = json!({"enabled":self.enabled(),"token":self.token,"issue":self.issue});
        if let Some(config) = &self.config
            && config.subscription.is_none()
        {
            view["key"] = json!(config.signer.public().ok());
        }
        view
    }
}

impl Remote {
    pub(super) fn configure_push(
        &self,
        state: &mut State,
        device_id: &str,
        request: &Value,
    ) -> Result<Value, &'static str> {
        let device = state.devices.get_mut(device_id).unwrap();
        let alerts = &mut device.alerts;
        if device.grants.is_empty() || request["token"] != alerts.token {
            return Err("Refresh Remote and check this pairing.");
        }
        let next = match request["action"].as_str() {
            Some("setup") if alerts.config.is_none() => Some(Config {
                signer: SigningKey::generate().map_err(|_| "Could not prepare notifications.")?,
                subscription: None,
            }),
            Some("enable") if !alerts.enabled() => {
                let config = alerts.config.as_ref().ok_or("Get a setup code first.")?;
                let sub = &request["subscription"];
                if sub["applicationServerKey"]
                    != config.signer.public().map_err(|_| "Invalid setup code.")?
                {
                    return Err("Use the return code for this setup code.");
                }
                let subscription = Subscription::parse(sub).ok_or("Invalid return code or unsupported push service. Use Safari, Chrome or Firefox.")?;
                Some(Config {
                    signer: config.signer.clone(),
                    subscription: Some(subscription),
                })
            }
            Some("disable") => None,
            Some("test") if alerts.enabled() => {
                if now() - alerts.last_test < 10000 {
                    return Err("Wait ten seconds before testing again.");
                }
                self.outbox.enqueue(device, None, "test")?;
                device.alerts.token = id();
                device.alerts.last_test = now();
                device.alerts.issue = None;
                device.revision = id();
                return Ok(device.alerts.view());
            }
            _ => return Err("Refresh Remote and check notification settings."),
        };
        self.set_config(state, device_id, next)?;
        Ok(state.devices[device_id].alerts.view())
    }

    fn set_config(
        &self,
        state: &mut State,
        device_id: &str,
        next: Option<Config>,
    ) -> Result<(), &'static str> {
        let previous = std::mem::replace(
            &mut state.devices.get_mut(device_id).unwrap().alerts,
            Alerts::new(next),
        );
        let saved = self.save(state.deployment.as_ref().unwrap(), state.devices.values());
        let device = state.devices.get_mut(device_id).unwrap();
        if saved.is_err() {
            device.alerts = previous;
            return Err("Could not save notification settings on the computer.");
        }
        device.revision = id();
        Ok(())
    }
}

pub(super) struct Outbox {
    tx: mpsc::Sender<Job>,
    rx: Mutex<mpsc::Receiver<Job>>,
}

pub(super) struct Job {
    device: String,
    instance: String,
    link: Option<String>,
    event: &'static str,
    until: i64,
}

impl Job {
    fn request(&self, state: &mut State, remote: &Remote, client: &Client) -> Option<Request> {
        let deployment = state
            .deployment
            .as_ref()
            .filter(|d| d.enabled && state.update.is_none())?;
        let device = state.devices.get_mut(&self.device)?;
        let ttl = (self.until.min(device.expires.unwrap_or(i64::MAX)) - now()) / 1000;
        if self.instance != device.alerts.instance || ttl < 1 {
            return None;
        }
        let config = device.alerts.config.as_mut()?;
        let mut url = format!("https://huggingface.co/spaces/{}", deployment.space);
        if let Some(link) = &self.link {
            device.grants.iter().find(|grant| grant.link == *link)?;
            url.push_str("#session=");
            url.push_str(link);
        }
        let (request, refreshed) = config.subscription.as_mut()?.request(
            client,
            &config.signer,
            self.event,
            &url,
            ttl as u64,
        )?;
        if refreshed && remote.save(deployment, state.devices.values()).is_err() {
            tracing::warn!("Could not persist push authorization across restarts");
        }
        Some(request)
    }

    pub(super) async fn complete(&self, remote: &Remote, status: Option<StatusCode>) {
        let mut state = remote.state.lock().await;
        if state
            .devices
            .get(&self.device)
            .is_none_or(|d| d.alerts.instance != self.instance)
        {
            return;
        }
        let issue = match status {
            Some(code) if code.is_success() => None,
            Some(StatusCode::GONE | StatusCode::NOT_FOUND) => {
                let msg = remote
                    .set_config(&mut state, &self.device, None)
                    .err()
                    .unwrap_or("Subscription expired. Set up notifications again.");
                Some(msg)
            }
            _ => {
                Some("Push service unavailable or subscription rejected. Try a test notification.")
            }
        };
        let device = state.devices.get_mut(&self.device).unwrap();
        if device.alerts.issue != issue {
            device.alerts.issue = issue;
            device.revision = id();
        }
    }
}

impl Outbox {
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::channel(32);
        Self {
            tx,
            rx: Mutex::new(rx),
        }
    }

    fn enqueue(
        &self,
        device: &Device,
        link: Option<String>,
        event: &'static str,
    ) -> Result<(), &'static str> {
        self.tx
            .try_send(Job {
                device: device.key.id.clone(),
                instance: device.alerts.instance.clone(),
                link,
                event,
                until: now() + 120000,
            })
            .map_err(|_| "Notification queue full. Try again shortly.")
    }

    pub(super) fn notify(&self, state: &mut State, connection: &str, event: &'static str) {
        if !state.enabled() || state.update.is_some() {
            return;
        }
        for device in state
            .devices
            .values_mut()
            .filter(|d| d.active(now()) && d.alerts.enabled())
        {
            if let Some(grant) = device
                .grants
                .iter()
                .find(|g| g.session.session == connection)
                && let Err(error) = self.enqueue(device, Some(grant.link.clone()), event)
            {
                device.alerts.issue = Some(error);
                device.revision = id();
            }
        }
    }

    pub(super) async fn next(&self, remote: &Remote, client: &Client) -> (Job, Request) {
        loop {
            let job = self
                .rx
                .lock()
                .await
                .recv()
                .await
                .expect("outbox owns sender");
            let mut state = remote.state.lock().await;
            if let Some(request) = job.request(&mut state, remote, client) {
                return (job, request);
            }
        }
    }

    pub(super) async fn deliver(&self, app: &App) {
        let Ok(client) = remote::client() else { return };
        loop {
            let (job, request) = self.next(&app.remote, &client).await;
            let status = client.execute(request).await.ok().map(|r| r.status());
            job.complete(&app.remote, status).await;
        }
    }
}
