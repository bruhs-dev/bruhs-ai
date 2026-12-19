//! Private local ACP configuration and an append-only measured-usage journal.
use bruhs_models::{
    agent::AgentProvider,
    agent_extensions::{
        usage_provider_bit, ExtensionConfig, QuotaWindow, SharedUsageHistory, UsageHistoryPeriod,
        UsageModelPricing, UsageModelPricingChange, UsageRecord, UsageSnapshot,
        ALL_USAGE_PROVIDERS,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

static WRITER: Mutex<()> = Mutex::new(());
const CONFIG_FILE: &str = "agents.json";
pub mod availability;
mod changes;
pub mod dashboard;
pub mod environment;
pub mod history;
pub mod instances;
mod journal;
pub mod kiro;
pub mod quota;
pub mod registry;

pub use changes::{usage_revision_at, watch_usage_at, UsageChanges};
use journal::read_snapshot;

pub fn directory() -> std::io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("BRUHS_WORKBENCH_DIR") {
        if path.is_empty() {
            return Err(std::io::Error::other("BRUHS_WORKBENCH_DIR is empty."));
        }
        return Ok(PathBuf::from(path));
    }
    bruhs_os::ProjectDirs::from("dev", "bruhs", "bruhs-ai")
        .map(|dirs| dirs.data_local_dir().join("workbench"))
        .ok_or_else(|| std::io::Error::other("Private application data directory is unavailable."))
}

pub(crate) fn private_directory(root: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub fn load_config_at(root: &Path) -> std::io::Result<ExtensionConfig> {
    match std::fs::read(root.join(CONFIG_FILE)) {
        Ok(bytes) => {
            let config: ExtensionConfig = serde_json::from_slice(&bytes)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            config
                .validate()
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            Ok(config)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ExtensionConfig::default()),
        Err(e) => Err(e),
    }
}

pub fn load_config() -> std::io::Result<ExtensionConfig> {
    load_config_at(&directory()?)
}

fn lock_config(root: &Path) -> std::io::Result<std::fs::File> {
    private_directory(root)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("agents.lock"))?;
    lock.lock()?;
    Ok(lock)
}

/// Change one existing instance without replacing settings from another editor.
pub fn set_acp_enabled(id: &str, enabled: bool) -> std::io::Result<()> {
    let root = directory()?;
    let _lock = lock_config(&root)?;
    let mut config = load_config_at(&root)?;
    let agent = config
        .acp
        .iter_mut()
        .find(|agent| agent.id == id)
        .ok_or_else(|| {
            std::io::Error::other("This ACP instance was removed. Refresh provider status.")
        })?;
    agent.enabled = enabled;
    write_config(&root, &config)
}

/// Return only the settings owned by the Usage price editor.
pub fn usage_model_pricing_at(root: &Path) -> std::io::Result<BTreeMap<String, UsageModelPricing>> {
    let config = load_config_at(root)?;
    let mut rows: BTreeMap<_, UsageModelPricing> = config
        .prices
        .into_iter()
        .map(|(model, price)| {
            (
                model,
                UsageModelPricing {
                    price: Some(price),
                    alias: None,
                },
            )
        })
        .collect();
    for (model, alias) in config.usage_model_aliases {
        rows.entry(model).or_default().alias = Some(alias);
    }
    Ok(rows)
}

/// Commit all rows together, keeping provider settings and unrelated models intact.
pub fn edit_usage_model_prices_at(
    root: &Path,
    changes: Vec<UsageModelPricingChange>,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};

    let _lock = lock_config(root)?;
    let mut config = load_config_at(root)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut changed = false;
    for UsageModelPricingChange {
        model,
        expected,
        edit,
    } in changes
    {
        if !bruhs_models::agent_extensions::valid_usage_model_id(&model) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "Enter a valid model ID.",
            ));
        }
        if !seen.insert(model.clone()) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("Duplicate price change for {model}."),
            ));
        }
        let current = config.usage_model_pricing(&model);
        if current == edit {
            continue;
        }
        if current != expected {
            return Err(Error::new(
                ErrorKind::AlreadyExists,
                format!("{model} changed elsewhere. Refresh saved values before retrying."),
            ));
        }
        if let Some(price) = edit.price {
            config.prices.insert(model.clone(), price);
        } else {
            config.prices.remove(&model);
        }
        if let Some(alias) = edit.alias {
            config.usage_model_aliases.insert(model, alias);
        } else {
            config.usage_model_aliases.remove(&model);
        }
        changed = true;
    }
    if changed {
        config
            .validate()
            .map_err(|error| Error::new(ErrorKind::InvalidInput, error))?;
        write_config(root, &config)?;
    }
    Ok(())
}

fn write_config(root: &Path, config: &ExtensionConfig) -> std::io::Result<()> {
    let mut temporary = bruhs_os::temp::NamedTempFile::new_in(root)?;
    serde_json::to_writer_pretty(&mut temporary, config).map_err(std::io::Error::other)?;
    temporary.as_file().sync_all()?;
    temporary
        .persist(root.join(CONFIG_FILE))
        .map_err(std::io::Error::other)?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
enum Entry {
    Turn(UsageRecord),
    Limit(QuotaWindow),
}

fn append(root: &Path, entry: &Entry) -> std::io::Result<()> {
    let _guard = WRITER
        .lock()
        .map_err(|_| std::io::Error::other("Usage journal lock failed."))?;
    private_directory(root)?;
    let mut options = OpenOptions::new();
    options.create(true).append(true).read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut bytes = serde_json::to_vec(entry).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    let mut file = options.open(root.join(journal::FILE))?;
    file.lock()?;
    let previous = file.metadata()?.len();
    if let Err(error) = file.write_all(&bytes).and_then(|()| file.sync_data()) {
        file.set_len(previous)?;
        return Err(error);
    }
    drop(file);
    changes::wake(root);
    Ok(())
}

pub fn record_at(root: &Path, record: UsageRecord) -> std::io::Result<()> {
    append(root, &Entry::Turn(record))
}

pub fn limits_from_codex(result: &serde_json::Value, now: i64) -> Vec<QuotaWindow> {
    let buckets: Vec<(String, &serde_json::Value)> = result["rateLimitsByLimitId"]
        .as_object()
        .filter(|m| !m.is_empty())
        .map_or_else(
            || vec![("current".into(), &result["rateLimits"])],
            |m| m.iter().map(|(k, v)| (k.clone(), v)).collect(),
        );
    let mut out = Vec::new();
    for (account, bucket) in buckets {
        for name in ["primary", "secondary"] {
            let window = &bucket[name];
            if let Some(used) = window["usedPercent"]
                .as_f64()
                .filter(|n| n.is_finite() && (0.0..=100.0).contains(n))
            {
                out.push(QuotaWindow {
                    window_id: None,
                    provider: "codex".into(),
                    account: account.clone(),
                    name: name.into(),
                    used_percent: used,
                    duration_minutes: Some(
                        window["windowDurationMins"]
                            .as_u64()
                            .and_then(|n| u32::try_from(n).ok())
                            .filter(|n| *n > 0)
                            .unwrap_or_else(|| match (name, bucket["planType"].as_str()) {
                                ("secondary", _) => 10080,
                                (_, Some("free" | "go")) => 43200,
                                _ => 300,
                            }),
                    ),
                    resets_at: window["resetsAt"].as_i64(),
                    observed_at: now,
                });
            }
        }
    }
    out
}

pub fn record_claude_limit(event: &serde_json::Value) -> std::io::Result<()> {
    if event["type"] != "rate_limit_event" {
        return Ok(());
    }
    let info = &event["rate_limit_info"];
    let Some(used) = info["utilization"]
        .as_f64()
        .filter(|n| n.is_finite() && (0.0..=1.0).contains(n))
    else {
        return Ok(());
    };
    append(
        &directory()?,
        &Entry::Limit(QuotaWindow {
            window_id: None,
            provider: "claude".into(),
            account: "current".into(),
            name: info["rateLimitType"].as_str().unwrap_or("account").into(),
            used_percent: used * 100.0,
            duration_minutes: None,
            resets_at: info["resetsAt"].as_i64(),
            observed_at: bruhs_time::Timestamp::now().as_secs(),
        }),
    )
}

pub async fn refresh_codex() -> std::io::Result<Vec<QuotaWindow>> {
    // Same metadata-only probe and deadline as next-message suggestion admission.
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        crate::prompt_suggestion::quota::read_codex_limits(),
    )
    .await
    .map_err(|_| {
        std::io::Error::other(
            "Codex usage check timed out. Check the installed CLI login and retry.",
        )
    })??;
    let limits = limits_from_codex(&result, bruhs_time::Timestamp::now().as_secs());
    let saved = limits.clone();
    tokio::task::spawn_blocking(move || {
        let root = directory()?;
        for limit in saved {
            append(&root, &Entry::Limit(limit))?;
        }
        Ok::<(), std::io::Error>(())
    })
    .await
    .map_err(std::io::Error::other)??;
    Ok(limits)
}

pub fn snapshot_at(root: &Path) -> std::io::Result<UsageSnapshot> {
    read_snapshot(root, None, ALL_USAGE_PROVIDERS, true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UsageHistoryRange {
    Daily(bruhs_time::Date),
    Last24h { end: i64 },
}

impl UsageHistoryRange {
    pub fn from_period(period: UsageHistoryPeriod) -> Option<Self> {
        if period
            .providers
            .is_some_and(|mask| mask & !ALL_USAGE_PROVIDERS != 0)
        {
            return None;
        }
        let now = bruhs_time::Timestamp::now();
        match (period.days, period.last_24h_ending_at) {
            (Some(days @ 1..=90), None) => now
                .date()
                .checked_sub_days(u64::from(days - 1))
                .map(Self::Daily),
            // Linked environments use the desktop's boundary for the same rolling window.
            (None, Some(end)) if now.as_secs().abs_diff(end) <= 3600 => Some(Self::Last24h { end }),
            _ => None,
        }
    }
}

pub fn snapshot_for_period_at(
    root: &Path,
    range: UsageHistoryRange,
    provider: Option<AgentProvider>,
) -> std::io::Result<UsageSnapshot> {
    read_snapshot(
        root,
        Some(range),
        provider.map_or(ALL_USAGE_PROVIDERS, usage_provider_bit),
        true,
    )
}

pub fn shared_history_at(
    root: &Path,
    range: UsageHistoryRange,
    provider: Option<AgentProvider>,
) -> std::io::Result<SharedUsageHistory> {
    read_snapshot(
        root,
        Some(range),
        provider.map_or(ALL_USAGE_PROVIDERS, usage_provider_bit),
        false,
    )
    .map(SharedUsageHistory::from)
}

#[cfg(test)]
mod tests;
