use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    process::{Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::redirect::Policy;
use serde_json::{Value, json};

use super::Client;

const HUB: &str = "https://huggingface.co";

#[derive(clap::Subcommand)]
pub(super) enum Remote {
    /// Create a private personal Docker Space, or re-enable the pinned Space
    Setup {
        /// New Space name, without a namespace (default: agora-remote)
        #[arg(long)]
        name: Option<String>,
    },
    /// Update the private Space in place and verify its bundled app
    Update,
    /// Show local connection, device and session status without contacting HF
    Status,
    /// Stop Remote locally and keep the Space for re-enabling or removal
    Disable,
    /// Disable Remote and permanently delete its verified Space after confirmation
    Remove,
}

impl Remote {
    pub(super) async fn run(self, client: &Client) -> Result<()> {
        match self {
            Self::Status => {
                let status = client.remote("status", json!({})).await?;
                println!("{}", serde_json::to_string_pretty(&status)?);
            }
            Self::Disable => {
                client.remote("disable", json!({})).await?;
                println!(
                    "Remote disabled. No Space deleted. Use `agora remote remove` to delete it."
                );
            }
            Self::Setup { name } => setup(client, name.as_deref()).await?,
            Self::Update => update(client).await?,
            Self::Remove => remove(client).await?,
        }
        Ok(())
    }
}

#[derive(PartialEq, serde::Serialize)]
struct Pin {
    space: String,
    sha: String,
}

#[derive(PartialEq)]
struct State {
    enabled: bool,
    pin: Option<Pin>,
}

impl State {
    async fn load(client: &Client) -> Result<Self> {
        let mut status = client.remote("status", json!({})).await?;
        let status = status.as_object_mut().context("Invalid Remote status")?;
        let enabled = status
            .get("enabled")
            .and_then(Value::as_bool)
            .context("Invalid Remote status")?;
        let pin = match (status.remove("space"), status.remove("sha")) {
            (Some(Value::Null), Some(Value::Null)) if !enabled => None,
            (Some(Value::String(space)), Some(Value::String(sha)))
                if space
                    .split_once('/')
                    .is_some_and(|(owner, name)| valid_part(owner) && valid_part(name))
                    && valid_sha(&sha) =>
            {
                Some(Pin { space, sha })
            }
            _ => bail!("Invalid saved Remote identity; refusing to change any Space"),
        };
        Ok(Self { enabled, pin })
    }
}

fn valid_part(part: &str) -> bool {
    (1..=96).contains(&part.len())
        && !part.starts_with(['-', '.'])
        && !part.ends_with(['-', '.'])
        && !part.contains("--")
        && !part.contains("..")
        && !part.ends_with(".git")
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn valid_sha(sha: &str) -> bool {
    matches!(sha.len(), 40 | 64) && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

fn confirm(question: &str, expected: &str) -> Result<()> {
    print!("{question} Type {expected} to continue: ");
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    ensure!(answer.trim() == expected, "Cancelled.");
    Ok(())
}

async fn setup(client: &Client, name: Option<&str>) -> Result<()> {
    ensure!(
        name.is_none_or(valid_part),
        "Use a single HF Space name without a namespace"
    );
    let state = State::load(client).await?;
    ensure!(
        !state.enabled,
        "Remote is already enabled. Run `agora remote status`."
    );
    let hub = Hub::login().await?;
    let new_id;
    let id = if let Some(pin) = &state.pin {
        let saved_name = hub.check_owner(&pin.space)?;
        ensure!(
            name.is_none_or(|name| name == saved_name),
            "Remote is pinned to {}. Remove it before choosing another name.",
            pin.space
        );
        println!(
            "Re-enable pinned release {} without uploading files.",
            pin.sha
        );
        &pin.space
    } else {
        new_id = format!("{}/{}", hub.owner, name.unwrap_or("agora-remote"));
        println!("Create a new Space and upload only the embedded Remote app, not your workspace.");
        &new_id
    };
    println!("Personal private Hugging Face Docker Space: {HUB}/spaces/{id}");
    println!("CPU Basic costs $0/hour and can sleep. Docker creation requires paid HF PRO.");
    println!("PRO is currently $9/month. Check {HUB}/pricing. Agora won't subscribe you.");
    println!("HF sees traffic metadata. Collaborators can reach a private Space.");
    println!("The Space serves the app. Malicious code could read or act as a paired browser.");
    println!(
        "Shared replies may contain secrets. Steering can use tools, files and paid services."
    );
    println!("Keep this computer awake. `agora serve` needs access to the same HF login:");
    println!("use `hf auth login` as the service user, or set HF_TOKEN for the service too.");
    confirm("Enable Remote?", "yes")?;
    ensure!(
        State::load(client).await? == state,
        "Remote configuration changed; start again"
    );
    let uploaded;
    let sha = if let Some(pin) = &state.pin {
        hub.verify_pin(pin).await?;
        &pin.sha
    } else {
        uploaded = hub.create(id).await.with_context(|| {
            format!("Check {HUB}/spaces/{id} for a partial setup. Agora will not overwrite or automatically delete it.")
        })?;
        &uploaded
    };
    client
        .remote("setup", json!({ "space": id, "sha": sha }))
        .await
        .with_context(|| {
            format!(
                "Space {id} remains on HF. Check `agora remote status` and the service's HF login."
            )
        })?;
    println!("Remote enabled for {id} at {sha}.");
    println!(
        "Run `agora open` to pair locally. Building or waking the Space can take a few minutes."
    );
    Ok(())
}

async fn update(client: &Client) -> Result<()> {
    let state = State::load(client).await?;
    let pin = state
        .pin
        .as_ref()
        .context("Run `agora remote setup` first")?;
    let hub = Hub::login().await?;
    hub.check_owner(&pin.space)?;
    let info = hub.space(&pin.space).await?;
    let current = info["sha"].as_str().unwrap();
    println!("Private Space: {HUB}/spaces/{}", pin.space);
    println!(
        "Remote will resume after verification. Approved browsers keep their access and expiry."
    );
    if current == pin.sha {
        println!("Upload the bundled Remote app only, based on {current}.");
        confirm("Update Remote?", "yes")?;
    } else {
        println!(
            "The Space changed from {} to {current}. No files will be uploaded.",
            pin.sha
        );
        println!(
            "Only continue if you recognize this update. The service will check every bundled file."
        );
        confirm("Verify and enable this revision?", current)?;
    }
    ensure!(
        State::load(client).await? == state,
        "Remote settings changed"
    );
    let mut setup = json!({"space":pin.space,"previous":pin.sha});
    if state.enabled {
        let paused = client.remote("prepare-update", json!(pin)).await?;
        setup["update"] = paused["update"]
            .as_str()
            .context("Remote did not pause for update")?
            .into();
    }
    let sha = if current == pin.sha {
        hub.update(pin).await?
    } else {
        current.to_owned()
    };
    println!("Checking {sha} against the running service.");
    setup["sha"] = sha.into();
    client.remote("setup",setup).await
        .context("Check the service version and HF build, then retry `agora remote update` to verify the upload")?;
    println!("Remote enabled. Refresh the Space in the same browser.");
    Ok(())
}

async fn remove(client: &Client) -> Result<()> {
    let state = State::load(client).await?;
    let pin = state
        .pin
        .as_ref()
        .context("No saved Remote Space to remove")?;
    let hub = Hub::login().await?;
    hub.check_owner(&pin.space)?;
    println!(
        "Disable Remote and permanently delete {HUB}/spaces/{} and its entire history.",
        pin.space
    );
    println!("Pinned release: {}. This cannot be undone.", pin.sha);
    confirm("Delete this private Space?", &pin.space)?;
    let mut current = State::load(client).await?;
    if state.enabled {
        ensure!(
            current == state,
            "Remote configuration changed; start again"
        );
        client.remote("disable", json!({})).await?;
        println!("Remote disabled.");
        current = State::load(client).await?;
    }
    ensure!(
        !current.enabled && current.pin == state.pin,
        "Remote configuration changed; refusing to delete the Space"
    );
    hub.verify_pin(pin).await?;
    hub.run(hf().args([
        "repos",
        "delete",
        &pin.space,
        "--type",
        "space",
        "--yes",
        "--no-missing-ok",
    ]))
    .context("Could not confirm deletion. Check HF before retrying; the local pin was retained.")?;
    client.remote("forget", json!(pin)).await.context(
        "HF deleted the Space but local cleanup was not confirmed. Check `agora remote status`.",
    )?;
    println!("Deleted {} and removed its local pin.", pin.space);
    Ok(())
}

fn hf() -> Command {
    let mut cmd = Command::new("hf");
    cmd.env("HF_ENDPOINT", HUB)
        .env_remove("HUGGINGFACE_CO_STAGING")
        .env_remove("HF_DEBUG")
        .env("HF_HUB_DISABLE_TELEMETRY", "1");
    cmd
}

struct Hub {
    http: reqwest::Client,
    token: String,
    owner: String,
}

impl Hub {
    async fn login() -> Result<Self> {
        ensure!(
            io::stdin().is_terminal() && io::stdout().is_terminal(),
            "Use an interactive owner terminal to confirm this operation"
        );
        ensure!(
            !env::var_os("HF_HUB_OFFLINE").is_some_and(|value| matches!(
                value.to_string_lossy().trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )),
            "Hugging Face offline mode is enabled"
        );
        let token = match agora::remote::token() {
            Ok(token) => token,
            Err(_) => {
                println!("No usable HF login. Setup and removal need Space write access.");
                confirm(
                    "Run `hf auth login` and save your personal login here?",
                    "yes",
                )?;
                let status = hf()
                    .args(["auth", "login", "--no-add-to-git-credential"])
                    .status()
                    .context("Install the current Hugging Face CLI (`hf`)")?;
                ensure!(status.success(), "HF login failed");
                agora::remote::token()?
            }
        };
        let http = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(20))
            .build()?;
        let user: Value = http
            .get(format!("{HUB}/api/whoami-v2"))
            .bearer_auth(&token)
            .send()
            .await?
            .error_for_status()
            .context("Check HF_TOKEN or run `hf auth login --force` with your personal account")?
            .json()
            .await?;
        let owner = user["name"]
            .as_str()
            .filter(|name| user["type"] == "user" && valid_part(name))
            .context("Expected a personal Hugging Face account")?;
        Ok(Self {
            http,
            token,
            owner: owner.to_owned(),
        })
    }

    fn check_owner<'a>(&self, id: &'a str) -> Result<&'a str> {
        id.split_once('/')
            .filter(|(owner, _)| *owner == self.owner)
            .map(|(_, name)| name)
            .with_context(|| format!("Log in as the personal owner of {id}"))
    }

    fn run(&self, command: &mut Command) -> Result<()> {
        // Bind every subprocess to the exact login verified by whoami, even if the
        // active account on disk changes while the owner reviews the prompt.
        let status = command
            .env("HF_TOKEN", &self.token)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .context("Install the current Hugging Face CLI (`hf`)")?;
        ensure!(
            status.success(),
            "hf failed ({status}); check CLI version, login and write access"
        );
        Ok(())
    }

    async fn space(&self, id: &str) -> Result<Value> {
        let info: Value = self
            .http
            .get(format!("{HUB}/api/spaces/{id}"))
            .bearer_auth(&self.token)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        ensure!(
            info["id"] == id && info["visibility"] == "private" && info["sdk"] == "docker",
            "Expected the exact private Docker Space {id} (protected is not private)"
        );
        let host = info["host"]
            .as_str()
            .and_then(|host| host.strip_prefix("https://"))
            .and_then(|host| host.strip_suffix(".hf.space"));
        ensure!(
            host.is_some_and(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }) && info["sha"].as_str().is_some_and(valid_sha),
            "Cannot verify the HF host and revision of {id}"
        );
        let hardware = &info["runtime"]["hardware"];
        ensure!(
            ["current", "requested"]
                .iter()
                .all(|&key| hardware[key].is_null() || hardware[key] == "cpu-basic"),
            "Expected CPU Basic hardware for {id}"
        );
        Ok(info)
    }

    async fn verify_pin(&self, pin: &Pin) -> Result<()> {
        let info = self.space(&pin.space).await?;
        ensure!(
            info["sha"] == pin.sha,
            "Space revision changed; refusing to use or delete it"
        );
        Ok(())
    }

    async fn update(&self, pin: &Pin) -> Result<String> {
        self.verify_pin(pin).await?;
        let mut payload = serde_json::to_vec(&json!({"key":"header","value":{
            "summary":"Update Agora Remote","description":"","parentCommit":pin.sha
        }}))?;
        for (path, data) in agora::remote::bundle() {
            payload.push(b'\n');
            serde_json::to_writer(
                &mut payload,
                &json!({"key":"file","value":{
                    "path":path,"encoding":"base64","content":STANDARD.encode(data)
                }}),
            )?;
        }
        let result: Value = self
            .http
            .post(format!("{HUB}/api/spaces/{}/commit/main", pin.space))
            .bearer_auth(&self.token)
            .header("content-type", "application/x-ndjson")
            .body(payload)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let revision = result["commitOid"]
            .as_str()
            .filter(|s| valid_sha(s))
            .context("HF did not confirm the update revision")?;
        Ok(revision.to_owned())
    }

    async fn create(&self, id: &str) -> Result<String> {
        let mut builder = tempfile::Builder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir()?;
        for (name, bytes) in agora::remote::bundle() {
            fs::write(dir.path().join(name), bytes)?;
        }
        // Let the Hub perform the existence check atomically. Never use an
        // upload's implicit create: it accepts existing repos and defaults to Gradio.
        self.run(hf().args([
            "repos",
            "create",
            id,
            "--type",
            "space",
            "--sdk",
            "docker",
            "--private",
            "--flavor",
            "cpu-basic",
            "--no-exist-ok",
        ]))
        .context("Could not create a new private Docker Space. Check your PRO plan and choose an unused --name.")?;
        let initial = self.space(id).await?;
        let files = initial["siblings"]
            .as_array()
            .context("Cannot verify the new Space's file list")?;
        ensure!(
            files.iter().any(|file| file["rfilename"] == "README.md")
                && files.iter().all(|file| matches!(
                    file["rfilename"].as_str(),
                    Some("README.md" | ".gitattributes")
                )),
            "Unexpected files in the new Space; refusing to upload"
        );
        self.run(hf().args(["upload", id]).arg(dir.path()).args([
            ".",
            "--type",
            "space",
            "--private",
        ]))
        .context("Could not upload the embedded Agora Remote files")?;
        let mut deployed = self.space(id).await?;
        ensure!(
            deployed["sha"] != initial["sha"],
            "HF has not confirmed the upload revision"
        );
        Ok(serde_json::from_value(deployed["sha"].take())?)
    }
}
