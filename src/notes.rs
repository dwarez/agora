use crate::cli::client::Client;
use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Subcommand)]
pub(crate) enum Notes {
    /// Preview a Markdown excerpt. Only --share records it as a new shared fact.
    Import {
        file: PathBuf,
        key: String,
        /// Inclusive one-based line range, e.g. 10-17
        #[arg(long)]
        lines: Option<String>,
        #[arg(long)]
        share: bool,
    },
    /// Write current shared facts and citations to stdout, excluding messages and traces
    Export,
}

fn excerpt(input: &str, range: Option<&str>) -> Result<String> {
    let value = if let Some(spec) = range {
        let (first, last) = spec.split_once('-').context("Use --lines START-END")?;
        let (first, last) = (first.parse::<usize>()?, last.parse::<usize>()?);
        ensure!(
            first > 0 && first <= last && last <= input.lines().count(),
            "Line range outside file"
        );
        input
            .lines()
            .skip(first - 1)
            .take(last - first + 1)
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        input.to_owned()
    };
    let value = value.trim();
    ensure!(
        !value.is_empty() && value.len() <= 4096,
        "Select 1 to 4096 bytes of text with --lines START-END"
    );
    Ok(value.to_owned())
}

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().context("Malformed fact from service")
}

fn quoted(out: &mut impl Write, s: &str) -> Result<()> {
    let width = s
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default()
        + 1;
    let fence = "`".repeat(width.max(3));
    writeln!(out, "{fence}text\n{s}\n{fence}\n")?;
    Ok(())
}

impl Notes {
    pub(crate) async fn run(
        self,
        url: &str,
        home: Option<&Path>,
        thread: Option<String>,
    ) -> Result<()> {
        let scope = || {
            thread
                .as_deref()
                .context("Choose a thread with --thread or AGORA_THREAD")
        };
        let client = || Client::new(url)?.authenticate(home);
        match self {
            Self::Import {
                file,
                key,
                lines,
                share,
            } => {
                ensure!(
                    file.extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case("md")),
                    "Choose a Markdown file"
                );
                ensure!(file.is_file(), "Expected a regular file");
                let content = fs::read_to_string(&file)?;
                let value = excerpt(&content, lines.as_deref())?;
                let mut source = file
                    .file_name()
                    .context("Missing file name")?
                    .to_string_lossy()
                    .to_string();
                if let Some(lines) = lines {
                    source.push(':');
                    source.push_str(&lines);
                }
                let mut data = json!({"key":key,"value":value,"source":source});
                if share {
                    data["thread"] = json!(scope()?);
                    data = client()?.request("remember", data).await?;
                }
                println!("{}", serde_json::to_string_pretty(&data)?);
            }
            Self::Export => {
                let client = client()?;
                let mut query = json!({"thread":scope()?,"query":""});
                let mut out = BufWriter::new(std::io::stdout());
                writeln!(out, "# Agora shared knowledge\n")?;
                loop {
                    let page = client.request("search", query.clone()).await?;
                    let facts = page["facts"].as_array().context("Missing facts")?;
                    let Some(last) = facts.last() else { break };
                    for fact in facts {
                        let key = field(fact, "key")?;
                        let revision = fact["revision"].as_i64().context("Missing revision")?;
                        writeln!(out, "## Revision {revision}\n")?;
                        quoted(&mut out, key)?;
                        quoted(&mut out, field(fact, "value")?)?;
                        if let Some(source) = fact["source"].as_str() {
                            writeln!(out, "Source:\n")?;
                            quoted(&mut out, source)?;
                        }
                    }
                    query["before"] = last["id"].clone();
                }
                out.flush()?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excerpts_never_include_adjacent_private_lines() {
        let input = "private\r\nline 2\r\nline 3\r\nprivate";
        assert_eq!(excerpt(input, Some("2-3")).unwrap(), "line 2\nline 3");
        for range in ["0-2", "3-2", "3-5"] {
            assert!(excerpt(input, Some(range)).is_err())
        }
    }
}
