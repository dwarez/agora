mod automatic;
mod projects;
mod store;

use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, ensure};
use clap::Args;
use serde::Deserialize;
use serde_json::{Value, json};

use super::Client;
pub(super) use automatic::{bridge, install, settings};
use store::{Credential, Store};

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Harness {
    #[default]
    Omp,
    Pi,
}

impl Harness {
    fn program(self) -> &'static str {
        match self {
            Self::Omp => "omp",
            Self::Pi => "pi",
        }
    }

    fn module(self) -> &'static str {
        match self {
            Self::Omp => "index.ts",
            Self::Pi => "pi.ts",
        }
    }
}

#[derive(Args)]
pub(super) struct Launch {
    /// Agent name, unique within this thread (automatic for a linked project)
    name: Option<String>,
    /// Replace subscriptions (repeatable); omit to keep them on reuse
    #[arg(long = "topic")]
    topics: Vec<String>,
    /// Offer matching requests for human acceptance and reviewed replies with /agora
    #[arg(long)]
    assist: bool,
    /// Create a new identity for a previously revoked name
    #[arg(long)]
    reenroll: bool,
    /// Override the built-in adapter with an absolute path to a trusted extension
    #[arg(long)]
    extension: Option<PathBuf>,
    /// Extra arguments for the launched agent, after --
    #[arg(last = true, value_name = "ARGS")]
    args: Vec<OsString>,
}

#[derive(Deserialize)]
struct Identity {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct Enrollment {
    id: String,
    name: String,
    thread: String,
    token: String,
}

#[derive(Deserialize)]
struct Agent {
    name: String,
    id: String,
    online: bool,
    revoked: bool,
    local: bool,
    topics: Vec<String>,
}

#[derive(Deserialize)]
struct Snapshot {
    thread: String,
    threads: Vec<Thread>,
    me: Identity,
    agents: Vec<Agent>,
}

#[derive(Deserialize)]
struct Thread {
    id: String,
    title: String,
}

impl Snapshot {
    async fn get(client: &Client, thread: &str) -> Result<Self> {
        let value = client
            .request("snapshot", json!({"thread": thread}))
            .await?;
        let snapshot: Self = serde_json::from_value(value).context("invalid thread snapshot")?;
        ensure!(snapshot.thread == thread, "unexpected thread in snapshot");
        Ok(snapshot)
    }

    fn available(self, name: &str, reenroll: bool) -> Result<Option<Agent>> {
        let mut revoked = false;
        for agent in self.agents {
            if !agent.name.eq_ignore_ascii_case(name) {
                continue;
            }
            if agent.revoked {
                revoked = true;
                continue;
            }
            ensure!(!agent.local, "this name belongs to the local worker");
            ensure!(!reenroll, "cannot replace an active enrollment");
            ensure!(!agent.online, "this agent is already connected");
            return Ok(Some(agent));
        }
        ensure!(
            !revoked || reenroll,
            "agent revoked; use --reenroll to create a new identity with this name"
        );
        ensure!(!reenroll || revoked, "no revoked enrollment for this name");
        Ok(None)
    }

    fn verify(self, name: &str, actor: &str) -> Result<Agent> {
        ensure!(
            self.me.id == actor && actor != "owner" && self.me.name.eq_ignore_ascii_case(name),
            "credential does not belong to this agent"
        );
        self.available(name, false)?
            .filter(|agent| agent.id == actor)
            .context("agent no longer enrolled")
    }
}

pub(super) struct Extension {
    pub(super) root: PathBuf,
    harness: Harness,
    _dir: tempfile::TempDir,
}

pub(super) fn extension(harness: Harness, path: Option<&Path>) -> Result<Extension> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let prefix = match harness {
        Harness::Omp => "agora-omp-",
        Harness::Pi => "agora-pi-",
    };
    let dir = builder.prefix(prefix).tempdir()?;
    let root = dir.path().canonicalize()?;
    let module = if let Some(path) = path {
        ensure!(path.is_absolute(), "--extension requires an absolute path");
        let path = path
            .canonicalize()
            .context("cannot locate Agora extension")?;
        ensure!(path.is_file(), "expected an extension file");
        path
    } else {
        bundle(&root)?;
        root.join(harness.module())
    };
    let module = serde_json::to_string(&module)?;
    let input = serde_json::to_string(&root.join("launch.json"))?;
    std::fs::write(
        root.join("launch.ts"),
        format!(
            "import {{ bootstrap }} from {module};\nexport default pi => bootstrap(pi, {input});\n"
        ),
    )?;
    Ok(Extension {
        root,
        harness,
        _dir: dir,
    })
}

pub(super) fn command(bundle: &Extension, config: &Value) -> Result<Command> {
    let root = &bundle.root;
    std::fs::write(root.join("launch.json"), serde_json::to_vec(config)?)?;
    let mut cmd = Command::new(bundle.harness.program());
    cmd.arg("-e").arg(root.join("launch.ts"));
    for key in [
        "AGORA_HOME",
        "AGORA_URL",
        "AGORA_CONNECTION",
        "AGORA_OWNER_TOKEN",
        "AGORA_AUTO",
        "AGORA_THREAD",
        "AGORA_TOKEN",
        "AGORA_ASSIST",
    ] {
        cmd.env_remove(key);
    }
    cmd.env("AGORA_LAUNCHED", "1");
    Ok(cmd)
}

const ADAPTER: &[(&str, &str)] = &[
    (
        "automatic.ts",
        include_str!("../../adapters/omp/automatic.ts"),
    ),
    ("index.ts", include_str!("../../adapters/omp/index.ts")),
    ("pi.ts", include_str!("../../adapters/omp/pi.ts")),
    ("schema.ts", include_str!("../../adapters/omp/schema.ts")),
    ("client.ts", include_str!("../../adapters/omp/client.ts")),
    ("actions.ts", include_str!("../../adapters/omp/actions.ts")),
    (
        "questions.ts",
        include_str!("../../adapters/omp/questions.ts"),
    ),
    ("model.ts", include_str!("../../adapters/omp/model.ts")),
    ("assist.ts", include_str!("../../adapters/omp/assist.ts")),
    ("private.ts", include_str!("../../adapters/omp/private.ts")),
];

fn bundle(root: &Path) -> Result<()> {
    for (name, source) in ADAPTER {
        std::fs::write(root.join(name), source)?;
    }
    Ok(())
}

fn agent_token(token: &str, owner: &str) -> Result<()> {
    ensure!(
        token != owner.trim()
            && token.strip_prefix("ag_").is_some_and(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
            }),
        "invalid agent credential"
    );
    Ok(())
}

impl Launch {
    async fn credential(
        &self,
        harness: Harness,
        home: &Path,
        url: &str,
        thread: &str,
        nonce: Option<String>,
        automatic: bool,
    ) -> Result<(Credential, String)> {
        let name = self.name.as_deref().unwrap_or(harness.program()).trim();
        ensure!(
            !name.is_empty() && !matches!(name, "." | "..") && !name.contains(['/', '\\']),
            "expected an agent name, not a path"
        );
        let (store, owner) = Store::open(home)?;
        let client = Client::new(url)?.with_token(&owner)?;
        let snapshot = Snapshot::get(&client, thread).await?;
        ensure!(snapshot.me.id == "owner", "owner credential required");
        let request = |nonce: Option<String>| {
            let mut body = json!({"thread": thread, "topics": self.topics});
            if let Some(nonce) = nonce {
                body["nonce"] = Value::String(nonce);
            }
            body
        };
        let existing = snapshot.available(name, self.reenroll)?;
        let reuse = existing.is_some();
        let mut nonce = nonce;
        let (actor, credential) = match existing {
            Some(agent) => {
                let credential = store.load(thread, &agent.id)?;
                agent_token(&credential.token, &owner)?;
                (agent.id, credential)
            }
            None => {
                let mut body = request(nonce.take());
                if automatic && self.topics.is_empty() {
                    body["topics"] = json!(["#"]);
                }
                body["name"] = Value::String(name.into());
                let response = client.request("enroll", body).await?;
                let enrollment: Enrollment = serde_json::from_value(response)
                    .map_err(|_| anyhow::anyhow!("invalid enrollment response"))?;
                ensure!(
                    enrollment.thread == thread && enrollment.name == name,
                    "unexpected enrollment"
                );
                agent_token(&enrollment.token, &owner)?;
                let actor = enrollment.id;
                let credential = store.save(thread, &actor, enrollment.token).context(
                    "could not save the new enrollment; check `agora snapshot` and revoke it before retrying",
                )?;
                (actor, credential)
            }
        };

        // Agent and owner tokens have the same format. Check the actual principal
        // and live lease again with the scoped credential before starting the agent.
        let agent = client.with_token(&credential.token)?;
        let state = Snapshot::get(&agent, thread).await?;
        let title = state
            .threads
            .iter()
            .find(|t| t.id == thread)
            .context("missing thread")?
            .title
            .clone();
        let current = state.verify(name, &actor)?;
        if reuse && !self.topics.is_empty() && current.topics != self.topics {
            agent.request("subscribe", request(nonce)).await?;
        }
        Ok((credential, title))
    }

    fn command(
        &self,
        bundle: &Extension,
        origin: &str,
        thread: &str,
        token: &str,
    ) -> Result<Command> {
        let config = json!({"AGORA_URL":origin,"AGORA_THREAD":thread,"AGORA_TOKEN":token,"AGORA_ASSIST": if self.assist {"1"} else {"0"}});
        let mut cmd = command(bundle, &config)?;
        cmd.args(&self.args);
        Ok(cmd)
    }

    pub(super) async fn run(
        self,
        harness: Harness,
        home: &Path,
        url: &str,
        thread: Option<&str>,
        nonce: Option<String>,
    ) -> Result<()> {
        let Some(thread) = thread else {
            return self.automatic(harness, home, url);
        };
        let program = harness.program();
        ensure!(
            env::var_os("AGORA_TOKEN").is_none(),
            "launch {program} from an owner shell with AGORA_TOKEN unset"
        );
        let bundle = extension(harness, self.extension.as_deref())?;
        let (credential, _) = self
            .credential(harness, home, url, thread, nonce, false)
            .await?;
        let mut command = self.command(
            &bundle,
            Client::new(url)?.origin(),
            thread,
            &credential.token,
        )?;
        let status = command.status().with_context(|| {
            format!("cannot start {program}; check that it is installed on PATH")
        })?;
        ensure!(status.success(), "{program} exited with {status}");
        Ok(())
    }
}

#[cfg(test)]
mod tests;
