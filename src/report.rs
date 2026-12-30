use crate::Error;
use anyhow::{Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, sync::LazyLock, time::Duration};

const DESTINATION: &str = "https://hf-dwarez-agora-reports.hf.space/v1/reports";

#[derive(Deserialize)]
struct Codes<'a> {
    #[serde(borrow)]
    categories: Vec<&'a str>,
    #[serde(borrow)]
    operations: Vec<&'a str>,
    #[serde(borrow)]
    failures: Vec<&'a str>,
    #[serde(borrow)]
    messages: std::collections::BTreeMap<&'a str, &'a str>,
    #[serde(borrow)]
    sources: Vec<&'a str>,
    #[serde(borrow)]
    frames: Vec<&'a str>,
}

static CODES: LazyLock<Codes<'static>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../reports/codes.json")).expect("invalid report schema")
});

pub fn categories() -> clap::builder::PossibleValuesParser {
    clap::builder::PossibleValuesParser::new(CODES.categories.iter().copied())
}

fn allowed(code: &str) -> bool {
    if CODES.categories.contains(&code) {
        return true;
    }
    let Some((op, failure)) = code
        .strip_prefix("dashboard.")
        .and_then(|s| s.split_once('.'))
    else {
        return false;
    };
    CODES.operations.contains(&op) && CODES.failures.contains(&failure)
}

fn payload(code: &str) -> Value {
    let os = match env::consts::OS {
        os @ ("linux" | "macos" | "windows") => os,
        _ => "other",
    };
    let arch = match env::consts::ARCH {
        arch @ ("aarch64" | "x86_64") => arch,
        _ => "other",
    };
    json!({"code":code,"version":env!("CARGO_PKG_VERSION"),"os":os,"arch":arch})
}

#[derive(Debug)]
pub(crate) struct Origin {
    location: &'static std::panic::Location<'static>,
    pub(crate) stack: Vec<&'static str>,
}

fn source_allowed(source: &str) -> bool {
    source
        .strip_prefix("src/")
        .and_then(|s| s.strip_suffix(".rs"))
        .is_some_and(|s| CODES.sources.contains(&s))
}

impl Origin {
    #[track_caller]
    pub(crate) fn capture() -> Self {
        Self {
            location: std::panic::Location::caller(),
            stack: Vec::new(),
        }
    }

    pub(crate) fn diagnostic(&self, status: u16, message: &str) -> Value {
        let code = CODES
            .messages
            .iter()
            .find_map(|(&k, &v)| (v == message).then_some(k))
            .unwrap_or(match status {
                400 => "INVALID_INPUT",
                401 | 403 => "ACCESS_DENIED",
                404 => "NOT_FOUND",
                409 => "CONFLICT",
                _ => "INVALID_RESPONSE",
            });
        let mut result = json!({"code":code,"message":CODES.messages[code],"stack":self.stack});
        let source = self.location.file();
        if source_allowed(source) {
            result["source"] = source.into();
            result["line"] = self.location.line().into();
        }
        result
    }
}

fn valid_error(error: &Value) -> bool {
    let Some(fields) = error.as_object() else {
        return false;
    };
    let Some(message) = error["code"].as_str().and_then(|c| CODES.messages.get(c)) else {
        return false;
    };
    error["message"].as_str() == Some(*message)
        && fields
            .keys()
            .all(|k| matches!(k.as_str(), "code" | "message" | "source" | "line" | "stack"))
        && ((!fields.contains_key("source") && !fields.contains_key("line"))
            || (error["source"].as_str().is_some_and(source_allowed)
                && error["line"]
                    .as_u64()
                    .is_some_and(|n| (1..=99999).contains(&n))))
        && fields.get("stack").is_none_or(|v| {
            v.as_array().is_some_and(|frames| {
                frames.len() <= 10
                    && frames
                        .iter()
                        .all(|f| f.as_str().is_some_and(|s| CODES.frames.contains(&s)))
            })
        })
}

pub fn preview(code: &str, diagnostic: &Value) -> Result<Value> {
    ensure!(allowed(code), "Unknown report code");
    let mut report = payload(code);
    if !diagnostic.is_null() {
        ensure!(valid_error(diagnostic), "Invalid diagnostic");
        report["error"] = diagnostic.clone();
    }
    Ok(json!({"destination":DESTINATION, "report":report}))
}

pub fn valid_description(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= 500
        && !text.chars().any(|c| c.is_control() && c != '\n')
}

pub async fn send(reviewed: &Value) -> crate::Result<()> {
    let code = reviewed["report"]["code"].as_str().unwrap_or_default();
    let mut expected = preview(code, &reviewed["report"]["error"])
        .map_err(|_| Error::bad("Invalid diagnostic"))?;
    if let Some(text) = reviewed["report"]["user_description"]
        .as_str()
        .filter(|s| valid_description(s))
    {
        expected["report"]["user_description"] = text.into();
    }
    if expected != *reviewed {
        return Err(Error::bad(
            "Report changed. Review it again before sending.",
        ));
    }
    if env::var("HF_HUB_OFFLINE").is_ok_and(|s| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "on" | "yes" | "true"
        )
    }) {
        return Err(Error::bad(
            "Hugging Face offline mode is enabled. No report sent.",
        ));
    }
    deliver(&reviewed["report"]).await.map_err(|_| {
        Error::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "We couldn’t confirm delivery. Agora won’t retry automatically.".into(),
        )
    })
}

async fn deliver(report: &Value) -> Result<()> {
    let response = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(20))
        .build()?
        .post(DESTINATION)
        .json(report)
        .send()
        .await?;
    ensure!(
        response.status() == reqwest::StatusCode::NO_CONTENT,
        "No delivery confirmation ({})",
        response.status()
    );
    Ok(())
}
