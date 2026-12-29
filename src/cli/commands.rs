use std::{fs, io, path::PathBuf};

use anyhow::{Context, Result, ensure};
use clap::{Subcommand, ValueEnum};
use serde_json::{Value, json};

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum Resolution {
    Requeue,
    Complete,
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum WorkerAction {
    /// Queue future agora.brief and agora.lookup requests (owner)
    On,
    /// Stop the worker and release queued requests (owner)
    Off,
    /// Read worker state and recent runs
    Status,
}

#[derive(Subcommand)]
pub(super) enum Operation {
    /// Call /api/OP with a JSON object; use - to read stdin
    Api {
        op: String,
        #[arg(default_value = "{}")]
        json: String,
    },
    /// Show workspace state and accessible thread IDs
    Snapshot,
    /// Show changes and outstanding work across threads, or just --thread (owner)
    Review,
    /// Mark this thread reviewed through an exact sequence from review (owner)
    Reviewed { through: u64 },
    /// Read activity, newest first (all threads for an owner without --thread)
    Journal {
        /// Return entries older than this sequence number
        #[arg(long)]
        before: Option<u64>,
        #[arg(long)]
        limit: Option<u32>,
        /// Literal text in public event details
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        actor: Option<String>,
        /// Event type prefix, such as message, request, budget or fact
        #[arg(long)]
        category: Option<String>,
        /// Inclusive start in Unix milliseconds or RFC 3339
        #[arg(long, value_parser = timestamp)]
        from: Option<i64>,
        /// Exclusive end in Unix milliseconds or RFC 3339
        #[arg(long, value_parser = timestamp)]
        until: Option<i64>,
    },
    /// Create a work thread (owner)
    CreateThread { title: String },
    /// Create an agent and print its secret once (owner; direct messages only by default)
    Enroll {
        name: String,
        /// Repeat to subscribe to patterns, e.g. --topic 'build.#'
        #[arg(long = "topic")]
        topics: Vec<String>,
    },
    /// Revoke an agent by ID (owner)
    Revoke { agent: String },
    /// Start a manual agent lease and return its connection ID
    Register {
        /// Harness session ID (default: random UUID)
        #[arg(long)]
        session: Option<String>,
        #[arg(long, default_value = "cli")]
        harness: String,
    },
    /// Renew an agent lease
    Heartbeat {
        #[arg(long, env = "AGORA_CONNECTION", hide_env_values = true)]
        connection: String,
    },
    /// Release an agent lease
    Disconnect {
        #[arg(long, env = "AGORA_CONNECTION", hide_env_values = true)]
        connection: String,
    },
    /// Replace the agent's topic subscriptions
    Subscribe {
        #[arg(required_unless_present = "clear", conflicts_with = "clear")]
        topics: Vec<String>,
        /// Unsubscribe from all topics
        #[arg(long)]
        clear: bool,
    },
    /// Publish an event, queue a request, or send a direct message
    Send {
        topic: String,
        /// Message text; use - to read stdin
        body: String,
        /// Queue for one matching agent to claim
        #[arg(long, conflicts_with = "to")]
        request: bool,
        /// Send directly to an actor ID (or owner)
        #[arg(long)]
        to: Option<String>,
        /// Link a result or child request to a visible message
        #[arg(long)]
        reply_to: Option<String>,
    },
    /// Open a message and its visible replies, newest first
    Message {
        id: String,
        /// Oldest reply ID from the previous page
        #[arg(long)]
        before: Option<String>,
    },
    /// Preview linked work from its origin; use message ID for full text
    Trail {
        id: String,
        /// Count visible request outcomes across all pages, without message text
        #[arg(long, conflicts_with = "after")]
        summary: bool,
        /// Last message ID on the previous page
        #[arg(long)]
        after: Option<String>,
    },
    /// Read outstanding deliveries without acknowledging them, oldest first
    Inbox {
        /// Last message ID on the previous page
        #[arg(long)]
        after: Option<String>,
        /// Exact topic, including for direct messages
        #[arg(long)]
        topic: Option<String>,
        #[arg(long,value_parser=["event","request","direct"])]
        kind: Option<String>,
        /// Only pending replies to this message ID
        #[arg(long)]
        reply_to: Option<String>,
        /// Wait up to this many seconds for a match, without claiming or acknowledging
        #[arg(long,value_parser=clap::value_parser!(u64).range(0..=300))]
        wait: Option<u64>,
        #[arg(long, env = "AGORA_CONNECTION", hide_env_values = true)]
        connection: Option<String>,
    },
    /// Show outstanding requests, their subscriber availability and claimants
    Queue {
        /// Last request ID on the previous page
        #[arg(long)]
        after: Option<String>,
        /// Filter by exact topic
        #[arg(long)]
        topic: Option<String>,
        #[arg(long, value_parser = ["unmatched","offline","ready","local","claimed","uncertain"])]
        state: Option<String>,
    },
    /// Acknowledge your claimed request and send a linked private result atomically
    Finish {
        id: String,
        /// Private result for the requester; use - to read stdin
        body: String,
        #[arg(long, env = "AGORA_CONNECTION", hide_env_values = true)]
        connection: String,
    },
    /// Claim a matching request on a live agent connection
    Claim {
        id: String,
        #[arg(long, env = "AGORA_CONNECTION", hide_env_values = true)]
        connection: String,
    },
    /// Move a delivery to history --archived; requests require the claiming connection
    Ack {
        id: String,
        #[arg(long, env = "AGORA_CONNECTION", hide_env_values = true)]
        connection: Option<String>,
    },
    /// Requeue or complete an uncertain request after review (owner)
    Resolve {
        id: String,
        action: Resolution,
        /// Attempt from the request you reviewed
        #[arg(long)]
        attempt: u64,
    },
    /// Withdraw an unclaimed request with a thread-visible reason (owner)
    Withdraw {
        id: String,
        reason: String,
        /// Attempt from queue or message (0 before the first claim)
        #[arg(long)]
        attempt: u64,
    },
    /// Read messages in chronological order or use --archived for acknowledged deliveries
    History {
        /// Find deliveries you acknowledged with ack or finish. Use trail ID to follow the conversation
        #[arg(long)]
        archived: bool,
        /// Message ID to page back from
        #[arg(long)]
        before: Option<String>,
        /// Literal text in the topic or body
        #[arg(long)]
        query: Option<String>,
        /// Exact topic
        #[arg(long)]
        topic: Option<String>,
        #[arg(long, value_parser = ["event","request","direct","steer"])]
        kind: Option<String>,
    },
    /// Route matching events into requests, or disable the rule (owner)
    Rule {
        #[arg(required_unless_present = "disable", conflicts_with = "disable")]
        pattern: Option<String>,
        #[arg(required_unless_present = "disable", conflicts_with = "disable")]
        topic: Option<String>,
        #[arg(long)]
        disable: bool,
    },
    /// List event-to-request routing rules
    Rules,
    /// Control the local thread worker or inspect recent runs
    Worker { action: WorkerAction },
    /// Store a shared fact; corrections require the current revision
    Remember {
        key: String,
        value: String,
        #[arg(long)]
        source: Option<String>,
        #[arg(long)]
        expected: Option<u64>,
    },
    /// Search current facts
    Search {
        query: String,
        /// Current (default), a source thread ID, or all authorized threads
        #[arg(long)]
        scope: Option<String>,
        /// Last fact ID on the previous page
        #[arg(long)]
        before: Option<String>,
    },
    /// View a fact's history, newest first
    Revisions {
        key: String,
        /// Last revision ID on the previous page
        #[arg(long)]
        before: Option<String>,
    },
    /// Fetch compact shared context
    Context { query: Option<String> },
    /// Record a local Session Trace Simple Format JSONL file
    Trace {
        title: String,
        /// File path, or - for stdin
        file: PathBuf,
    },
    /// List local trace metadata
    Traces {
        #[arg(long)]
        before: Option<String>,
    },
    /// Read a trace, including JSONL (owner or recorder)
    GetTrace { id: String },
    /// Remove a local trace and its metadata (owner or recorder)
    DeleteTrace { id: String },
    /// Show workspace pause and shared limit status (owner)
    Workspace,
    /// Block new reservations, routing and local replies across all threads (owner)
    PauseAll,
    /// Release only the workspace pause, preserving thread pauses (owner)
    ResumeAll {
        /// Require the workspace revision you reviewed
        #[arg(long)]
        expected: Option<u64>,
    },
    /// Set a cumulative budget (owner; 1 USD = 1,000,000 micros)
    Budget {
        /// Set an additional ceiling across all current and future threads
        #[arg(long)]
        workspace: bool,
        /// Require the policy revision you reviewed (0 for a new thread budget)
        #[arg(long)]
        expected: Option<u64>,
        #[arg(long)]
        limit_micros: u64,
        /// Absolute expiry as Unix milliseconds or an RFC 3339 timestamp
        #[arg(long, value_parser = timestamp)]
        expires_at: i64,
        #[arg(long)]
        max_actions: u32,
        #[arg(long)]
        max_parallel: u32,
    },
    /// Stop new reservations (owner)
    Pause,
    /// Allow reservations under the existing limits (owner)
    Resume {
        /// Require the thread budget revision you reviewed
        #[arg(long)]
        expected: Option<u64>,
    },
    /// Reserve a maximum cost in microdollars; does not execute work
    Reserve { amount_micros: u64, label: String },
    /// Reconcile a charge against a verified cost in microdollars (owner)
    Settle { id: String, actual_micros: u64 },
}

fn timestamp(value: &str) -> Result<i64, String> {
    value.parse().or_else(|_| {
        chrono::DateTime::parse_from_rfc3339(value)
            .map(|date| date.timestamp_millis())
            .map_err(|_| "expected Unix milliseconds or an RFC 3339 timestamp".into())
    })
}

fn stdin() -> Result<String> {
    io::read_to_string(io::stdin().lock()).context("reading standard input")
}

impl Operation {
    pub(super) fn request(
        self,
        thread: Option<String>,
        nonce: Option<String>,
    ) -> Result<(String, Value)> {
        let (op, mut body) = match self {
            Self::Api { op, json } => {
                let json = if json == "-" { stdin()? } else { json };
                let body = serde_json::from_str(&json).context("invalid API JSON")?;
                return scoped(op, body, thread, nonce);
            }
            Self::Snapshot => ("snapshot", json!({})),
            Self::Review => ("review", json!({})),
            Self::Reviewed { through } => ("reviewed", json!({"through": through})),
            Self::Journal {
                before,
                limit,
                query,
                actor,
                category,
                from,
                until,
            } => (
                "journal",
                json!({"before":before,"limit":limit,"query":query,"actor":actor,"category":category,"day_start":from,"day_end":until}),
            ),
            Self::CreateThread { title } => ("create_thread", json!({"title": title})),
            Self::Enroll { name, topics } => ("enroll", json!({"name": name, "topics": topics})),
            Self::Revoke { agent } => ("revoke", json!({"agent": agent})),
            Self::Register { session, harness } => (
                "register",
                json!({"session": session.unwrap_or_else(agora::id), "harness": harness}),
            ),
            Self::Heartbeat { connection } => ("heartbeat", json!({"connection": connection})),
            Self::Disconnect { connection } => ("disconnect", json!({"connection": connection})),
            Self::Subscribe { topics, .. } => ("subscribe", json!({"topics": topics})),
            Self::Send {
                topic,
                body,
                request,
                to,
                reply_to,
            } => {
                let kind = if request {
                    "request"
                } else if to.is_some() {
                    "direct"
                } else {
                    "event"
                };
                let mut payload =
                    json!({"kind": kind, "topic": topic, "to": to, "reply_to": reply_to});
                payload["body"] = Value::String(if body == "-" { stdin()? } else { body });
                ("send", payload)
            }
            Self::Message { id, before } => ("message", json!({"id":id,"before":before})),
            Self::Trail { id, after, summary } => {
                ("trail", json!({"id":id,"after":after,"summary":summary}))
            }
            Self::Inbox {
                after,
                topic,
                kind,
                reply_to,
                wait,
                connection,
            } => (
                "inbox",
                json!({"after":after,"topic":topic,"kind":kind,"reply_to":reply_to,"wait_seconds":wait,"connection":connection}),
            ),
            Self::Queue {
                after,
                topic,
                state,
            } => ("queue", json!({"after":after,"topic":topic,"state":state})),
            Self::Finish {
                id,
                body,
                connection,
            } => {
                let body = if body == "-" { stdin()? } else { body };
                (
                    "finish",
                    json!({"id":id,"body":body,"connection":connection}),
                )
            }
            Self::Claim { id, connection } => {
                ("claim", json!({"id": id, "connection": connection}))
            }
            Self::Ack { id, connection } => ("ack", json!({"id": id, "connection": connection})),
            Self::Resolve {
                id,
                action,
                attempt,
            } => {
                let action = match action {
                    Resolution::Requeue => "requeue",
                    Resolution::Complete => "complete",
                };
                (
                    "resolve",
                    json!({"id": id, "action": action,"attempt":attempt}),
                )
            }
            Self::Withdraw {
                id,
                reason,
                attempt,
            } => (
                "withdraw",
                json!({"id":id,"reason":reason,"attempt":attempt}),
            ),
            Self::History {
                archived,
                before,
                query,
                topic,
                kind,
            } => (
                "history",
                json!({"archived":archived,"before":before,"query":query,"topic":topic,"kind":kind}),
            ),
            Self::Rule { pattern, topic, .. } => (
                "rule",
                json!({"pattern": pattern.unwrap_or_default(), "topic": topic.unwrap_or_default()}),
            ),
            Self::Rules => ("rules", json!({})),
            Self::Worker { action } => match action {
                WorkerAction::On => ("worker", json!({"enabled": true})),
                WorkerAction::Off => ("worker", json!({"enabled": false})),
                WorkerAction::Status => {
                    ensure!(
                        thread.is_some(),
                        "worker status requires --thread ID or AGORA_THREAD"
                    );
                    ("snapshot", json!({}))
                }
            },
            Self::Remember {
                key,
                value,
                source,
                expected,
            } => (
                "remember",
                json!({"key": key, "value": value, "source": source, "expected": expected}),
            ),
            Self::Search {
                query,
                before,
                scope,
            } => (
                "search",
                json!({"query": query, "before": before, "scope":scope}),
            ),
            Self::Revisions { key, before } => ("revisions", json!({"key": key, "before": before})),
            Self::Context { query } => ("context", json!({"query": query})),
            Self::Trace { title, file } => {
                let jsonl = if file.as_os_str() == "-" {
                    stdin()?
                } else {
                    fs::read_to_string(&file)
                        .with_context(|| format!("reading {}", file.display()))?
                };
                let mut payload = json!({"title": title});
                payload["jsonl"] = Value::String(jsonl);
                ("trace", payload)
            }
            Self::Traces { before } => ("traces", json!({"before": before})),
            Self::GetTrace { id } => ("get_trace", json!({"id": id})),
            Self::DeleteTrace { id } => ("delete_trace", json!({"id": id})),
            Self::Workspace => ("workspace", json!({})),
            Self::PauseAll => ("pause_all", json!({})),
            Self::ResumeAll { expected } => ("resume_all", json!({"expected":expected})),
            Self::Budget {
                workspace,
                expected,
                limit_micros,
                expires_at,
                max_actions,
                max_parallel,
            } => (
                if workspace {
                    "workspace_budget"
                } else {
                    "budget"
                },
                json!({
                    "limit_micros": limit_micros, "expires_at": expires_at,
                    "max_actions": max_actions, "max_parallel": max_parallel, "expected":expected,
                }),
            ),
            Self::Pause => ("pause", json!({})),
            Self::Resume { expected } => ("resume", json!({"expected":expected})),
            Self::Reserve {
                amount_micros,
                label,
            } => (
                "reserve",
                json!({"amount_micros": amount_micros, "label": label}),
            ),
            Self::Settle { id, actual_micros } => {
                ("settle", json!({"id": id, "actual_micros": actual_micros}))
            }
        };
        if let Some(fields) = body.as_object_mut() {
            fields.retain(|_, value| !value.is_null());
        }
        scoped(op.to_owned(), body, thread, nonce)
    }
}

fn scoped(
    op: String,
    mut body: Value,
    thread: Option<String>,
    nonce: Option<String>,
) -> Result<(String, Value)> {
    let fields = body.as_object_mut().context("expected a JSON object")?;
    let global = agora::workspace_operation(&op);
    if !global
        && op != "create_thread"
        && let Some(thread) = thread
    {
        fields.entry("thread").or_insert(Value::String(thread));
    }
    ensure!(
        global
            || matches!(
                op.as_str(),
                "create_thread" | "snapshot" | "journal" | "review"
            )
            || op.starts_with("memory_")
            || fields.contains_key("thread"),
        "{op} requires --thread ID or AGORA_THREAD; use `agora snapshot` to list threads"
    );
    if let Some(nonce) = nonce {
        ensure!(
            !fields.contains_key("nonce"),
            "provide nonce in JSON or --nonce, not both"
        );
        fields.insert("nonce".into(), Value::String(nonce));
    }
    Ok((op, body))
}
