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

pub fn preview(code: &str) -> Result<Value> {
    ensure!(allowed(code), "Unknown report code");
    Ok(json!({"destination":DESTINATION, "report":payload(code)}))
}

pub async fn send(reviewed: &Value) -> crate::Result<()> {
    let code = reviewed["report"]["code"].as_str().unwrap_or_default();
    if preview(code).as_ref().ok() != Some(reviewed) {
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
        Error(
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
