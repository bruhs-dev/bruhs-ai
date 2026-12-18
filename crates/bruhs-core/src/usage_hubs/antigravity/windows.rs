//! Turn Antigravity's two quota answers into windows.
//!
//! `retrieveUserQuotaSummary` is what `agy usage` shows: groups of models (Gemini models,
//! partner models) that share a 5-hour and a weekly limit, each a bucket with the fraction
//! left. `fetchAvailableModels` reports the same limits per model and is the fallback.
use bruhs_models::agent_extensions::QuotaWindow;
use serde_json::Value;

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

/// One window from a quota object, or none when it doesn't say how much is left.
fn window(
    id: String,
    name: String,
    minutes: Option<u32>,
    quota: &Value,
    account: &str,
    at_ms: i64,
) -> Option<QuotaWindow> {
    let left = quota["remainingFraction"].as_f64()?.clamp(0., 1.);
    // A full limit hasn't started counting down; `agy usage` shows no reset for it.
    let resets_at = (left < 1.)
        .then(|| text(&quota["resetTime"]))
        .flatten()
        .and_then(|s| bruhs_time::Timestamp::parse_rfc3339(s).ok())
        .map(|t| t.as_secs());
    Some(QuotaWindow {
        window_id: Some(id),
        name,
        duration_minutes: minutes,
        provider: "Antigravity".into(),
        account: account.into(),
        used_percent: (1. - left) * 100.,
        resets_at,
        observed_at: at_ms / 1000,
    })
}

/// Windows from the quota summary: each group's buckets, then any bucket outside a group.
/// A bucket id appears once; the first report of it wins.
pub(in crate::usage_hubs) fn summary(data: &Value, account: &str, at_ms: i64) -> Vec<QuotaWindow> {
    let grouped = data["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|group| (text(&group["displayName"]), &group["buckets"]));
    let loose = std::iter::once((None, &data["buckets"]));
    let mut rows: Vec<QuotaWindow> = Vec::new();
    for (group, buckets) in grouped.chain(loose) {
        for bucket in buckets.as_array().into_iter().flatten() {
            let Some(id) = text(&bucket["bucketId"]) else {
                continue;
            };
            if rows.iter().any(|w| w.window_id.as_deref() == Some(id)) {
                continue;
            }
            let (period, minutes) = match bucket["window"].as_str() {
                Some("5h") => ("5-hour limit", Some(300)),
                Some("weekly") => ("Weekly limit", Some(10080)),
                _ => (text(&bucket["displayName"]).unwrap_or("Quota"), None),
            };
            let name = match group {
                Some(group) => format!("{period} for {group}"),
                None => period.to_owned(),
            };
            rows.extend(window(id.into(), name, minutes, bucket, account, at_ms));
        }
    }
    rows
}

/// Model families as `agy usage` groups them: Gemini models, and the partner models
/// (Claude and GPT) that share one limit.
fn family(provider: &str) -> Option<(&'static str, &'static str)> {
    match provider {
        "MODEL_PROVIDER_GOOGLE" => Some(("google", "Gemini Models")),
        "MODEL_PROVIDER_ANTHROPIC" | "MODEL_PROVIDER_OPENAI" => {
            Some(("partner", "Claude and GPT models"))
        }
        _ => None,
    }
}

/// Windows from the per-model list. Models in a family share its limits, so the family's
/// window is its most-used model's.
pub(super) fn models(data: &Value, account: &str, at_ms: i64) -> Vec<QuotaWindow> {
    let mut rows: Vec<QuotaWindow> = Vec::new();
    for model in data["models"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(_, m)| m)
    {
        let Some((id, label)) = model["modelProvider"].as_str().and_then(family) else {
            continue;
        };
        for (field, kind, period, minutes) in [
            ("quotaInfo", "quota", "Model quota", None),
            ("weeklyQuotaInfo", "weekly", "Weekly limit", Some(10080)),
        ] {
            let Some(row) = window(
                format!("{id}-models-{kind}"),
                format!("{period} for {label}"),
                minutes,
                &model[field],
                account,
                at_ms,
            ) else {
                continue;
            };
            match rows.iter_mut().find(|w| w.window_id == row.window_id) {
                Some(kept) if row.used_percent > kept.used_percent => *kept = row,
                Some(_) => {}
                None => rows.push(row),
            }
        }
    }
    rows
}
