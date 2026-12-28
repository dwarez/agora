mod context;
mod metrics;
mod session;
#[cfg(test)]
mod tests;

use std::{collections::HashSet, path::PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};

use context::ContextUsage;
use metrics::Metrics;
use session::Session;

#[derive(clap::Args)]
pub(in crate::cli) struct Usage {
    /// A fresh omp v3 session JSONL file. Repeat in matching task order.
    #[arg(long, required = true, value_name = "PATH")]
    baseline: Vec<PathBuf>,
    /// The corresponding trial session. Repeat once per baseline.
    #[arg(long, required = true, value_name = "PATH")]
    trial: Vec<PathBuf>,
    /// Count direct read/grep/glob calls under this absolute path. Never opens it.
    #[arg(long, value_name = "PATH")]
    kb_root: Option<PathBuf>,
}

#[derive(Default, Serialize)]
struct Arm {
    first_request: Metrics,
    later_requests: Metrics,
    side_requests: Metrics,
    task_rollups: Metrics,
    total: Metrics,
    after_retrieval: Metrics,
    after_repeated_brief: Metrics,
    context: ContextUsage,
}

impl Usage {
    pub(super) fn run(self) -> Result<Value> {
        let pairs = self.baseline.len();
        ensure!(
            pairs > 0 && pairs == self.trial.len(),
            "Supply equal numbers of --baseline and --trial sessions in matching order"
        );
        let root = self.kb_root.as_deref();
        if let Some(path) = root {
            ensure!(
                path.is_absolute()
                    && path.parent().is_some()
                    && !path
                        .components()
                        .any(|c| c == std::path::Component::ParentDir),
                "Use an absolute --kb-root directory below the filesystem root without .."
            );
        }
        let mut baseline = Arm::default();
        let mut trial = Arm::default();
        let mut seen = HashSet::new();
        let mut child_sessions = None;
        let mut mismatches = 0;
        let mut unknown = 0;
        let mut side_mismatches = 0;
        let mut side_unknown = 0;
        for (index, (a, b)) in self.baseline.iter().zip(&self.trial).enumerate() {
            let a = Session::read(a, root, &mut baseline, &mut seen)
                .with_context(|| format!("Baseline session {}", index + 1))?;
            let b = Session::read(b, root, &mut trial, &mut seen)
                .with_context(|| format!("Trial session {}", index + 1))?;
            ensure!(
                a.child == b.child && *child_sessions.get_or_insert(a.child) == a.child,
                "Compare subagents separately; parent task results already include their usage"
            );
            if a.models.len() > 1
                || b.models.len() > 1
                || (!a.models.is_empty() && !b.models.is_empty() && a.models != b.models)
            {
                mismatches += 1;
            } else if a.unknown_model || b.unknown_model {
                unknown += 1;
            }
            if a.unknown_side_model || b.unknown_side_model {
                side_unknown += 1;
            } else if a.side_models != b.side_models {
                side_mismatches += 1;
            }
        }
        let matched = if mismatches > 0 {
            Some(false)
        } else if unknown > 0 {
            None
        } else {
            Some(true)
        };
        Ok(json!({
            "pairs": pairs,
            "model_match": matched,
            "model_mismatch_pairs": mismatches,
            "unknown_model_pairs": unknown,
            "side_model_set_mismatch_pairs": side_mismatches,
            "unknown_side_model_pairs": side_unknown,
            "trial_minus_baseline": {
                "first_request": trial.first_request.delta(&baseline.first_request),
                "later_requests": trial.later_requests.delta(&baseline.later_requests),
                "total": trial.total.delta(&baseline.total),
            },
            "baseline": baseline,
            "trial": trial,
            "scope": {
                "turns": "First assistant request per file vs subsequent requests, including tool loops. Model match requires one common provider/model per pair, including recorded upstream routing.",
                "total": "All persisted assistant and side model usage plus reported task rollups. Child model identities and unrecorded spend are not inferred. Costs are omp USD estimates, not invoices.",
                "context": "Stored text only (Unicode scalars, UTF-8 bytes). Repeats are later briefs of the same kind in one file. Routed snapshots are saved prompt blocks, not per-request injections.",
                "retrieval": "Explicit memory and thread tools plus absolute read/grep/glob under --kb-root. No shell or eval inference. After-* are overlapping next-request subsets; isolated briefing and retrieval tokens and costs are unknown.",
                "unknown": "Null means unavailable or incomplete, not zero. Duration and TTFT are request sums in ms, not elapsed session time."
            }
        }))
    }
}
