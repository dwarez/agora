mod report;
#[cfg(test)]
mod tests;

use super::{Alignment, Arm, Session, check_root};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Local};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{SqlitePool, types::Json};
use std::{
    collections::HashSet,
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Subcommand)]
pub(in crate::cli) enum Field {
    /// Register before either session, from the Git checkout under review
    Start,
    /// Print a blank review for finish. Null means unknown, never success
    Form,
    /// Close once with a reviewed JSON form on stdin. Omit unavailable arms on failure
    Finish {
        id: String,
        /// Fresh Markdown omp v3 session
        #[arg(long, requires = "kb_root")]
        baseline: Option<PathBuf>,
        /// Fresh isolated Agora omp v3 session
        #[arg(long, requires = "kb_root")]
        trial: Option<PathBuf>,
        /// Measure two idle, ephemeral omp terminals locally instead of opening files
        #[arg(long, requires = "kb_root", conflicts_with_all = ["baseline", "trial"])]
        live: bool,
        /// Absolute vault path for detecting direct reads. Never opened
        #[arg(long)]
        kb_root: Option<PathBuf>,
    },
    /// Evaluate every registered attempt, including pending and failed work
    Report {
        /// Include per-attempt scores and usage counters
        #[arg(long)]
        details: bool,
    },
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Miss {
    Discovery,
    Delivery,
    Evidence,
    Ownership,
    Interrupted,
    Unavailable,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Incident {
    Privacy,
    Spend,
    Loss,
    Duplicate,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    decision: Option<bool>,
    evidence: Option<bool>,
    owner: Option<bool>,
    next: Option<bool>,
    miss: Option<Miss>,
    catchup_ms: Option<std::num::NonZeroU32>,
    human_lookup_ms: Option<u32>,
    relays: Option<u32>,
    journal_complete: Option<bool>,
    mandatory_rules: Option<bool>,
    initial_memory_tokens: Option<std::num::NonZeroU32>,
}

impl Observation {
    fn recovered(&self) -> bool {
        self.miss.is_none()
            && [self.decision, self.evidence, self.owner, self.next] == [Some(true); 4]
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Review {
    baseline: Observation,
    trial: Observation,
    independent: Option<bool>,
    equivalent_conditions: Option<bool>,
    no_vault: Option<bool>,
    correction: Option<bool>,
    blocked_task: Option<bool>,
    replacement: Option<bool>,
    fresh_agent: Option<bool>,
    offline: Option<bool>,
    incidents: Option<Vec<Incident>>,
}

#[derive(Deserialize, Serialize)]
struct ResultRow {
    review: Review,
    baseline: Option<Arm>,
    trial: Option<Arm>,
    alignment: Option<Alignment>,
}

#[derive(sqlx::FromRow)]
struct Attempt {
    id: String,
    day: String,
    project: Vec<u8>,
    opened: i64,
    result: Option<Json<ResultRow>>,
}

fn project(cwd: &Path) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .current_dir(cwd)
        .output()
        .context("Cannot identify Git repository")?;
    let root = std::str::from_utf8(&output.stdout)
        .ok()
        .and_then(|s| s.strip_suffix('\n'))
        .map(Path::new)
        .filter(|p| output.status.success() && p.is_absolute())
        .and_then(|p| p.canonicalize().ok())
        .context("Expected a local Git checkout")?;
    Ok(Sha256::digest(root.as_os_str().as_encoded_bytes()).to_vec())
}

#[cfg(unix)]
async fn receive(
    label: &str,
    root: Option<&Path>,
    seen: &mut HashSet<String>,
) -> Result<(Arm, Session, Value)> {
    use std::{os::unix::fs::PermissionsExt, time::Duration};
    let dir = tempfile::Builder::new()
        .prefix("agora-field-")
        .rand_bytes(24)
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let socket = dir.path().join(label);
    let listener = tokio::net::UnixListener::bind(&socket)?;
    eprintln!(
        "In the idle {label} terminal within 3 minutes: /agora-measure {}",
        socket.display()
    );
    let (stream, _) = tokio::time::timeout(Duration::from_secs(180), listener.accept())
        .await
        .context("No measurement received")??;
    drop(listener);
    dir.close()?;
    let stream = stream.into_std()?;
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut arm = Arm::default();
    let (session, header) = Session::stream(stream, root, &mut arm, seen, true)?;
    Ok((arm, session, header))
}

impl Attempt {
    fn identify(&self, header: &Value) -> Result<()> {
        let stamp = &header["timestamp"];
        let started = stamp
            .as_i64()
            .and_then(DateTime::from_timestamp_millis)
            .or_else(|| {
                DateTime::parse_from_rfc3339(stamp.as_str()?)
                    .ok()
                    .map(|d| d.to_utc())
            })
            .context("Expected an omp session timestamp")?;
        ensure!(
            started.timestamp_millis() >= self.opened
                && started.timestamp_millis() <= agora::now()
                && started.with_timezone(&Local).date_naive().to_string() == self.day,
            "Use fresh sessions opened after registration on that local working day"
        );
        let cwd = Path::new(
            header["cwd"]
                .as_str()
                .context("Expected a session directory")?,
        );
        ensure!(
            cwd.is_absolute() && project(cwd)? == self.project,
            "Wrong session repository"
        );
        Ok(())
    }

    async fn finish(
        &self,
        pool: &SqlitePool,
        baseline: Option<PathBuf>,
        trial: Option<PathBuf>,
        live: bool,
        root: Option<&Path>,
    ) -> Result<Value> {
        check_root(root)?;
        let mut input = Vec::new();
        io::stdin().lock().take(8193).read_to_end(&mut input)?;
        ensure!(input.len() <= 8192, "Oversized review");
        let review: Review = serde_json::from_slice(&input)
            .ok()
            .context("Invalid review. Use memory field form, without extra fields or prose")?;
        let mut seen = HashSet::new();
        let mut identities = Vec::new();
        let mut arms = [None, None];
        let mut sessions = [None, None];
        for (index, (label, file, observation)) in [
            ("baseline", baseline, &review.baseline),
            ("trial", trial, &review.trial),
        ]
        .into_iter()
        .enumerate()
        {
            ensure!(
                observation.recovered() || observation.miss.is_some(),
                "Review decision, evidence, owner and next step or classify the miss"
            );
            let (arm, session, header) = if live {
                #[cfg(not(unix))]
                anyhow::bail!("Live measurement requires Unix");
                #[cfg(unix)]
                receive(label, root, &mut seen).await?
            } else if let Some(file) = file {
                let mut arm = Arm::default();
                let (session, header) =
                    Session::read(&file, root, &mut arm, &mut seen).context(label)?;
                (arm, session, header)
            } else {
                ensure!(
                    observation.miss.is_some(),
                    "Classify each missing session with miss"
                );
                continue;
            };
            ensure!(
                !session.child
                    && header["forkTrigger"].is_null()
                    && header["parentSession"].is_null(),
                "Use independent top-level sessions"
            );
            self.identify(&header)?;
            identities.push(Sha256::digest(header["id"].as_str().unwrap()).to_vec());
            arms[index] = Some(arm);
            sessions[index] = Some(session);
        }
        let [baseline, trial] = arms;
        let [a, b] = sessions;
        let alignment = a.zip(b).map(|(a, b)| Alignment::new(&a, &b));
        let result = ResultRow {
            review,
            baseline,
            trial,
            alignment,
        };
        let encoded = serde_json::to_string(&result)?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let updated = sqlx::query("UPDATE memory_field SET result=? WHERE id=? AND result IS NULL")
            .bind(&encoded)
            .bind(&self.id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if updated == 0 {
            let same: bool = sqlx::query_scalar("SELECT result=? FROM memory_field WHERE id=?")
                .bind(encoded)
                .bind(&self.id)
                .fetch_one(&mut *tx)
                .await?;
            let saved: Vec<Vec<u8>> = sqlx::query_scalar(
                "SELECT digest FROM memory_field_sessions WHERE attempt=? ORDER BY position",
            )
            .bind(&self.id)
            .fetch_all(&mut *tx)
            .await?;
            ensure!(
                same && saved == identities,
                "Attempt already closed with different evidence"
            );
        } else {
            for (position, digest) in identities.into_iter().enumerate() {
                let added = sqlx::query(
                    "INSERT INTO memory_field_sessions VALUES(?,?,?) ON CONFLICT DO NOTHING",
                )
                .bind(digest)
                .bind(&self.id)
                .bind(position as i64)
                .execute(&mut *tx)
                .await?
                .rows_affected();
                ensure!(
                    added == 1,
                    "A session was already counted in another attempt"
                );
            }
        }
        tx.commit().await?;
        Ok(
            json!({"id":self.id,"day":self.day,"alignment":result.alignment,"vault_observed":result.trial.as_ref().map(|a| a.context.vault_observed())}),
        )
    }
}

impl Field {
    pub(in crate::cli::memory) fn writes(&self) -> bool {
        matches!(self, Self::Start | Self::Finish { .. })
    }

    pub(in crate::cli::memory) async fn run(
        self,
        pool: &SqlitePool,
        nonce: Option<String>,
    ) -> Result<Value> {
        match self {
            Self::Form => Ok(json!(Review::default())),
            Self::Start => {
                let project = project(Path::new("."))?;
                let now = Local::now();
                let day = now.date_naive().to_string();
                let nonce = nonce.map(|s| Sha256::digest(s).to_vec());
                let (id, day): (String, String) = sqlx::query_as(
                    "INSERT INTO memory_field(id,nonce,project,day,opened) VALUES(?,?,?,?,?)
                     ON CONFLICT(nonce) DO UPDATE SET nonce=excluded.nonce WHERE project=excluded.project AND day=excluded.day
                     RETURNING id,day")
                    .bind(agora::id()).bind(nonce).bind(project).bind(day).bind(now.timestamp_millis())
                    .fetch_optional(pool).await?.context("Nonce reused on a different day or repository")?;
                Ok(json!({"id":id,"day":day}))
            }
            Self::Finish {
                id,
                baseline,
                trial,
                live,
                kb_root,
            } => {
                let attempt: Attempt = sqlx::query_as("SELECT * FROM memory_field WHERE id=?")
                    .bind(id)
                    .fetch_optional(pool)
                    .await?
                    .context("Unknown attempt")?;
                attempt
                    .finish(pool, baseline, trial, live, kb_root.as_deref())
                    .await
            }
            Self::Report { details } => {
                let rows = sqlx::query_as("SELECT * FROM memory_field ORDER BY opened,id")
                    .fetch_all(pool)
                    .await?;
                report::evaluate(&rows, details)
            }
        }
    }
}
