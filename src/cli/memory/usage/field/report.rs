use super::{Attempt, Miss, Observation, ResultRow};
use crate::cli::memory::usage::{Arm, Metrics};
use anyhow::Result;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

fn median(values: &mut [u32]) -> Option<f64> {
    values.sort_unstable();
    let last = values.len().checked_sub(1)?;
    Some((f64::from(values[last / 2]) + f64::from(values[values.len() / 2])) / 2.0)
}

#[derive(Default, Serialize)]
struct Side {
    sessions: usize,
    total: Metrics,
    first_request: Metrics,
    later_requests: Metrics,
    side_requests: Metrics,
    task_rollups: Metrics,
    recovered: usize,
    without_relay: usize,
    decision: usize,
    evidence: usize,
    owner: usize,
    next: usize,
    mandatory_rules: usize,
    journal_complete: usize,
    relays: u64,
    relay_observations: usize,
    misses: BTreeMap<Miss, usize>,
    #[serde(skip)]
    catchup: Vec<u32>,
    #[serde(skip)]
    lookup: Vec<u32>,
    #[serde(skip)]
    initial: Vec<u32>,
}

impl Side {
    fn add(&mut self, o: &Observation, arm: Option<&Arm>, comparable: bool) -> Result<()> {
        if let Some(arm) = arm {
            self.sessions += 1;
            self.total.add(arm.total)?;
            self.first_request.add(arm.first_request)?;
            for (dest, source) in [
                (&mut self.later_requests, arm.later_requests),
                (&mut self.side_requests, arm.side_requests),
                (&mut self.task_rollups, arm.task_rollups),
            ] {
                if source.records > 0 {
                    dest.add(source)?;
                }
            }
        }
        self.decision += usize::from(o.decision == Some(true));
        self.evidence += usize::from(o.evidence == Some(true));
        self.owner += usize::from(o.owner == Some(true));
        self.next += usize::from(o.next == Some(true));
        self.mandatory_rules += usize::from(o.mandatory_rules == Some(true));
        self.journal_complete += usize::from(o.journal_complete == Some(true));
        self.lookup.extend(o.human_lookup_ms);
        self.initial
            .extend(o.initial_memory_tokens.map(|n| n.get()));
        if let Some(n) = o.relays {
            self.relays += u64::from(n);
            self.relay_observations += 1;
        }
        if let Some(reason) = &o.miss {
            *self.misses.entry(*reason).or_default() += 1;
        }
        if comparable && o.recovered() {
            self.recovered += 1;
            self.without_relay += usize::from(o.relays == Some(0));
            self.catchup.extend(o.catchup_ms.map(|n| n.get()));
        }
        Ok(())
    }

    fn summary(&mut self) -> Value {
        let mut out = json!(self);
        out["catchup_ms"] = json!({"n":self.catchup.len(),"median":median(&mut self.catchup)});
        out["human_lookup_ms"] = json!({"n":self.lookup.len(),"median":median(&mut self.lookup)});
        out["initial_memory_tokens"] = json!({"n":self.initial.len(),"median":median(&mut self.initial),
            "below_1000":self.initial.iter().filter(|&&n| n<1000).count(),
            "above_2000":self.initial.iter().filter(|&&n| n>2000).count()});
        out
    }
}

impl ResultRow {
    fn comparable(&self) -> bool {
        self.alignment.as_ref().is_some_and(|a| a.usage_comparable)
            && self.review.independent == Some(true)
            && self.review.equivalent_conditions == Some(true)
            && self.review.no_vault == Some(true)
            && self
                .baseline
                .as_ref()
                .is_some_and(|arm| arm.context.vault_observed() && !arm.context.private_brief())
            && self
                .trial
                .as_ref()
                .is_some_and(|arm| arm.context.private_brief() && !arm.context.vault_observed())
    }
}

pub(super) fn evaluate(rows: &[Attempt], details: bool) -> Result<Value> {
    let n = rows.len();
    let mut baseline = Side::default();
    let mut trial = Side::default();
    let mut days = BTreeMap::new();
    let mut roots = HashMap::new();
    let mut pending = Vec::new();
    let mut pairs = 0;
    let mut priced = 0;
    let mut incidents = 0;
    let mut safety_checked = 0;
    let mut correction = 0;
    let mut blocked = 0;
    let mut replacement = 0;
    let mut fresh = 0;
    let mut offline = 0;
    let mut attempts = Vec::new();
    for row in rows {
        let index = roots.len() + 1;
        let (root, count) = roots.entry(&row.project).or_insert((index, 0usize));
        let comparable = row.result.as_ref().is_some_and(|r| r.comparable());
        if details {
            attempts.push(json!({"id":row.id,"day":row.day,"root":root,"comparable":comparable,"result":row.result}));
        }
        let Some(r) = &row.result else {
            pending.push(json!({"id":row.id,"day":row.day,"root":root}));
            continue;
        };
        let obs = &r.review;
        if let Some(seen) = &obs.incidents {
            safety_checked += 1;
            incidents += seen.len();
        }
        baseline.add(&obs.baseline, r.baseline.as_ref(), comparable)?;
        trial.add(&obs.trial, r.trial.as_ref(), comparable)?;
        if comparable {
            pairs += 1;
            *count += 1;
            *days.entry(&row.day).or_insert(0usize) += 1;
            priced += usize::from(r.alignment.as_ref().is_some_and(|a| a.cost_comparable));
            if obs.trial.recovered() {
                correction += usize::from(obs.correction == Some(true));
                blocked += usize::from(obs.blocked_task == Some(true));
                replacement += usize::from(obs.replacement == Some(true));
                fresh += usize::from(obs.fresh_agent == Some(true));
                offline += usize::from(obs.offline == Some(true));
            }
        }
    }
    let repositories: BTreeMap<_, _> = roots
        .into_values()
        .filter(|(_, count)| *count > 0)
        .collect();
    let all = n > 0 && n == pairs;
    let cost = trial.total.delta(&baseline.total, all && priced == n);
    let relays_known = all && trial.relay_observations == n && baseline.relay_observations == n;
    let trial_summary = trial.summary();
    let catchup = trial_summary["catchup_ms"]["median"].as_f64();
    let gates = json!({
        "ten_pairs":pairs>=10,"five_working_days":days.len()>=5,"two_repositories":repositories.len()>=2,
        "all_attempts_comparable":all,
        "recovery_at_least_baseline":all && trial.recovered>=baseline.recovered,
        "decisions_at_least_baseline":all && trial.decision>=baseline.decision,
        "evidence_at_least_baseline":all && trial.evidence>=baseline.evidence,
        "correction":correction>0,"blocked_task":blocked>0,"replacement":replacement>0,
        "fresh_agent":fresh>0,"offline_recovery":offline>0,
        "independent_recovery_80pct":n>0 && trial.without_relay*5>=n*4,
        "fewer_relays":relays_known.then_some(trial.relays<baseline.relays),
        "median_under_two_minutes":catchup.filter(|_| trial.catchup.len()==trial.recovered).map(|ms| ms<120_000.0),
        "both_catchup_times_measured":all && baseline.catchup.len()==baseline.recovered && trial.catchup.len()==trial.recovered && baseline.recovered>0 && trial.recovered>0,
        "human_lookup_measured":all && baseline.lookup.len()==n && trial.lookup.len()==n,
        "mandatory_rules":all && baseline.mandatory_rules==n && trial.mandatory_rules==n,
        "journal_complete":all && baseline.journal_complete==n && trial.journal_complete==n,
        "no_incidents":if incidents>0 {Some(false)} else {(n>0 && safety_checked==n).then_some(true)},
        "initial_memory_in_target":(all && trial.initial.len()==n).then(||trial.initial.iter().all(|v| (1000..=2000).contains(v))),
        "lower_estimated_usd":cost["estimated_usd"].as_f64().map(|d| d<0.0),
    });
    let mut out = json!({
        "attempts":n,"pending":pending,"comparable_pairs":pairs,"priced_pairs":priced,
        "pairs_by_local_day":days,"pairs_by_repository":repositories,
        "incidents":incidents,"safety_reviews":safety_checked,
        "baseline":baseline.summary(),"trial":trial_summary,
        "trial_minus_baseline":if all {cost} else {Value::Null},"gates":gates,
        "scope":"All registered attempts are the denominator. Arm totals cover available sessions only. USD estimates, not invoices. Only comparable pairs count for coverage; scenario gates require recovery. Unknown is not a pass. Review quality, mandatory policy, next-day continuity, other consumers, rollback and owner approval separately. Never authorizes cutover."
    });
    if details {
        out["details"] = Value::Array(attempts);
    }
    Ok(out)
}
