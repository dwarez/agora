use std::{env, fs, path::Path, process::Command, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use reqwest::{Url, redirect::Policy};
use serde_json::Value;

pub(crate) struct Client {
    http: reqwest::Client,
    base: Url,
    token: Option<String>,
}

fn endpoint(input: &str) -> Result<Url> {
    let mut url = Url::parse(input).context("invalid AGORA_URL")?;
    ensure!(
        url.scheme() == "http"
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
            && url.username().is_empty()
            && url.password().is_none()
            && url.path() == "/"
            && url.query().is_none()
            && url.fragment().is_none(),
        "AGORA_URL must be a local origin such as http://127.0.0.1:4747"
    );
    url.set_host(Some("127.0.0.1"))?;
    Ok(url)
}

impl Client {
    pub(crate) fn new(url: &str) -> Result<Self> {
        Ok(Self {
            base: endpoint(url)?,
            http: reqwest::Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .timeout(Duration::from_secs(10))
                .build()?,
            token: None,
        })
    }

    pub(crate) fn authenticate(self, home: Option<&Path>) -> Result<Self> {
        let token = match env::var("AGORA_TOKEN") {
            Ok(value) => value,
            Err(env::VarError::NotPresent) => {
                let file = home
                    .context("set AGORA_TOKEN to the enrolled agent's token")?
                    .join("owner.token");
                fs::read_to_string(&file).with_context(|| {
                    format!(
                        "cannot read {}; run `agora serve` first or set AGORA_TOKEN",
                        file.display()
                    )
                })?
            }
            Err(_) => bail!("AGORA_TOKEN must be valid UTF-8"),
        };
        self.with_token(&token)
    }

    pub(super) fn origin(&self) -> &str {
        self.base.as_str()
    }

    pub(super) fn with_token(mut self, token: &str) -> Result<Self> {
        let token = token.trim();
        ensure!(
            !token.is_empty()
                && token
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-._~".contains(&c)),
            "empty or invalid credential; check AGORA_TOKEN or owner.token"
        );
        self.token = Some(token.to_owned());
        Ok(self)
    }

    pub(super) async fn health(&self) -> Result<Value> {
        let result: Value = self
            .http
            .get(self.base.join("health")?)
            .send()
            .await
            .context("cannot reach Agora; run `agora serve` or check AGORA_URL")?
            .error_for_status()?
            .json()
            .await
            .context("not an Agora health response")?;
        ensure!(
            result["status"] == "ok" && result["version"].is_string(),
            "not an Agora health response"
        );
        Ok(result)
    }

    pub(super) async fn open(&self) -> Result<()> {
        self.health().await?;
        let mut url = self.base.clone();
        let token = self
            .token
            .as_deref()
            .context("missing dashboard credential")?;
        url.set_fragment(Some(&format!("token={token}")));
        let mut browser = if cfg!(target_os = "macos") {
            Command::new("open")
        } else if cfg!(windows) {
            let mut cmd = Command::new("rundll32.exe");
            cmd.arg("url.dll,FileProtocolHandler");
            cmd
        } else {
            Command::new("xdg-open")
        };
        let output = browser
            .env_remove("AGORA_TOKEN")
            .arg(url.as_str())
            .output()
            .context("could not start the default browser")?;
        ensure!(
            output.status.success(),
            "could not open the dashboard; check your default browser"
        );
        Ok(())
    }

    pub(super) async fn remote(&self, action: &str, body: Value) -> Result<Value> {
        ensure!(
            matches!(
                action,
                "setup" | "prepare-update" | "status" | "disable" | "forget"
            ),
            "unknown Remote operation"
        );
        let token = self.token.as_deref().context("missing owner credential")?;
        let mut request = self
            .http
            .post(self.base.join(&format!("remote/{action}"))?)
            .bearer_auth(token)
            .json(&body);
        if action == "setup" {
            // The local service checks the uploaded files against its embedded release.
            request = request.timeout(Duration::from_secs(90));
        }
        let response = request
            .send()
            .await
            .context("cannot reach Agora; check `agora remote status` before retrying")?;
        let status = response.status();
        let result: Value = response
            .json()
            .await
            .context("invalid Remote response; check the local service version")?;
        if !status.is_success() {
            let error = result["error"].as_str().unwrap_or("request rejected");
            bail!("remote {action} ({status}): {error}");
        }
        ensure!(
            action == "status" || result["ok"] == true,
            "Agora did not confirm remote {action}; check `agora remote status`"
        );
        Ok(result)
    }

    pub(crate) async fn request(&self, op: &str, mut body: Value) -> Result<Value> {
        ensure!(
            !op.is_empty()
                && op
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "expected an API operation name, e.g. create_thread"
        );
        let fields = body.as_object_mut().context("expected a JSON object")?;
        if !agora::readonly(op) && !matches!(op, "heartbeat" | "disconnect") {
            fields
                .entry("nonce")
                .or_insert_with(|| Value::String(agora::id()));
        }
        let token = self.token.as_deref().context("missing API credential")?;
        let retry = || match (op, body["nonce"].as_str()) {
            ("enroll", _) => {
                "check `agora snapshot` before enrolling again; credentials are shown only once"
                    .to_owned()
            }
            ("register", _) => "check the agent lease before registering again".to_owned(),
            (_, Some(id)) => format!("outcome unknown; for an exact retry use nonce {id:?}"),
            _ => "run `agora serve` or check AGORA_URL".to_owned(),
        };
        let mut request = self
            .http
            .post(self.base.join(&format!("api/{op}"))?)
            .bearer_auth(token)
            .json(&body);
        if op == "inbox"
            && let Some(seconds) = body["wait_seconds"].as_u64().filter(|s| *s <= 300)
        {
            request = request.timeout(Duration::from_secs(seconds + 10));
        }
        let response = request
            .send()
            .await
            .with_context(|| format!("cannot reach Agora; {}", retry()))?;
        let status = response.status();
        let result: Value = response
            .json()
            .await
            .with_context(|| format!("{op}: invalid response ({status}); {}", retry()))?;
        if !status.is_success() {
            let error = result["error"].as_str().unwrap_or("request rejected");
            bail!("{op} ({status}): {error}");
        }
        if let Some(scope) = body.get("scope") {
            ensure!(
                result["scope"] == *scope,
                "Upgrade the Agora service for scoped retrieval"
            );
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_endpoint_is_pinned_to_loopback() {
        assert_eq!(
            endpoint("http://localhost:8765").unwrap().as_str(),
            "http://127.0.0.1:8765/"
        );
        for url in [
            "http://127.0.0.1@example.org/",
            "http://localhost.example.org/",
            "http://127.0.0.1:4747/other",
            "http://127.0.0.1/?redirect=https://example.org",
            "http://10.0.0.1:4747/",
        ] {
            assert!(endpoint(url).is_err(), "{url}");
        }
    }
}
