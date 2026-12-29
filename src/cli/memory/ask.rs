use super::Client;
use anyhow::{Context, Result, ensure};
use clap::Args;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

#[derive(Args)]
pub(in crate::cli) struct Ask {
    /// A natural-language question, up to 256 UTF-8 bytes
    question: String,
    /// Absolute path to a trusted local reader environment, not a Hub ID or URL
    #[arg(long)]
    reader: PathBuf,
    #[arg(long)]
    collection: Option<String>,
    /// With --thread: current (default), a source thread ID, or all authorized threads
    #[arg(long, conflicts_with = "collection")]
    scope: Option<String>,
    #[arg(long)]
    kind: Option<String>,
    #[arg(long)]
    day: Option<String>,
}

#[derive(Deserialize)]
struct Score {
    index: usize,
    margin: f64,
    tokens: u64,
}

fn evidence(mut items: Vec<Value>, score: Option<Score>) -> Result<Value> {
    let candidates = items.len();
    let mut result = json!({"items":[],"candidates":candidates,"reader_tokens":0,"abstained":true});
    let Some(score) = score else {
        result["reason"] = json!("No matching passage in this scope");
        return Ok(result);
    };
    ensure!(
        score.index < candidates && score.margin.is_finite(),
        "Invalid local reader selection"
    );
    result["reader_tokens"] = score.tokens.into();
    if score.margin < 0.0 {
        result["reason"] = json!("Insufficient evidence in the best matching passage");
    } else {
        result["abstained"] = false.into();
        result["reason"] = json!("Local relevance and support match. Verify the cited passage.");
        result["items"] = Value::Array(vec![items.swap_remove(score.index)]);
    }
    Ok(result)
}

impl Ask {
    pub(super) async fn run(self, client: &Client, thread: Option<String>) -> Result<Value> {
        let question = self.question.trim();
        ensure!(
            !question.is_empty() && question.len() <= 256,
            "Expected a question of 1..256 UTF-8 bytes"
        );
        ensure!(
            self.reader.is_absolute(),
            "Use an absolute path to the trusted reader environment"
        );
        let python = self.reader.join("bin/python");
        ensure!(
            python.is_file(),
            "Reader environment not installed. See docs/CLI.md for offline setup"
        );
        let mut request = json!({"thread":thread,"scope":self.scope,"collection":self.collection,"kind":self.kind,"day":self.day,
            "query":question,"passages":true,"brief":true,"limit":12});
        request.as_object_mut().unwrap().retain(|_, v| !v.is_null());
        let mut response = client.request("memory_search", request).await?;
        let Value::Array(items) = response["items"].take() else {
            anyhow::bail!("Missing memory search results")
        };
        ensure!(
            response["passages"] == true,
            "Upgrade the local Agora service for passage search"
        );
        if items.is_empty() {
            return evidence(items, None);
        }
        let passages: Vec<_> = items
            .iter()
            .map(|item| (&item["path"], &item["snippet"]))
            .collect();
        let input = serde_json::to_vec(&(question, passages))?;
        let output = timeout(Duration::from_secs(15), async {
            let mut child = Command::new(python)
                .args([
                    "-I",
                    "-B",
                    "-c",
                    include_str!("../../../adapters/reader/score.py"),
                ])
                .env_clear()
                .env("TOKENIZERS_PARALLELISM", "false")
                .current_dir(&self.reader)
                .kill_on_drop(true)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .context("Cannot start the trusted local reader")?;
            child.stdin.take().unwrap().write_all(&input).await?;
            child
                .wait_with_output()
                .await
                .context("Cannot read the local score")
        })
        .await
        .context("Local reader timed out")??;
        ensure!(
            output.status.success(),
            "Local reader failed. Check its pinned models and runtime. No evidence selected."
        );
        let score =
            serde_json::from_slice(&output.stdout).context("Invalid local reader output")?;
        evidence(items, Some(score))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncertain_results_never_disclose_the_near_miss_as_evidence() -> Result<()> {
        let candidates = || {
            vec![
                json!({"snippet":"other client"}),
                json!({"id":"current","revision":4,"snippet":"Selected supporting text"}),
            ]
        };
        let score = |index, margin| {
            Some(Score {
                index,
                margin,
                tokens: 127,
            })
        };
        let miss = evidence(candidates(), score(1, -8.0))?;
        assert_eq!(miss["abstained"], true);
        assert_eq!(miss["items"], json!([]));
        assert!(!miss.to_string().contains("Selected supporting text"));
        let hit = evidence(candidates(), score(1, 4.0))?;
        assert_eq!(hit["items"], json!([candidates()[1]]));
        assert_eq!(hit["reader_tokens"], 127);
        assert!(evidence(candidates(), score(2, 1.0)).is_err());
        Ok(())
    }
}
