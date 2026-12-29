mod context;
pub(super) mod field;
mod metrics;
mod session;
#[cfg(test)]
mod tests;
mod workload;

use std::{collections::HashSet, path::PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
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

#[derive(Default, Deserialize, Serialize)]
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

#[derive(Deserialize, Serialize)]
struct Alignment {
    task_match: Option<bool>,
    model_match: Option<bool>,
    side_model_set_match: Option<bool>,
    usage_comparable: bool,
    cost_comparable: bool,
}

impl Alignment {
    fn new(a: &Session, b: &Session) -> Self {
        let model_match = if a.models.len() > 1
            || b.models.len() > 1
            || (!a.models.is_empty() && !b.models.is_empty() && a.models != b.models)
        {
            Some(false)
        } else {
            (!a.unknown_model && !b.unknown_model).then_some(true)
        };
        let side_model_set_match = (!a.unknown_side_model && !b.unknown_side_model)
            .then(|| a.side_models == b.side_models);
        let task_match = a.workload.matches(&b.workload);
        let usage_comparable = task_match == Some(true)
            && model_match == Some(true)
            && side_model_set_match == Some(true)
            && a.comparable()
            && b.comparable();
        Self {
            task_match,
            model_match,
            side_model_set_match,
            usage_comparable,
            cost_comparable: usage_comparable && a.total.priced() && b.total.priced(),
        }
    }
}

fn check_root(root: Option<&std::path::Path>) -> Result<()> {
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
    Ok(())
}

impl Usage {
    pub(super) fn run(self) -> Result<Value> {
        let pairs = self.baseline.len();
        ensure!(
            pairs > 0 && pairs == self.trial.len(),
            "Supply equal numbers of --baseline and --trial sessions in matching order"
        );
        let root = self.kb_root.as_deref();
        check_root(root)?;
        let mut baseline = Arm::default();
        let mut trial = Arm::default();
        let mut seen = HashSet::new();
        let mut child_sessions = None;
        let mut mismatches = 0;
        let mut unknown = 0;
        let mut side_mismatches = 0;
        let mut side_unknown = 0;
        let mut comparisons = Vec::with_capacity(pairs);
        let mut usage_comparable = true;
        let mut cost_comparable = true;
        for (index, (a, b)) in self.baseline.iter().zip(&self.trial).enumerate() {
            let (a, _) = Session::read(a, root, &mut baseline, &mut seen)
                .with_context(|| format!("Baseline session {}", index + 1))?;
            let (b, _) = Session::read(b, root, &mut trial, &mut seen)
                .with_context(|| format!("Trial session {}", index + 1))?;
            ensure!(
                a.child == b.child && *child_sessions.get_or_insert(a.child) == a.child,
                "Compare subagents separately; parent task results already include their usage"
            );
            let Alignment {
                task_match,
                model_match,
                side_model_set_match: side_match,
                usage_comparable: comparable,
                cost_comparable: priced,
            } = Alignment::new(&a, &b);
            mismatches += usize::from(model_match == Some(false));
            unknown += usize::from(model_match.is_none());
            side_mismatches += usize::from(side_match == Some(false));
            side_unknown += usize::from(side_match.is_none());
            usage_comparable &= comparable;
            cost_comparable &= priced;
            comparisons.push(json!({
                "pair": index + 1,
                "baseline": a.summary(),
                "trial": b.summary(),
                "turn_count_match": (a.workload.turns() > 0 && b.workload.turns() > 0)
                    .then_some(a.workload.turns() == b.workload.turns()),
                "task_match": task_match,
                "model_match": model_match,
                "side_model_set_match": side_match,
                "usage_comparable": comparable,
                "cost_comparable": priced,
                "trial_minus_baseline": b.total.delta(&a.total, priced),
            }));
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
            "comparison": {
                "usage_comparable": usage_comparable,
                "cost_comparable": cost_comparable,
                "task_quality_verified": false,
                "pairs": comparisons,
            },
            "trial_minus_baseline": {
                "first_request": trial.first_request.delta(&baseline.first_request, cost_comparable),
                "later_requests": trial.later_requests.delta(&baseline.later_requests, cost_comparable),
                "after_retrieval": trial.after_retrieval.delta(&baseline.after_retrieval, cost_comparable),
                "after_repeated_brief": trial.after_repeated_brief.delta(&baseline.after_repeated_brief, cost_comparable),
                "context": trial.context.delta(&baseline.context),
                "total": trial.total.delta(&baseline.total, cost_comparable),
            },
            "baseline": baseline,
            "trial": trial,
            "scope": {
                "turns": "Compare ordered, non-synthetic user inputs, not assistant request counts. The first assistant request resets per file; later requests include tool loops. Model match covers the primary provider/model and recorded upstream route and service tier.",
                "comparison": "Usage comparison requires the same recorded text tasks, matching primary and side models, completed sessions and complete token counts. Missing, rewritten or non-text tasks are unverifiable. Task rollups count toward totals but cannot verify child model histories. Check task quality and equivalent working conditions separately.",
                "pricing": "USD deltas require comparable usage and a positive estimate on every record without missing billing flags. Aggregate eligibility requires every pair. Raw arm totals and other differences are descriptive, not proof of savings.",
                "total": "All persisted assistant and side model usage plus reported task rollups. Child model identities and unrecorded spend are not inferred. Costs are omp USD estimates, not invoices.",
                "context": "Stored text only (Unicode scalars, UTF-8 bytes). Repeats are later briefs of the same kind in one file. Routed snapshots are saved prompt blocks, not per-request injections.",
                "retrieval": "Explicit memory and thread tools plus absolute read/grep/glob under --kb-root. No shell or eval inference. After-* are overlapping next-request subsets; isolated briefing and retrieval tokens and costs are unknown.",
                "unknown": "Null means unavailable or incomplete, not zero. Duration and TTFT are request sums in ms, not elapsed session time."
            }
        }))
    }
}
