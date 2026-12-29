mod ask;
mod import;
mod portable;
mod profile;
mod usage;

use super::Client;
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use serde_json::{Value, json};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqlitePoolOptions},
};
use std::{
    env, fs,
    io::{self, Write},
    path::Path,
};

#[derive(Subcommand)]
pub(super) enum Memory {
    /// Preview or replay an approved private vault migration
    Import(import::Import),
    #[command(flatten)]
    Portable(portable::Portable),
    /// Compare local session usage without sending logs anywhere
    Usage(usage::Usage),
    /// Record real paired handoffs locally, outside searchable memory (owner)
    #[command(subcommand)]
    Field(usage::field::Field),
    /// Explain which private note matches this checkout, without trusting imported policy
    Route(profile::Route),
    /// Launch an isolated omp profile with explicitly approved, revision-pinned rules
    Run(profile::Run),
    #[command(hide = true)]
    CheckBrief { seq: i64, session: String },
    #[command(hide = true)]
    Resolve,
    #[command(hide = true)]
    Record,
    #[command(hide = true)]
    Amend,
    /// Select a cited passage or abstain using a trusted offline reader
    Ask(ask::Ask),
    /// List current and additional knowledge sources for agents in --thread
    Sources,
    /// Allow or remove read-only knowledge access from --thread to another thread (owner)
    Access {
        #[arg(value_parser = ["allow", "remove"])]
        action: String,
        source: String,
    },
    /// Search this scope (private unless a thread is selected)
    Search {
        #[arg(default_value = "")]
        query: String,
        /// With --thread: current (default), a source thread ID, or all authorized threads
        #[arg(long, conflicts_with = "collection")]
        scope: Option<String>,
        /// Return compact citations and excerpts without note metadata (default five)
        #[arg(long)]
        brief: bool,
        /// Suggest partial evidence for questions ending in ? when strict search finds nothing
        #[arg(long)]
        related: bool,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        day: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        collection: Option<String>,
        #[arg(long)]
        backlink: Option<String>,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        facet: Option<String>,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long)]
        offset: Option<u32>,
    },
    /// Open a citation, including older revisions
    Get {
        id: String,
        /// Source thread ID from a shared search result
        #[arg(long)]
        scope: Option<String>,
        #[arg(long)]
        revision: Option<u64>,
    },
    /// List revisions, newest first
    History {
        id: String,
        #[arg(long)]
        offset: Option<u32>,
    },
    /// Add a text document or revise one with --id and --expected. Use - for stdin
    Save {
        path: String,
        body: String,
        #[arg(long, default_value = "note")]
        kind: String,
        /// Write directly to a named private collection (local owner only)
        #[arg(long, value_name = "LABEL")]
        collection: Option<String>,
        #[arg(long, requires = "expected")]
        id: Option<String>,
        #[arg(long, requires = "id")]
        expected: Option<u64>,
        #[arg(long)]
        meta: Option<String>,
    },
    /// Make a reviewed imported project note SQL-native without changing its ID or source file
    Adopt {
        id: String,
        #[arg(long)]
        expected: u64,
        #[arg(long)]
        collection: String,
    },
    /// Retire the current revision, keeping history
    Delete {
        id: String,
        #[arg(long)]
        expected: u64,
    },
    /// Append to a daily journal. Use - for stdin, --nonce for replay
    Log {
        body: String,
        #[arg(long)]
        day: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        owner: Option<String>,
        #[arg(long)]
        next: Option<String>,
        #[arg(long)]
        source: Option<String>,
    },
    /// Review the shared evidence selected by omp sessions (owner)
    Sessions {
        #[arg(long)]
        offset: Option<u32>,
    },
}

fn input(arg: String) -> Result<String> {
    if arg == "-" {
        return Ok(io::read_to_string(io::stdin().lock())?);
    }
    Ok(arg)
}

async fn local(home: &Path, thread: Option<&str>, write: bool) -> Result<SqlitePool> {
    ensure!(
        thread.is_none() && env::var_os("AGORA_TOKEN").is_none(),
        "Use a local owner shell with AGORA_THREAD and AGORA_TOKEN unset"
    );
    let file = home.join("agora.db");
    let dir = fs::symlink_metadata(home).context("Start agora serve first")?;
    ensure!(
        dir.is_dir() && file.symlink_metadata()?.is_file(),
        "Expected an existing local workspace, not a symlink"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        ensure!(
            dir.permissions().mode() & 0o077 == 0,
            "Workspace must be private (mode 0700)"
        );
    }
    let options = SqliteConnectOptions::new()
        .filename(file)
        .read_only(!write)
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let valid:bool=sqlx::query_scalar("SELECT (SELECT application_id FROM pragma_application_id)=1095192402 AND (SELECT user_version FROM pragma_user_version)=?").bind(agora::schema_version()).fetch_one(&pool).await?;
    ensure!(
        valid,
        "Wrong database or schema. Start a compatible Agora service before using local memory commands"
    );
    Ok(pool)
}

fn owner() -> agora::Actor {
    agora::Actor {
        id: "owner".into(),
        name: "Owner".into(),
        thread: None,
    }
}

impl Memory {
    pub(super) async fn run(
        self,
        url: &str,
        home: &Path,
        thread: Option<String>,
        nonce: Option<String>,
    ) -> Result<()> {
        let output = match self {
            Self::Usage(cmd) => cmd.run()?,
            Self::Field(cmd) => {
                let pool = local(home, thread.as_deref(), cmd.writes()).await?;
                cmd.run(&pool, nonce).await?
            }
            Self::Amend => {
                let input: Value = serde_json::from_reader(io::stdin().lock())?;
                let edit = &input["edit"];
                let request = &input["request"];
                let id = edit["id"].as_str().context("Missing project edit grant")?;
                let revision = edit["revision"]
                    .as_i64()
                    .context("Missing project revision")?;
                let body = json!({
                    "id":id, "expected":revision, "collection":input["collection"],
                    "patch":{"policy":input["policy"],"before":request["before"],"after":request["after"]},
                    "nonce":format!("private-amend:{id}:{revision}")
                });
                agora::dispatch(
                    &local(home, thread.as_deref(), true).await?,
                    &owner(),
                    "memory_save",
                    body,
                )
                .await?
            }
            Self::Record => {
                let input: Value = serde_json::from_reader(io::stdin().lock())?;
                ensure!(input["journal"] == true, "Journal grant required");
                let request = &input["request"];
                let key = request["key"].as_str().context("Missing journal key")?;
                ensure!(
                    !key.is_empty()
                        && key.len() <= 80
                        && key
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
                    "Invalid journal key"
                );
                let day = chrono::Local::now().format("%Y-%m-%d").to_string();
                let id = request["id"].as_str().context("Missing citation")?;
                let revision = request["revision"].as_i64().context("Missing revision")?;
                let mut body = json!({
                    "nonce":format!("private-journal:{day}:{key}"),"day":day,
                    "body":request["body"],"status":request["status"],"next":request["next"],
                    "source":format!("agora:memory:{id}:{revision}"),
                    "grant":{"policy":input["policy"],"collection":input["collection"],"id":id,"revision":revision}
                });
                if request["next"]
                    .as_str()
                    .is_some_and(|s| s.trim().is_empty())
                {
                    body["next"] = Value::Null;
                }
                if !request["supersedes"].is_null() {
                    ensure!(input["readJournal"] == true, "Journal read grant required");
                    body["supersedes"] = request["supersedes"].clone();
                }
                agora::dispatch(
                    &local(home, thread.as_deref(), true).await?,
                    &owner(),
                    "memory_log",
                    body,
                )
                .await?
            }
            Self::Adopt {
                id,
                expected,
                collection,
            } => {
                let pool = local(home, thread.as_deref(), true).await?;
                let data = json!({"id":id,"expected":expected,"collection":collection,"adopt":true,
                                  "nonce":nonce.unwrap_or_else(agora::id)});
                agora::dispatch(&pool, &owner(), "memory_save", data).await?
            }
            cmd @ Self::Save {
                collection: Some(_),
                ..
            } => {
                // Older services ignore collection on save and would write to the default scope.
                let pool = local(home, thread.as_deref(), true).await?;
                let (op, mut data) = cmd.request()?;
                data["nonce"] = Value::String(nonce.unwrap_or_else(agora::id));
                agora::dispatch(&pool, &owner(), op, data).await?
            }
            Self::Resolve => {
                let mut data: Value = serde_json::from_reader(io::stdin().lock())?;
                let pool = local(home, thread.as_deref(), false).await?;
                let mut db = pool.acquire().await?;
                let request = data["request"].take();
                ensure!(
                    request["op"] != "journal" || data["readJournal"] == true,
                    "Journal read grant required"
                );
                agora::memory::lookup(
                    &mut db,
                    data["policy"].as_str().context("Missing policy")?,
                    data["collection"].as_str().context("Missing collection")?,
                    request,
                )
                .await?
            }
            Self::Ask(cmd) => {
                cmd.run(&Client::new(url)?.authenticate(Some(home))?, thread)
                    .await?
            }
            Self::Import(cmd) => {
                cmd.run(&local(home, thread.as_deref(), true).await?)
                    .await?
            }
            Self::Portable(cmd) if cmd.offline() => cmd.run(None).await?,
            Self::Portable(cmd) => {
                cmd.run(Some(&local(home, thread.as_deref(), false).await?))
                    .await?
            }
            Self::CheckBrief { seq, session } => {
                let pool = local(home, thread.as_deref(), false).await?;
                let mut db = pool.acquire().await?;
                return profile::check_brief(&mut db, seq, &session).await;
            }
            Self::Route(cmd) => {
                cmd.run(&local(home, thread.as_deref(), false).await?)
                    .await?
            }
            Self::Run(cmd) => {
                return cmd
                    .run(&local(home, thread.as_deref(), true).await?, home, url)
                    .await;
            }
            cmd => {
                let (op, mut data) = cmd.request()?;
                if let Some(thread) = thread {
                    data["thread"] = json!(thread);
                }
                if let Some(nonce) = nonce {
                    data["nonce"] = json!(nonce);
                }
                Client::new(url)?
                    .authenticate(Some(home))?
                    .request(op, data)
                    .await?
            }
        };
        let mut out = io::BufWriter::new(io::stdout().lock());
        serde_json::to_writer_pretty(&mut out, &output)?;
        writeln!(out)?;
        out.flush()?;
        Ok(())
    }
    fn request(self) -> Result<(&'static str, Value)> {
        let (op, mut data) = match self {
            Self::Sources => ("memory_sources", json!({})),
            Self::Access { action, source } => {
                ("memory_access", json!({"action":action,"source":source}))
            }
            Self::Search {
                query,
                scope,
                brief,
                related,
                kind,
                day,
                status,
                collection,
                backlink,
                source,
                facet,
                limit,
                offset,
            } => (
                "memory_search",
                json!({"query":query,"scope":scope,"brief":brief,"related":related,"kind":kind,"day":day,"status":status,"collection":collection,"backlink":backlink,"source":source,"facet":facet,"limit":limit,"offset":offset}),
            ),
            Self::Get {
                id,
                revision,
                scope,
            } => (
                "memory_get",
                json!({"id":id,"revision":revision,"scope":scope}),
            ),
            Self::History { id, offset } => ("memory_history", json!({"id":id,"offset":offset})),
            Self::Delete { id, expected } => {
                ("memory_delete", json!({"id":id,"expected":expected}))
            }
            Self::Save {
                path,
                body,
                kind,
                collection,
                id,
                expected,
                meta,
            } => (
                "memory_save",
                json!({"path":path,"body":input(body)?,"kind":kind,"collection":collection,"id":id,"expected":expected,"meta":meta.map(|s|serde_json::from_str::<Value>(&s)).transpose()?}),
            ),
            Self::Log {
                body,
                day,
                status,
                owner,
                next,
                source,
            } => (
                "memory_log",
                json!({"day":day.unwrap_or_else(||chrono::Local::now().date_naive().to_string()),"body":input(body)?,"status":status,"owner":owner,"next":next,"source":source}),
            ),
            Self::Sessions { offset } => ("memory_sessions", json!({"offset":offset})),
            _ => unreachable!(),
        };
        data.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        Ok((op, data))
    }
}
