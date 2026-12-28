mod metadata;
mod plan;
mod scan;
#[cfg(test)]
mod tests;

use agora::memory::{Document, append, validate_path};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use plan::{Action, Plan, Step};
use scan::{Source, Tree};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{SqlitePool, types::Json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(clap::Args, Serialize)]
pub(in crate::cli) struct Import {
    /// Local directory to preview. Never follows symlinks.
    directory: PathBuf,
    /// Private destination label, stable across imports
    #[arg(long)]
    collection: String,
    /// Skip a relative path or directory subtree (repeatable, no globs)
    #[arg(long, value_name = "PATH")]
    exclude: Vec<String>,
    /// Tombstone previously imported files now missing, excluding skipped paths
    #[arg(long)]
    delete_missing: bool,
    /// Match a missing file to its new path after a move and edit (repeatable)
    #[arg(long, value_name = "OLD=NEW")]
    rename: Vec<String>,
    /// Resolve a local edit in favor of the source at this relative path (repeatable)
    #[arg(long, value_name = "PATH")]
    take_source: Vec<String>,
    /// Keep a local edit and acknowledge the changed source at this path (repeatable)
    #[arg(long, value_name = "PATH")]
    keep_local: Vec<String>,
    /// Apply the reviewed plan with the same options and exact digest
    #[arg(long, value_name = "DIGEST")]
    #[serde(skip)]
    apply: Option<String>,
}

impl Import {
    fn excluded(&self, path: &str) -> bool {
        self.exclude
            .iter()
            .any(|prefix| Path::new(path).starts_with(prefix))
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.collection.len() <= 64
                && self
                    .collection
                    .starts_with(|c: char| c.is_ascii_alphanumeric())
                && self
                    .collection
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')),
            "Use a 1-64 character collection label starting with a letter or digit; only ASCII letters, digits, dot, dash and underscore"
        );
        for path in &self.exclude {
            validate_path(path.trim_end_matches('/'))?;
            ensure!(
                !path.contains(['*', '?']),
                "Use a relative exclusion path, not a glob"
            );
        }
        Ok(())
    }

    pub(super) async fn run(self, pool: &SqlitePool) -> Result<Value> {
        self.validate()?;
        let tree = Tree::scan(&self)?;
        let mut tx = if self.apply.is_some() {
            pool.begin_with("BEGIN IMMEDIATE").await?
        } else {
            pool.begin().await?
        };
        let rows = plan::current(&mut tx, &self.collection).await?;
        let plan = plan::build(&self, &tree, &rows)?;
        let mut hash = Sha256::new();
        serde_json::to_writer(
            &mut hash,
            &(
                "agora-private-import-1",
                std::path::absolute(&self.directory)?,
                &self,
                &rows,
                &plan,
                &tree.excluded,
                &tree.unsupported,
            ),
        )?;
        for file in tree.files.values() {
            serde_json::to_writer(&mut hash, &(&file.sha256, file.kind, &file.meta))?;
        }
        let digest = format!("{:x}", hash.finalize());
        if let Some(reviewed) = &self.apply {
            ensure!(
                reviewed == &digest,
                "Import plan changed; preview again before applying"
            );
            ensure!(
                !plan
                    .values()
                    .any(|s| matches!(s.action, Action::Conflict | Action::Occupied)),
                "Resolve local changes with --take-source or --keep-local, and move occupied destinations before applying"
            );
        }
        let mut result = report(&tree, &plan, &self.collection);
        if self.apply.is_some() {
            for ((path, step), item) in plan.iter().zip(result["items"].as_array_mut().unwrap()) {
                if let Some(doc) = self
                    .save(&mut tx, &tree, path, step)
                    .await
                    .with_context(|| format!("Cannot reconcile {path}"))?
                {
                    item["id"] = Value::String(doc.id);
                    item["revision"] = json!(doc.revision);
                }
            }
        }
        tx.commit().await?;
        result["applied"] = json!(self.apply.is_some());
        result["digest"] = Value::String(digest);
        Ok(result)
    }

    async fn save(
        &self,
        db: &mut agora::Db,
        tree: &Tree,
        path: &str,
        step: &Step<'_>,
    ) -> Result<Option<Document>> {
        if matches!(
            step.action,
            Action::Local | Action::Unchanged | Action::Missing
        ) {
            return Ok(None);
        }
        let previous = if let Some(old) = step.previous {
            Some(sqlx::query_as::<_, Document>("SELECT * FROM memory WHERE id=? AND revision=? AND current=1 AND thread IS NULL AND collection=?")
                .bind(&old.id).bind(old.revision).bind(&self.collection).fetch_one(&mut *db).await?)
        } else {
            None
        };
        let mut next = match step.action {
            Action::KeepLocal => {
                let mut doc = previous.as_ref().unwrap().clone();
                doc.actor = "owner:import-local".into();
                doc.meta["import_review"] =
                    json!({"path":path,"missing":!tree.files.contains_key(path)});
                doc
            }
            Action::Delete => {
                let old = previous.as_ref().unwrap();
                let mut doc = Document::new(path.into(), old.kind.clone(), String::new());
                doc.deleted = true;
                doc.actor = "owner:import".into();
                doc
            }
            Action::Add | Action::Update | Action::Restore | Action::Rename => {
                let src = &tree.files[path];
                let bytes = tree.content(path)?;
                let body = if src.kind == "attachment" {
                    STANDARD.encode(bytes)
                } else {
                    String::from_utf8(bytes)?
                };
                let mut doc = Document::new(path.into(), src.kind.into(), body);
                doc.actor = "owner:import".into();
                doc.meta = Json(src.meta.clone());
                doc
            }
            _ => unreachable!(),
        };
        next.collection.clone_from(&self.collection);
        next.origin = tree
            .files
            .get(path)
            .map(|s| s.sha256.clone())
            .or_else(|| step.previous.and_then(|p| p.origin.clone()));
        Ok(Some(append(db, previous.as_ref(), &next).await?))
    }
}

fn inventory(file: &Source) -> Value {
    let mut counts =
        json!({"frontmatter":file.meta["frontmatter"].as_object().map_or(0, |f| f.len())});
    for key in ["aliases", "paths", "repos", "links", "tags"] {
        counts[key] = json!(file.meta[key].as_array().map_or(0, Vec::len));
    }
    counts
}

fn report(tree: &Tree, plan: &Plan<'_>, collection: &str) -> Value {
    let mut names: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut actions = BTreeMap::<Action, usize>::new();
    let mut kinds = BTreeMap::<&str, usize>::new();
    let mut items = Vec::with_capacity(plan.len());
    for (&path, step) in plan {
        let mut item = json!({"path":path,"action":step.action});
        *actions.entry(step.action).or_default() += 1;
        if let Some(old) = step.previous {
            item["id"] = json!(old.id);
            item["revision"] = json!(old.revision);
            item["kind"] = json!(old.kind);
            item["previous_sha256"] = json!(old.origin);
            if old.path != path {
                item["previous_path"] = json!(old.path);
            }
        }
        if let Some(file) = tree.files.get(path) {
            let name = path.rsplit('/').next().unwrap().to_lowercase();
            names.entry(name).or_default().push(path);
            *kinds.entry(file.kind).or_default() += 1;
            item["kind"] = json!(file.kind);
            item["sha256"] = json!(file.sha256);
            item["bytes"] = json!(file.bytes);
            item["inventory"] = inventory(file);
        }
        items.push(item);
    }
    names.retain(|_, paths| paths.len() > 1);
    let mut result = json!({"collection": collection, "visibility":"private", "excluded":tree.excluded,
        "unsupported":tree.unsupported, "duplicates":names,
        "counts":{"files":tree.files.len(),"excluded":tree.excluded.len(),"unsupported":tree.unsupported.len(),"actions":actions,"kinds":kinds}});
    result["items"] = Value::Array(items);
    result
}
