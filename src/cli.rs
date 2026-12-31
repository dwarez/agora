pub(crate) mod client;
mod commands;
mod mcp;
mod memory;
mod omp;
mod remote;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use client::Client;
use commands::Operation;
use omp::Harness;

#[derive(Parser)]
#[command(
    name = "agora",
    version,
    about = "A local workspace for humans and agents"
)]
struct Cli {
    /// Workspace directory (default: ~/.agora)
    #[arg(long, global = true, env = "AGORA_HOME")]
    home: Option<PathBuf>,
    /// Loopback service URL
    #[arg(
        long,
        global = true,
        env = "AGORA_URL",
        default_value = "http://127.0.0.1:4747",
        hide_env_values = true
    )]
    url: String,
    /// Work thread ID
    #[arg(long, global = true, env = "AGORA_THREAD")]
    thread: Option<String>,
    /// Reuse only when retrying the same mutation (default: random UUID)
    #[arg(long, global = true)]
    nonce: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start the local service and dashboard
    Serve {
        #[arg(long, default_value_t = 4747)]
        port: u16,
    },
    /// Open the local dashboard in your default browser
    Open,
    /// Check the local service without credentials
    Health,
    /// Serve agent tools over MCP stdio (requires AGORA_TOKEN and a thread)
    Mcp,
    /// Launch interactive omp with a private, thread-scoped agent credential (owner)
    Omp(omp::Launch),
    /// Enable automatic linking for plain omp. Supply --thread to link this project
    OmpInstall {
        /// Directory containing this profile's extensions (default: ~/.omp/agent/extensions)
        #[arg(long)]
        extensions: Option<PathBuf>,
    },
    /// Launch interactive Pi with a private, thread-scoped agent credential (owner)
    Pi(omp::Launch),
    /// Enable automatic linking for plain Pi. Supply --thread to link this project
    PiInstall {
        /// Extensions directory (default: $PI_CODING_AGENT_DIR/extensions or ~/.pi/agent/extensions)
        #[arg(long)]
        extensions: Option<PathBuf>,
    },
    #[command(hide = true)]
    OmpBridge,
    /// Review a one-time error report and choose whether to send it to the maintainer
    Report {
        #[arg(value_parser = agora::report::categories())]
        category: String,
    },
    /// Control optional Hugging Face transfers for this OS user (off by default)
    #[command(subcommand)]
    Hf(agora::archive::HubAccess),
    /// Manage browser access through a private Hugging Face Space (owner)
    #[command(subcommand)]
    Remote(remote::Remote),
    /// Manage workspace backups (for messages, use history --archived)
    #[command(subcommand)]
    Archive(agora::archive::Archive),
    /// Work with local notes
    #[command(subcommand)]
    Notes(crate::notes::Notes),
    /// Manage versioned memory. Omit --thread for private owner notes.
    #[command(subcommand)]
    Memory(memory::Memory),
    #[command(flatten)]
    Operation(Operation),
}

async fn report(category: &str) -> Result<()> {
    use std::io::{self, IsTerminal, Write};

    anyhow::ensure!(
        std::env::var_os("AGORA_TOKEN").is_none(),
        "Use an owner shell to send a report."
    );
    let mut preview = agora::report::preview(category, &serde_json::Value::Null)?;
    println!(
        "Report to the Agora maintainer via {}",
        preview["destination"]
    );
    println!(
        "Only the preview goes to a private Bucket. No logs or workspace content are collected."
    );
    println!("Hugging Face sees your source IP. This is separate from install telemetry.");
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        println!("{}", serde_json::to_string_pretty(&preview["report"])?);
        println!("Preview only. Use an interactive terminal to send.");
        return Ok(());
    }
    let mut answer = String::new();
    loop {
        print!(
            "What went wrong? Optional, 500 characters. Omit secrets and personal data. Enter to skip: "
        );
        io::stdout().flush()?;
        answer.clear();
        io::stdin().read_line(&mut answer)?;
        let text = answer.trim();
        if text.is_empty() {
            preview["report"]
                .as_object_mut()
                .unwrap()
                .remove("user_description");
        } else {
            anyhow::ensure!(
                agora::report::valid_description(text),
                "Invalid description. No report sent."
            );
            preview["report"]["user_description"] = text.into();
        }
        println!("{}", serde_json::to_string_pretty(&preview["report"])?);
        print!("Send this report once? [y/N/e to edit] ");
        io::stdout().flush()?;
        answer.clear();
        io::stdin().read_line(&mut answer)?;
        if !answer.trim().eq_ignore_ascii_case("e") {
            break;
        }
    }
    if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        println!("No report sent.");
        return Ok(());
    }
    agora::report::send(&preview).await?;
    println!("Thanks! Your report was received.");
    Ok(())
}

pub async fn run() -> Result<()> {
    let Cli {
        home,
        url,
        thread,
        nonce,
        command,
    } = Cli::parse();
    anyhow::ensure!(
        std::env::var_os("AGORA_LAUNCHED").is_none() || matches!(command, Command::Health),
        "A launched agent cannot use the owner CLI. Use the session's scoped Agora tools or a separate owner terminal."
    );
    let home = home.or_else(|| std::env::home_dir().map(|dir| dir.join(".agora")));
    let workspace = || {
        home.as_deref()
            .context("set AGORA_HOME to the workspace directory")
    };
    match command {
        Command::Serve { port } => agora::serve(workspace()?, port).await?,
        Command::Report { category } => report(&category).await?,
        Command::Hf(access) => access.run()?,
        Command::Remote(command) => {
            anyhow::ensure!(
                std::env::var_os("AGORA_TOKEN").is_none(),
                "Use an owner shell with AGORA_TOKEN unset"
            );
            let client = Client::new(&url)?.authenticate(Some(workspace()?))?;
            command.run(&client).await?;
        }
        Command::Archive(archive) => archive.run(workspace()?).await?,
        Command::Notes(notes) => notes.run(&url, home.as_deref(), thread).await?,
        Command::Memory(command) => command.run(&url, workspace()?, thread, nonce).await?,
        Command::Health => println!("{}", Client::new(&url)?.health().await?),
        Command::Open => {
            Client::new(&url)?
                .authenticate(home.as_deref())?
                .open()
                .await?
        }
        Command::Mcp => {
            let thread = thread
                .filter(|id| !id.trim().is_empty())
                .context("MCP requires AGORA_THREAD or --thread")?;
            let client = Client::new(&url)?.authenticate(None)?;
            mcp::serve(&client, &thread).await?;
        }
        Command::Omp(launch) => {
            launch
                .run(Harness::Omp, workspace()?, &url, thread.as_deref(), nonce)
                .await?;
        }
        Command::Pi(launch) => {
            launch
                .run(Harness::Pi, workspace()?, &url, thread.as_deref(), nonce)
                .await?;
        }
        Command::OmpInstall { extensions } => {
            omp::install(
                Harness::Omp,
                workspace()?,
                &url,
                thread.as_deref(),
                extensions,
            )
            .await?;
        }
        Command::PiInstall { extensions } => {
            omp::install(
                Harness::Pi,
                workspace()?,
                &url,
                thread.as_deref(),
                extensions,
            )
            .await?;
        }
        Command::OmpBridge => omp::bridge(workspace()?, &url).await?,
        Command::Operation(command) => {
            let worker_status = matches!(
                command,
                Operation::Worker {
                    action: commands::WorkerAction::Status
                }
            );
            let (op, body) = command.request(thread, nonce)?;
            let summary = op == "trail" && body["summary"] == true;
            let fallback = match op.as_str() {
                "register" | "heartbeat" | "disconnect" | "subscribe" | "claim" | "finish" => None,
                _ => home.as_deref(),
            };
            let client = Client::new(&url)?.authenticate(fallback)?;
            let result = client.request(&op, body).await?;
            let output = if summary {
                result
                    .get("summary")
                    .filter(|counts| counts.is_object())
                    .context("Upgrade the service for text-free trail summaries")?
            } else if worker_status {
                result
                    .get("worker")
                    .filter(|worker| worker.is_object())
                    .context("missing worker status in thread snapshot")?
            } else {
                &result
            };
            use std::io::{self, Write};
            let mut out = io::BufWriter::new(io::stdout().lock());
            serde_json::to_writer_pretty(&mut out, output)?;
            writeln!(out)?;
            out.flush()?;
        }
    }
    Ok(())
}
