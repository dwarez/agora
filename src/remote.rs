use anyhow::{Context, Result, ensure};
use reqwest::{Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf, time::Duration};

const HUB: &str = "https://huggingface.co";

pub fn bundle() -> [(&'static str, &'static [u8]); 8] {
    [
        ("Dockerfile", include_bytes!("../remote/Dockerfile")),
        ("server.mjs", include_bytes!("../remote/server.mjs")),
        ("app.js", include_bytes!("../remote/app.js")),
        ("index.html", include_bytes!("../remote/index.html")),
        ("style.css", include_bytes!("../remote/style.css")),
        ("agora.svg", include_bytes!("../web/public/agora.svg")),
        (
            "departure-mono.woff2",
            include_bytes!("../web/src/assets/departure-mono.woff2"),
        ),
        (
            "DepartureMono-LICENSE.txt",
            include_bytes!("../web/public/DepartureMono-LICENSE.txt"),
        ),
    ]
}

pub fn token() -> Result<String> {
    ensure!(
        !env::var("HF_HUB_OFFLINE").is_ok_and(|v| matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "yes" | "true"
        )),
        "HF offline mode is enabled"
    );
    if let Ok(value) = env::var("HF_TOKEN")
        && !value.trim().is_empty()
    {
        return Ok(value.trim().to_owned());
    }
    let configured = |key| {
        env::var_os(key)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let path = configured("HF_TOKEN_PATH")
        .or_else(|| configured("HF_HOME").map(|p| p.join("token")))
        .or_else(|| {
            configured("XDG_CACHE_HOME")
                .or_else(|| env::home_dir().map(|p| p.join(".cache")))
                .map(|p| p.join("huggingface/token"))
        })
        .context("No HF login directory")?;
    Ok(fs::read_to_string(path)
        .context("Run hf auth login for this user")?
        .trim()
        .to_owned())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Deployment {
    pub space: String,
    pub sha: String,
    pub enabled: bool,
}

pub(crate) struct Endpoint {
    pub host: String,
    pub bearer: String,
}

pub(crate) fn client() -> Result<Client> {
    Ok(Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(22))
        .build()?)
}

impl Deployment {
    pub fn valid(&self) -> bool {
        let component = |s: &str| {
            !s.is_empty()
                && s.len() <= 96
                && !s.starts_with(['.', '-'])
                && !s.ends_with(['.', '-'])
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        };
        self.space
            .split_once('/')
            .is_some_and(|(user, name)| component(user) && component(name))
            && matches!(self.sha.len(), 40 | 64)
            && self.sha.bytes().all(|c| c.is_ascii_hexdigit())
    }

    pub async fn verify(&self, http: &Client, check_files: bool) -> Result<Endpoint> {
        ensure!(self.valid(), "Invalid Space revision");
        let login = token()?;
        let api = format!("{HUB}/api/spaces/{}", self.space);
        let get = |url: &str| {
            http.get(url)
                .bearer_auth(&login)
                .timeout(Duration::from_secs(8))
        };
        let info: Value = get(&api).send().await?.error_for_status()?.json().await?;
        let runtime = &info["runtime"];
        ensure!(
            info["id"] == self.space
                && info["visibility"] == "private"
                && info["private"] == true
                && info["sdk"] == "docker"
                && info["sha"] == self.sha
                && runtime["devMode"] != true
                && runtime["hardware"]["requested"] == "cpu-basic",
            "Space privacy, hardware or revision changed"
        );
        let host = info["host"].as_str().context("No Space host")?;
        let subdomain = info["subdomain"].as_str().context("No Space domain")?;
        ensure!(
            !subdomain.is_empty()
                && subdomain
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && host == format!("https://{subdomain}.hf.space"),
            "Unexpected Space domain"
        );
        if runtime["stage"] == "RUNNING" {
            ensure!(
                runtime["sha"] == self.sha && runtime["hardware"]["current"] == "cpu-basic",
                "Unexpected running revision"
            );
        } else {
            ensure!(
                check_files || runtime["stage"] == "SLEEPING",
                "Space unavailable"
            );
        }
        if check_files {
            let me: Value = get("https://huggingface.co/api/whoami-v2")
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            ensure!(
                me["name"] == self.space.split_once('/').unwrap().0,
                "Expected your own personal Space"
            );
            let files: Vec<Value> = get(&format!("{api}/tree/{}", self.sha))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            let assets = bundle();
            ensure!(
                files.len() == assets.len() + 2
                    && ["README.md", ".gitattributes"]
                        .iter()
                        .all(|name| files.iter().any(|f| f["path"] == *name)),
                "Unexpected files in remote app"
            );
            for (name, data) in assets {
                let file = files
                    .iter()
                    .find(|f| f["path"] == name)
                    .context("Missing remote asset")?;
                if let Some(oid) = file["lfs"]["oid"].as_str() {
                    ensure!(oid == format!("{:x}", Sha256::digest(data)), "Wrong asset");
                } else {
                    let url = format!("{HUB}/spaces/{}/resolve/{}/{name}", self.space, self.sha);
                    let response = get(&url).send().await?.error_for_status()?;
                    ensure!(
                        response.status().is_success() && response.bytes().await?.as_ref() == data,
                        "Wrong remote app"
                    );
                }
            }
        }
        let auth: Value = get(&format!("{api}/jwt"))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(Endpoint {
            host: host.to_owned(),
            bearer: auth["token"]
                .as_str()
                .context("No scoped Space credential")?
                .to_owned(),
        })
    }
}
