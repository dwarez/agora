use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{self, AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::{Client, Credential, Harness, Launch, Snapshot, Store, bundle, extension, projects};

pub(in crate::cli) fn settings(home: &Path, url: &str) -> Result<Value> {
    ensure!(
        env::var_os("AGORA_TOKEN").is_none(),
        "use an owner shell with AGORA_TOKEN unset"
    );
    let client = Client::new(url)?;
    Ok(json!({"binary":env::current_exe()?,"home":home.canonicalize()?,"url":client.origin()}))
}

fn default_extensions(harness: Harness) -> Option<PathBuf> {
    let dir = match harness {
        Harness::Omp => env::home_dir()?.join(".omp/agent"),
        Harness::Pi => match env::var_os("PI_CODING_AGENT_DIR").filter(|p| !p.is_empty()) {
            Some(path) => {
                let path = PathBuf::from(path);
                match path.strip_prefix("~") {
                    Ok(rest) => env::home_dir()?.join(rest),
                    Err(_) => path,
                }
            }
            None => env::home_dir()?.join(".pi/agent"),
        },
    };
    Some(dir.join("extensions"))
}

pub(in crate::cli) async fn install(
    harness: Harness,
    home: &Path,
    url: &str,
    thread: Option<&str>,
    extensions: Option<PathBuf>,
) -> Result<()> {
    let settings = settings(home, url)?;
    let (_, owner) = Store::open(home)?;
    let program = harness.program();
    let extensions = extensions
        .or_else(|| default_extensions(harness))
        .context("provide --extensions")?;
    fs::create_dir_all(&extensions)?;
    let loader = extensions.join("agora.ts");
    let marker = match harness {
        Harness::Omp => "// Installed by agora omp-install\n",
        Harness::Pi => "// Installed by agora pi-install\n",
    };
    if loader.try_exists()? {
        ensure!(
            fs::read_to_string(&loader)?.starts_with(marker),
            "refusing to overwrite an unrelated {}",
            loader.display()
        );
    }
    let root = projects::root(&env::current_dir()?)?;
    if let Some(thread) = thread {
        let client = Client::new(url)?.with_token(&owner)?;
        ensure!(
            Snapshot::get(&client, thread).await?.me.id == "owner",
            "owner required"
        );
    }
    // omp reloads the entry point but caches its imports by path.
    let mut digest = Sha256::new();
    for (name, source) in super::ADAPTER {
        digest.update(name);
        digest.update([0]);
        digest.update(source);
        digest.update([0]);
    }
    let base = home.canonicalize()?.join("omp/adapter");
    let adapter = base.join(format!("{:x}", digest.finalize()));
    if !adapter.try_exists()? {
        fs::create_dir_all(&base)?;
        let stage = tempfile::tempdir_in(&base)?;
        bundle(stage.path())?;
        fs::rename(stage.path(), &adapter)?;
    }
    let module = serde_json::to_string(&adapter.join(harness.module()))?;
    let mut temp = tempfile::NamedTempFile::new_in(&extensions)?;
    writeln!(
        temp,
        "{marker}import {{ automatic }} from {module};\nexport default pi => {{ if (!process.env.AGORA_LAUNCHED && !process.env.AGORA_TOKEN && !process.env.AGORA_THREAD) automatic(pi, {settings}); }};"
    )?;
    temp.persist(&loader)?;
    if let Some(thread) = thread {
        projects::bind(home, &root, Some(thread))?;
        println!("Linked {} to {thread}", root.display());
    }
    println!(
        "Installed {}. Run /reload in {program} or start a new session. Use --no-agora to skip.",
        loader.display()
    );
    Ok(())
}

impl Launch {
    pub(super) fn automatic(self, harness: Harness, home: &Path, url: &str) -> Result<()> {
        ensure!(!self.reenroll, "--reenroll requires --thread");
        let mut config = settings(home, url)?;
        config["name"] = json!(self.name);
        config["topics"] = json!(self.topics);
        let program = harness.program();
        let bundle = extension(harness, self.extension.as_deref())?;
        let status = super::command(&bundle, &json!({"automatic":config}))?
            .args(self.args)
            .status()
            .with_context(|| format!("cannot start {program}"))?;
        ensure!(status.success(), "{program} exited with {status}");
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Request {
    Start {
        #[serde(default)]
        harness: Harness,
        name: Option<String>,
        #[serde(default)]
        topics: Vec<String>,
    },
    List {
        harness: Option<Harness>,
    },
    Join {
        thread: String,
        #[serde(default)]
        temporary: bool,
    },
    Create {
        title: String,
        #[serde(default)]
        temporary: bool,
    },
    Leave,
}

struct Bridge<'a> {
    home: &'a Path,
    harness: Harness,
    root: PathBuf,
    owner: Client,
    id: String,
    name: Option<String>,
    slot: Option<(String, fs::File)>,
    topics: Vec<String>,
    current: Option<(String, Credential)>,
}

impl Bridge<'_> {
    async fn presence(&self, active: bool) -> Result<()> {
        self.owner
            .request(
                "omp_presence",
                json!({"id":self.id,"active":active,"harness":self.harness.program()}),
            )
            .await?;
        Ok(())
    }

    async fn join(&mut self, thread: String, remember: bool) -> Result<Value> {
        if self
            .current
            .as_ref()
            .is_some_and(|(active, _)| active == &thread)
        {
            if remember {
                projects::bind(self.home, &self.root, Some(&thread))?;
            }
            return Ok(json!({"unchanged":true}));
        }
        let name = match &self.name {
            Some(name) => name.clone(),
            None => {
                if self.slot.is_none() {
                    self.slot = Some(slot(self.home, &self.root, self.harness)?);
                }
                self.slot.as_ref().unwrap().0.clone()
            }
        };
        let launch = Launch {
            name: Some(name.clone()),
            topics: self.topics.clone(),
            assist: true,
            reenroll: false,
            extension: None,
            args: vec![],
        };
        let (credential, title) = launch
            .credential(
                self.harness,
                self.home,
                self.owner.origin(),
                &thread,
                None,
                true,
            )
            .await?;
        if remember {
            projects::bind(self.home, &self.root, Some(&thread))?;
        }
        if self.current.is_none() {
            let _ = self.presence(false).await;
        }
        let result = json!({"thread":thread,"token":credential.token,"name":name,"title":title});
        self.current = Some((thread, credential));
        Ok(result)
    }

    async fn request(&mut self, request: Request) -> Result<Value> {
        match request {
            Request::Start {
                harness,
                name,
                topics,
            } => {
                self.harness = harness;
                self.name = name;
                self.topics = topics;
                if let Some(thread) = projects::lookup(self.home, &self.root)? {
                    return self.join(thread, false).await;
                }
                self.private().await
            }
            Request::List { harness } => {
                // A manual attach can open the bridge without an automatic start.
                if let Some(harness) = harness {
                    self.harness = harness;
                }
                let snapshot = self.owner.request("snapshot", json!({})).await?;
                Ok(json!({"threads":snapshot["threads"],"project":self.root}))
            }
            Request::Join { thread, temporary } => self.join(thread, !temporary).await,
            Request::Create { title, temporary } => {
                let created = self
                    .owner
                    .request("create_thread", json!({"title":title}))
                    .await?;
                self.join(
                    created["id"]
                        .as_str()
                        .context("missing thread ID")?
                        .to_owned(),
                    !temporary,
                )
                .await
            }
            Request::Leave => {
                projects::bind(self.home, &self.root, None)?;
                let result = self.private().await?;
                self.current = None;
                self.slot = None;
                Ok(result)
            }
        }
    }

    async fn private(&self) -> Result<Value> {
        self.presence(true).await?;
        let name = format!("{}-{}", self.harness.program(), &self.id[..8]);
        Ok(json!({"private":true,"name":name}))
    }
}

fn slot(home: &Path, root: &Path, harness: Harness) -> Result<(String, fs::File)> {
    let digest = Sha256::digest(root.as_os_str().as_encoded_bytes());
    let base = format!("{}-{}", harness.program(), &format!("{digest:x}")[..12]);
    for i in 1_u32.. {
        let name = if i == 1 {
            base.clone()
        } else {
            format!("{base}-{i}")
        };
        let lock = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(home.join("omp").join(format!("{name}.lock")))?;
        match lock.try_lock() {
            Ok(()) => return Ok((name, lock)),
            Err(fs::TryLockError::WouldBlock) => continue,
            Err(fs::TryLockError::Error(err)) => return Err(err.into()),
        }
    }
    unreachable!()
}

#[cfg(test)]
#[test]
fn parallel_harnesses_keep_their_own_project_identity() -> Result<()> {
    let home = tempfile::tempdir()?;
    let root = home.path();
    fs::create_dir(root.join("omp"))?;
    let (omp, _omp_lock) = slot(root, root, Harness::Omp)?;
    let (pi, pi_lock) = slot(root, root, Harness::Pi)?;
    assert_eq!(
        pi.strip_prefix("pi-").unwrap(),
        omp.strip_prefix("omp-").unwrap()
    );
    let (other, _other_lock) = slot(root, root, Harness::Pi)?;
    assert_ne!(other, pi);
    drop(pi_lock);
    assert_eq!(slot(root, root, Harness::Pi)?.0, pi);
    Ok(())
}

pub(in crate::cli) async fn bridge(home: &Path, url: &str) -> Result<()> {
    ensure!(env::var_os("AGORA_TOKEN").is_none(), "owner shell required");
    let (_, owner) = Store::open(home)?;
    let root = projects::root(&env::current_dir()?)?;
    let mut broker = Bridge {
        home,
        harness: Harness::Omp,
        root,
        owner: Client::new(url)?.with_token(&owner)?,
        id: agora::id(),
        name: None,
        slot: None,
        topics: vec![],
        current: None,
    };
    let mut reader = BufReader::new(io::stdin()).lines();
    let mut writer = io::stdout();
    let mut interval = tokio::time::interval(Duration::from_secs(12));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    interval.tick().await;
    loop {
        tokio::select! {
            line=reader.next_line()=>{
                let Some(line)=line? else {break};
                let result = match broker.request(serde_json::from_str(&line)?).await {
                    Ok(result)=>result,
                    Err(error)=>json!({"error":error.to_string()}),
                };
                writer.write_all(format!("{result}\n").as_bytes()).await?;
                writer.flush().await?;
            }
            _=interval.tick(),if broker.current.is_none()=>{let _=broker.presence(true).await;}
        }
    }
    if broker.current.is_none() {
        let _ = broker.presence(false).await;
    }
    Ok(())
}
