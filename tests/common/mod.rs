use anyhow::{Context, Result};
use serde_json::Value;
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    time::timeout,
};

pub const AGORA: &str = env!("CARGO_BIN_EXE_agora");

pub struct Server {
    process: Child,
    pub home: tempfile::TempDir,
    pub url: String,
    pub http: reqwest::Client,
    token: String,
}

impl Server {
    pub async fn start() -> Result<Self> {
        let home = tempfile::tempdir()?;
        let mut process = Command::new(AGORA)
            .args(["serve", "--port", "0", "--home"])
            .arg(home.path())
            .env_remove("AGORA_TOKEN")
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let mut log = BufReader::new(process.stderr.as_mut().unwrap()).lines();
        let banner = timeout(Duration::from_secs(5), log.next_line()).await??;
        let url = banner
            .as_deref()
            .and_then(|line| line.strip_prefix("Agora listening on "))
            .context("no Agora listening address")?
            .to_owned();
        let http = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(6))
            .build()?;
        let token = std::fs::read_to_string(home.path().join("owner.token"))?;
        Ok(Self {
            process,
            home,
            url,
            http,
            token,
        })
    }

    pub async fn owner(&self, op: &str, mut body: Value) -> Result<Value> {
        body["nonce"] = Value::String(agora::id());
        Ok(self
            .http
            .post(format!("{}/api/{op}", self.url))
            .bearer_auth(self.token.trim())
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn stop(mut self) -> Result<()> {
        self.process.kill().await?;
        self.home.close()?;
        Ok(())
    }
}
