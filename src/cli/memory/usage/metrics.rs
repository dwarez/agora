use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Deserialize, Serialize, Clone, Copy)]
struct Buckets<T> {
    input: Option<T>,
    output: Option<T>,
    #[serde(rename(deserialize = "cacheRead"))]
    cache_read: Option<T>,
    #[serde(rename(deserialize = "cacheWrite"))]
    cache_write: Option<T>,
    #[serde(alias = "totalTokens")]
    total: Option<T>,
}

impl<T: Copy> Buckets<T> {
    fn add(
        &mut self,
        rhs: Self,
        add: impl Fn(Option<T>, Option<T>) -> Result<Option<T>>,
    ) -> Result<()> {
        self.input = add(self.input, rhs.input)?;
        self.output = add(self.output, rhs.output)?;
        self.cache_read = add(self.cache_read, rhs.cache_read)?;
        self.cache_write = add(self.cache_write, rhs.cache_write)?;
        self.total = add(self.total, rhs.total)?;
        Ok(())
    }
}

fn sum(a: Option<u64>, b: Option<u64>) -> Result<Option<u64>> {
    a.zip(b)
        .map(|(x, y)| {
            x.checked_add(y)
                .filter(|n| i64::try_from(*n).is_ok())
                .context("Token count overflow")
        })
        .transpose()
}

fn amount(a: Option<f64>, b: Option<f64>) -> Result<Option<f64>> {
    ensure!(
        b.is_none_or(|v| v.is_finite() && v >= 0.0),
        "Invalid cost or duration"
    );
    let total = a.zip(b).map(|(x, y)| x + y);
    ensure!(
        total.is_none_or(f64::is_finite),
        "Cost or duration overflow"
    );
    Ok(total)
}

#[derive(Default, Serialize, Clone, Copy)]
pub(super) struct Metrics {
    pub(super) records: u64,
    pub(super) missing_usage_records: u64,
    pub(super) unpriced_records: u64,
    pub(super) missing_billing_records: u64,
    tokens: Buckets<u64>,
    prompt_tokens: Option<u64>,
    estimated_usd: Buckets<f64>,
    duration_ms: Option<f64>,
    ttft_ms: Option<f64>,
}

impl Metrics {
    pub(super) fn record(call: &Value) -> Result<Self> {
        let usage = &call["usage"];
        let mut record = Self {
            records: 1,
            ..Self::default()
        };
        let ms = |key: &str| -> Result<_> {
            let value = Option::<f64>::deserialize(&call[key])
                .ok()
                .context("Invalid timing")?;
            amount(Some(0.0), value)
        };
        record.duration_ms = ms("duration")?;
        record.ttft_ms = ms("ttft")?;
        let missing = Option::<bool>::deserialize(&usage["tokensMissing"])
            .ok()
            .context("Invalid tokensMissing flag")?;
        let billing_missing = Option::<bool>::deserialize(&usage["aiuMissing"])
            .ok()
            .context("Invalid aiuMissing flag")?;
        record.missing_billing_records = u64::from(billing_missing == Some(true));
        if usage.is_null()
            || missing == Some(true)
            || usage.as_object().is_some_and(|o| o.is_empty())
        {
            record.missing_usage_records = 1;
            record.unpriced_records = 1;
            return Ok(record);
        }
        ensure!(
            usage.is_object()
                && [
                    "input",
                    "output",
                    "cacheRead",
                    "cacheWrite",
                    "totalTokens",
                    "cost"
                ]
                .iter()
                .any(|key| usage.get(key).is_some()),
            "Unsupported usage record"
        );
        let tokens = Buckets::<u64>::deserialize(usage)
            .ok()
            .context("Invalid token count")?;
        record.tokens.add(tokens, |_, value| sum(Some(0), value))?;
        record.prompt_tokens = sum(sum(tokens.input, tokens.cache_read)?, tokens.cache_write)?;
        if !usage["cost"].is_null() {
            ensure!(usage["cost"].is_object(), "Invalid cost record");
            let cost = Buckets::<f64>::deserialize(&usage["cost"])
                .ok()
                .context("Invalid cost")?;
            record
                .estimated_usd
                .add(cost, |_, value| amount(Some(0.0), value))?;
        }
        record.missing_usage_records = u64::from(
            record.prompt_tokens.is_none()
                || tokens.output.is_none()
                || tokens.total.is_none_or(|n| n == 0),
        );
        record.unpriced_records = u64::from(record.estimated_usd.total.is_none_or(|n| n == 0.0));
        Ok(record)
    }

    pub(super) fn priced(&self) -> bool {
        self.unpriced_records == 0 && self.missing_billing_records == 0
    }

    pub(super) fn add(&mut self, record: Self) -> Result<()> {
        if self.records == 0 {
            *self = record;
            return Ok(());
        }
        self.records += record.records;
        self.missing_usage_records += record.missing_usage_records;
        self.unpriced_records += record.unpriced_records;
        self.missing_billing_records += record.missing_billing_records;
        self.tokens.add(record.tokens, sum)?;
        self.prompt_tokens = sum(self.prompt_tokens, record.prompt_tokens)?;
        self.estimated_usd.add(record.estimated_usd, amount)?;
        self.duration_ms = amount(self.duration_ms, record.duration_ms)?;
        self.ttft_ms = amount(self.ttft_ms, record.ttft_ms)?;
        Ok(())
    }

    pub(super) fn delta(&self, baseline: &Self, cost_comparable: bool) -> Value {
        let tokens =
            |a: Option<u64>, b: Option<u64>| a.zip(b).map(|(x, y)| i128::from(x) - i128::from(y));
        let diff = |a: Option<f64>, b: Option<f64>| a.zip(b).map(|(x, y)| x - y);
        json!({
            "prompt_tokens": tokens(self.prompt_tokens, baseline.prompt_tokens),
            "total_tokens": tokens(self.tokens.total, baseline.tokens.total),
            "estimated_usd": if cost_comparable {
                diff(self.estimated_usd.total, baseline.estimated_usd.total)
            } else {
                None
            },
            "duration_ms": diff(self.duration_ms, baseline.duration_ms),
            "ttft_ms": diff(self.ttft_ms, baseline.ttft_ms),
        })
    }
}
