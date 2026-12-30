use super::{App, Frame, State};
use crate::{
    now,
    remote::{self, Deployment, Endpoint},
};
use anyhow::{Result, ensure};
use reqwest::{Client, StatusCode};
use serde_json::json;
use tokio::time::{self, Duration, Instant};

impl State {
    pub(super) fn awake(&self) -> bool {
        self.enabled()
            && (self.awake_until > now() || self.invite.is_some() || !self.devices.is_empty())
    }
}

impl Endpoint {
    pub(super) async fn poll(&self, http: &Client, app: &App, generation: u64) -> Result<()> {
        let response = http
            .post(format!("{}/v1/next", self.host))
            .bearer_auth(&self.bearer)
            .json(&json!({}))
            .send()
            .await?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(());
        }
        ensure!(
            response.status() == StatusCode::OK,
            "Private Space unreachable"
        );
        let frame: Frame = response.json().await?;
        let result = {
            let mut state = app.remote.state.lock().await;
            if !state.awake() || state.generation != generation {
                return Ok(());
            }
            state
                .exchange(app, &frame)
                .await
                .unwrap_or_else(|| json!({"ticket":frame.ticket,"denied":true}))
        };
        let status = http
            .post(format!("{}/v1/return", self.host))
            .bearer_auth(&self.bearer)
            .json(&result)
            .send()
            .await?
            .status();
        ensure!(
            matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_FOUND),
            "Unexpected relay response"
        );
        Ok(())
    }
}

async fn listen(
    app: &App,
    deployment: Deployment,
    generation: u64,
    verify_files: bool,
) -> Result<()> {
    let http = remote::client()?;
    if verify_files {
        deployment.verify(&http, true).await?;
    }
    let mut endpoint = deployment.verify(&http, false).await?;
    let mut refresh = Instant::now() + Duration::from_secs(45);
    let ready = http
        .get(format!("{}/health", endpoint.host))
        .bearer_auth(&endpoint.bearer)
        .send()
        .await?
        .error_for_status()?
        .json::<serde_json::Value>()
        .await?;
    ensure!(ready["version"] == 1, "Unknown Remote app");
    loop {
        if Instant::now() >= refresh {
            endpoint = deployment.verify(&http, false).await?;
            refresh = Instant::now() + Duration::from_secs(45);
        }
        {
            let mut state = app.remote.state.lock().await;
            if state.generation != generation || !state.awake() {
                return Ok(());
            }
            state.connected = true;
            state.issue = None;
        }
        endpoint.poll(&http, app, generation).await?;
    }
}

pub(in crate::server) async fn run(app: App) {
    let remote = &app.remote;
    let mut delay = 1;
    let mut verified = None;
    loop {
        let (deployment, generation) = {
            let mut state = remote.state.lock().await;
            state.connected = false;
            if !state.awake() {
                drop(state);
                remote.changed.notified().await;
                continue;
            }
            (state.deployment.clone().unwrap(), state.generation)
        };
        let started = Instant::now();
        let result = tokio::select! {
            biased;
            _=remote.changed.notified()=>continue,
            result=listen(&app,deployment,generation,verified!=Some(generation))=>result,
        };
        let mut state = remote.state.lock().await;
        if state.generation != generation {
            continue;
        }
        if state.connected {
            verified = Some(generation);
        }
        state.connected = false;
        if result.is_ok() || started.elapsed() > Duration::from_secs(60) {
            delay = 1;
        }
        if result.is_err() {
            state.issue = Some(
                "Remote paused. Check the Space build, private visibility, pinned release and HF login. Reconnecting…",
            );
            drop(state);
            tokio::select! {
                _=time::sleep(Duration::from_secs(delay))=>delay=(delay*2).min(30),
                _=remote.changed.notified()=>delay=1,
            }
        }
    }
}
