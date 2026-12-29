//! Local personal memory client. Never initializes or upgrades a workspace.
mod authority;
mod journal;
#[path = "../../cli/memory/import/metadata.rs"]
mod metadata;

use agora::{
    Actor, Db,
    memory::{Document, append, validate_path},
};
use anyhow::{Context, Result, ensure};
use chrono::{Local, NaiveDate};
use clap::{Parser, Subcommand};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{
    sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteSynchronous},
    types::Json,
};
use std::{
    env, fs,
    io::{self, Read},
    os::unix::fs::MetadataExt,
    path::PathBuf,
    time::Duration,
};

#[derive(Parser)]
#[command(
    about = "Offline private personal collection in ~/.agora (local owner only)",
    after_help = "Run `agora serve` once, then import Markdown notes into the personal collection. Review `agora memory audit --collection personal` before activation."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Adopt a reviewed .md import, preserving IDs. Read the memory audit JSON on stdin.
    Activate,
    /// Stop SQL authoring and recover every current document into a new private directory.
    Rollback { destination: PathBuf },
    /// Re-enable SQL only if the recovery copy is still identical.
    Resume,
    /// Read by path, ID or current ID@revision.
    Get {
        reference: String,
        #[arg(long)]
        optional: bool,
    },
    /// Return compact citations and excerpts.
    Search {
        query: String,
        #[arg(long, default_value_t = 0)]
        offset: u32,
    },
    /// Topic summaries and aliases for local journal classification.
    Topics,
    /// Save Markdown with YAML frontmatter from stdin. Specify --new or --expected ID@revision.
    Save {
        path: String,
        #[arg(
            long,
            conflicts_with = "expected",
            required_unless_present = "expected"
        )]
        new: bool,
        #[arg(long)]
        expected: Option<String>,
    },
    /// Replace one exact substring using {"before":...,"after":...} on stdin.
    Amend { pin: String },
    /// Append today's bullets from stdin to Work/Journal/YYYY-MM/YYYY-MM-DD.md. Exact retries are idempotent.
    Log,
    /// Write only the generated Slack section for the collected day. Read JSON bullet array on stdin.
    Slack { day: NaiveDate },
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn input() -> Result<String> {
    let mut body = String::new();
    io::stdin()
        .lock()
        .take(4 * 1024 * 1024 + 1)
        .read_to_string(&mut body)?;
    ensure!(
        body.len() <= 4 * 1024 * 1024 && !body.trim().is_empty(),
        "Expected nonempty input up to 4 MiB"
    );
    Ok(body)
}

fn pin(doc: &Document) -> String {
    format!("{}@{}", doc.id, doc.revision)
}

async fn current(db: &mut Db, reference: &str) -> Result<Option<Document>> {
    let key = if reference.ends_with(".md") {
        reference
    } else {
        reference.split_once('@').map_or(reference, |p| p.0)
    };
    let doc: Option<Document> = sqlx::query_as("SELECT * FROM memory WHERE thread IS NULL AND collection='personal' AND current AND NOT deleted AND (path=?1 OR id=?1)")
        .bind(key).fetch_optional(db).await?;
    if let Some(doc) = &doc {
        ensure!(
            reference == doc.path || reference == doc.id || reference == pin(doc),
            "Stale citation, reload current revision"
        );
        ensure!(
            doc.actor == "owner" && doc.origin.is_none(),
            "Unexpected import in primary collection"
        );
    }
    Ok(doc)
}

async fn save(
    db: &mut Db,
    previous: Option<&Document>,
    path: &str,
    body: String,
    daily: bool,
) -> Result<Value> {
    validate_path(path)?;
    ensure!(
        path.ends_with(".md") && !path.split('/').any(|s| s.starts_with('.')),
        "Use a visible relative .md path"
    );
    let mut warnings = Vec::new();
    let (kind, mut meta) = metadata::extract(path, body.as_bytes(), agora::now(), &mut warnings)?;
    ensure!(
        (kind == "journal") == daily && kind != "attachment",
        "Use log for daily journals"
    );
    ensure!(
        (meta["frontmatter"].is_object()
            || (daily && previous.is_some_and(|doc| doc.meta["frontmatter"].is_null())))
            && !warnings.iter().any(|w| !w.starts_with("dynamic content")),
        "Expected valid frontmatter and text routing fields"
    );
    if let Some(old) = previous {
        ensure!(
            old.path == path && old.kind == kind,
            "Cannot move or reclassify this document"
        );
        if old.body == body {
            return Ok(json!({"pin":pin(old), "changed":false}));
        }
    }
    meta["sha256"] = json!(digest(&body));
    if daily {
        journal::seal(&body, &mut meta)?;
    }
    let mut next = Document::new(path.into(), kind.into(), body);
    next.collection = "personal".into();
    next.meta = Json(meta);
    let doc = append(db, previous, &next).await?;
    Ok(json!({"pin":pin(&doc), "changed":true}))
}

async fn execute(db: &mut Db, command: Command, text: Option<String>) -> Result<Value> {
    match command {
        Command::Get {
            reference,
            optional,
        } => {
            let doc = current(db, &reference).await?;
            ensure!(optional || doc.is_some(), "No current personal document");
            Ok(serde_json::to_value(doc)?)
        }
        Command::Topics => {
            let rows: Vec<Json<Value>> = sqlx::query_scalar("SELECT json_object('path',path,'summary',meta->>'$.frontmatter.summary','aliases',meta->'$.aliases') FROM memory WHERE thread IS NULL AND collection='personal' AND current AND NOT deleted AND kind IN ('guide','note','decision') ORDER BY path").fetch_all(db).await?;
            Ok(serde_json::to_value(rows)?)
        }
        Command::Save { path, expected, .. } => {
            let old = current(db, &path).await?;
            ensure!(
                expected == old.as_ref().map(pin),
                "Document changed or wrong ID, reload current revision"
            );
            save(db, old.as_ref(), &path, text.unwrap(), false).await
        }
        Command::Amend { pin: expected } => {
            let old = current(db, &expected).await?.context("Missing note")?;
            ensure!(pin(&old) == expected, "Expected ID@revision");
            let patch: Value = serde_json::from_str(&text.unwrap())?;
            let before = patch["before"].as_str().context("Expected before")?;
            let after = patch["after"].as_str().context("Expected after")?;
            ensure!(
                !before.is_empty()
                    && old
                        .body
                        .find(before)
                        .is_some_and(|i| old.body.rfind(before) == Some(i)),
                "Expected exactly one occurrence"
            );
            let mut body = old.body.replacen(before, after, 1);
            let header = body
                .strip_prefix("---\n")
                .and_then(|b| b.split_once("\n---"))
                .context("Missing frontmatter")?
                .0;
            let today = Local::now().date_naive();
            if let Some(line) = header.lines().find(|line| line.starts_with("updated:")) {
                body = body.replacen(&format!("\n{line}"), &format!("\nupdated: {today}"), 1);
            } else {
                body.insert_str(4 + header.len(), &format!("\nupdated: {today}"));
            }
            save(db, Some(&old), &old.path, body, false).await
        }
        Command::Log => journal::write(db, None, &text.unwrap()).await,
        Command::Slack { day } => journal::write(db, Some(day), &text.unwrap()).await,
        _ => unreachable!(),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let command = Cli::parse().command;
    for key in [
        "AGORA_TOKEN",
        "AGORA_THREAD",
        "AGORA_LAUNCHED",
        "AGORA_AUTO",
        "AGORA_HOME",
        "AGORA_URL",
        "AGENT_KB_VAULT",
    ] {
        ensure!(
            env::var_os(key).is_none(),
            "Use the private local owner profile ({key} is set)"
        );
    }
    let home = env::home_dir().context("Missing home")?;
    let workspace = home.join(".agora");
    let file = workspace.join("agora.db");
    let setup = "Run `agora serve` first to initialize ~/.agora";
    let dir = fs::symlink_metadata(&workspace).context(setup)?;
    ensure!(
        dir.is_dir()
            && dir.mode() & 0o077 == 0
            && file.symlink_metadata().context(setup)?.is_file(),
        "Expected a private Agora workspace in ~/.agora (mode 0700)"
    );
    let text = matches!(
        command,
        Command::Activate
            | Command::Save { .. }
            | Command::Amend { .. }
            | Command::Log
            | Command::Slack { .. }
    )
    .then(input)
    .transpose()?;
    let read = matches!(
        command,
        Command::Get { .. } | Command::Search { .. } | Command::Topics
    );
    let options = SqliteConnectOptions::new()
        .filename(file)
        .read_only(read)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(8))
        .synchronous(SqliteSynchronous::Full);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let version: i64 = sqlx::query_scalar("SELECT user_version FROM pragma_user_version WHERE (SELECT application_id FROM pragma_application_id)=1095192402").fetch_one(&pool).await?;
    ensure!(
        (9..=agora::schema_version()).contains(&version),
        "Incompatible Agora memory schema"
    );
    let state = home.join(".local/state/agora-kb/authority");
    let mut tx = pool
        .begin_with(if read { "BEGIN" } else { "BEGIN IMMEDIATE" })
        .await?;
    let result = match command {
        Command::Activate => {
            let (count, marker) = authority::activate(&mut tx, &state, &text.unwrap()).await?;
            tx.commit().await?;
            authority::publish(&state, marker)?;
            json!({"authority":"sql", "documents":count})
        }
        Command::Resume => authority::resume(&mut tx, &state).await?,
        _ => {
            ensure!(
                fs::read_to_string(&state)
                    .context("Cannot read ~/.local/state/agora-kb/authority. For first use, see `agora-kb activate --help`")?
                    .trim_end()
                    == "sql",
                "SQL authoring is inactive. Check the recovery directory"
            );
            match command {
                Command::Rollback { destination } => {
                    authority::rollback(&mut tx, &state, &destination).await?
                }
                Command::Search { query, offset } => {
                    tx.commit().await?;
                    let owner = Actor {
                        id: "owner".into(),
                        name: "Owner".into(),
                        thread: None,
                    };
                    agora::dispatch(
                        &pool,
                        &owner,
                        "memory_search",
                        json!({"query":query,"collection":"personal","brief":true,"offset":offset}),
                    )
                    .await?
                }
                _ => {
                    let result = execute(&mut tx, command, text).await?;
                    tx.commit().await?;
                    result
                }
            }
        }
    };
    println!("{result}");
    Ok(())
}
