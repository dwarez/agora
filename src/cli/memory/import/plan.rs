use super::{
    Import,
    scan::{Source, Tree},
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(sqlx::FromRow, Serialize)]
pub(super) struct Current {
    pub id: String,
    pub revision: i64,
    pub path: String,
    pub kind: String,
    pub deleted: bool,
    pub actor: String,
    pub origin: Option<String>,
    pub source: String,
    missing: bool,
}

pub(super) async fn current(db: &mut agora::Db, collection: &str) -> Result<Vec<Current>> {
    Ok(sqlx::query_as(
        "SELECT m.id,m.revision,m.path,m.kind,m.deleted,m.actor,i.origin,
            COALESCE(CASE WHEN i.actor='owner:import-local' THEN json_extract(i.meta,'$.import_review.path') END,i.path,m.path) AS source,
            COALESCE(i.actor='owner:import-local' AND json_extract(i.meta,'$.import_review.missing'),0) AS missing
         FROM memory m LEFT JOIN memory i ON i.seq=(
            SELECT seq FROM memory WHERE id=m.id AND actor IN ('owner:import','owner:import-local') ORDER BY revision DESC LIMIT 1
         ) WHERE m.thread IS NULL AND m.collection=? AND m.current=1 ORDER BY m.id"
    ).bind(collection).fetch_all(db).await?)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Action {
    Add,
    Update,
    Rename,
    Restore,
    Delete,
    KeepLocal,
    Unchanged,
    Local,
    Missing,
    Conflict,
    Occupied,
}

#[derive(Serialize)]
pub(super) struct Step<'a> {
    pub previous: Option<&'a Current>,
    pub action: Action,
}

pub(super) type Plan<'a> = BTreeMap<&'a str, Step<'a>>;

fn choose(args: &Import, path: &str, file: Option<&Source>, prior: Option<&Current>) -> Action {
    use Action::*;
    let Some(old) = prior else { return Add };
    let take = args.take_source.iter().any(|p| p == path);
    let keep = args.keep_local.iter().any(|p| p == path);
    let local = old.actor != "owner:import";
    if let Some(file) = file {
        let same = old.origin.as_ref() == Some(&file.sha256) && old.source == path && !old.missing;
        if same && !local && !old.deleted {
            return Unchanged;
        }
        if same && local && !take {
            return Local;
        }
    } else {
        if !args.delete_missing {
            return Missing;
        }
        if old.missing && !take {
            return Local;
        }
    }
    if local && !take {
        return if keep { KeepLocal } else { Conflict };
    }
    if file.is_none() {
        Delete
    } else if old.deleted {
        Restore
    } else if old.path != path {
        Rename
    } else {
        Update
    }
}

fn covered(args: &Import, tree: &Tree, path: &str) -> bool {
    !args.excluded(path)
        && !std::path::Path::new(path)
            .ancestors()
            .any(|p| tree.excluded.contains_key(p.to_str().unwrap()))
}

pub(super) fn build<'a>(args: &Import, tree: &'a Tree, rows: &'a [Current]) -> Result<Plan<'a>> {
    let occupied: BTreeMap<_, _> = rows
        .iter()
        .filter(|r| !r.deleted)
        .map(|r| (r.path.as_str(), r.id.as_str()))
        .collect();
    let mut tracked = BTreeMap::new();
    for row in rows {
        ensure!(
            tracked.insert(row.source.as_str(), row).is_none(),
            "Ambiguous import history for {}",
            row.source
        );
    }
    let mut missing: BTreeMap<_, _> = tracked
        .iter()
        .filter_map(|(&path, &r)| {
            (!r.deleted
                && r.origin.is_some()
                && !tree.files.contains_key(path)
                && covered(args, tree, path))
            .then_some((path, r))
        })
        .collect();
    let mut moves = BTreeMap::new();
    for rename in &args.rename {
        let (old, new) = rename.split_once('=').context("Use --rename OLD=NEW")?;
        let prior = missing
            .remove(old)
            .context("Rename source must be a missing, previously imported file")?;
        let (new, _) = tree
            .files
            .get_key_value(new)
            .context("Rename destination must exist in the selection")?;
        ensure!(
            !tracked.contains_key(new.as_str()) && moves.insert(new.as_str(), prior).is_none(),
            "Rename destination already tracked: {new}"
        );
    }
    let mut candidates: BTreeMap<&str, Option<&Current>> = BTreeMap::new();
    for &old in missing.values() {
        candidates
            .entry(old.origin.as_deref().unwrap())
            .and_modify(|c| *c = None)
            .or_insert(Some(old));
    }
    let mut fresh = BTreeMap::new();
    for (path, file) in &tree.files {
        if !tracked.contains_key(path.as_str()) && !moves.contains_key(path.as_str()) {
            fresh
                .entry(file.sha256.as_str())
                .and_modify(|c| *c = None)
                .or_insert(Some(path.as_str()));
        }
    }
    for (hash, path) in fresh {
        if let (Some(new), Some(Some(old))) = (path, candidates.get(hash)) {
            moves.insert(new, *old);
            missing.remove(old.source.as_str());
        }
    }
    let mut plan = Plan::new();
    for (path, file) in &tree.files {
        let previous = tracked
            .get(path.as_str())
            .or_else(|| moves.get(path.as_str()))
            .copied();
        let mut action = choose(args, path, Some(file), previous);
        if occupied
            .get(path.as_str())
            .is_some_and(|id| previous.is_none_or(|old| old.id != *id))
            && !matches!(action, Action::Local | Action::KeepLocal)
        {
            action = Action::Occupied;
        }
        plan.insert(path, Step { previous, action });
    }
    for (path, old) in missing {
        plan.insert(
            path,
            Step {
                previous: Some(old),
                action: choose(args, path, None, Some(old)),
            },
        );
    }
    let mut resolved = BTreeSet::new();
    for path in args.take_source.iter().chain(&args.keep_local) {
        ensure!(resolved.insert(path), "Resolve {path} only once");
        let step = plan
            .get(path.as_str())
            .context("Resolution path not in plan")?;
        ensure!(
            step.previous.is_some_and(|old| old.actor != "owner:import")
                && step.action != Action::Missing,
            "Resolution must name a local change; deleting a missing source also requires --delete-missing"
        );
    }
    Ok(plan)
}
