//! Read-only phone projection of the same reports used by the Usage window.
use super::{dashboard, pools, ServerClient};
use crate::views::chat::mobile_label;
use bruhs_core::mobile::{MobileError, MobileResult};
use bruhs_models::{
    agent_extensions::{UsageDashboardRequest, UsageHistoryPeriod, UsageLimitAccount},
    mobile::*,
};
use std::collections::BTreeMap;

pub(crate) async fn read(request: MobileRead) -> MobileResult<MobileReadReply> {
    let client = ServerClient::workbench_client();
    let now = bruhs_time::Timestamp::now().as_secs();
    match request {
        MobileRead::Limits { environment } => {
            let snapshot = client
                .usage_limits(environment.as_deref(), None)
                .await
                .map_err(|_| MobileError::Unavailable)?;
            Ok(MobileReadReply::Limits(MobileLimits {
                environments: snapshot.environments,
                partial: !snapshot.notices.is_empty(),
                rows: mobile_limits(snapshot.accounts, now),
            }))
        }
        MobileRead::History(query) => {
            let period = UsageHistoryPeriod {
                days: (query.days != 0).then_some(query.days),
                last_24h_ending_at: (query.days == 0).then_some(now + 1),
                provider: None,
                providers: (query.providers != bruhs_models::agent_extensions::ALL_USAGE_PROVIDERS)
                    .then_some(query.providers),
            };
            let selection = UsageDashboardRequest {
                period,
                environments: query.environments,
            };
            let (local, linked) = tokio::join!(
                dashboard::local(&selection),
                dashboard::linked(&selection, async { client.remote_hosts(None).await.ok() })
            );
            let mut report = match local {
                Ok(data) => data,
                Err(_) if linked.has_source => super::HistoryData {
                    notices: vec!["Local history unavailable".into()],
                    last_24h_ending_at: period.last_24h_ending_at,
                    ..Default::default()
                },
                Err(_) => return Err(MobileError::Unavailable),
            };
            report.merge(linked);
            let mut data = super::history::mobile_report(&report, query.days, now);
            // Keep every chart interval and full totals in the bounded response.
            // If necessary omit only the lowest-ranked model rows.
            while serde_json::to_vec(&data)
                .map_err(|_| MobileError::Unavailable)?
                .len()
                + 128
                > RESPONSE_BYTES
            {
                if data.models.pop().is_none() {
                    return Err(MobileError::Unavailable);
                }
                data.more_models = true;
            }
            Ok(MobileReadReply::History(Box::new(data)))
        }
        _ => Err(MobileError::Unavailable),
    }
}

fn share(percent: u32) -> u8 {
    u8::try_from(percent.min(100)).unwrap_or(100)
}

pub(crate) fn mobile_limits(mut accounts: Vec<UsageLimitAccount>, now: i64) -> Vec<MobileLimit> {
    let mut groups = BTreeMap::new();
    for account in &mut accounts {
        account
            .windows
            .retain(|w| w.used_percent.is_finite() && w.resets_at.is_none_or(|at| at > now));
        groups
            .entry(account.provider.clone())
            .or_insert_with(Vec::new)
            .push(&*account);
    }
    let mut rows = Vec::new();
    for (provider, accounts) in groups {
        let built = pools::collect(&provider, &accounts, now);
        for pool in &built.pools {
            let outlook = pools::pool_outlook(pool, now).map(|(text, _)| text);
            for (position, index) in built.order.iter().copied().enumerate() {
                let Some(member) = pool.members.get(&index) else {
                    continue;
                };
                rows.push(MobileLimit {
                    provider: mobile_label(&provider, 64),
                    account_number: position + 1,
                    name: mobile_label(&pool.label, 96),
                    used_percent: share(100_u32.saturating_sub(pools::percent(member.left))),
                    pool_refill: share(pools::percent(member.adds)),
                    pool_left: share(pools::percent(pool.left)),
                    pace: outlook.clone(),
                    resets_at: member.resets_at,
                    observed_at: accounts[index]
                        .windows
                        .iter()
                        .map(|w| w.observed_at)
                        .min()
                        .unwrap_or_default(),
                });
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    #[test]
    fn mobile_history_uses_desktop_totals_and_hourly_buckets_without_private_notices() {
        use bruhs_models::agent_extensions::{UsageDashboardReport, UsageTotal};
        let mut data = UsageDashboardReport {
            last_24h_ending_at: Some(172_800),
            notices: vec!["private account".into()],
            ..Default::default()
        };
        let usage = UsageTotal {
            turns: 1,
            input: 100,
            output: 25,
            cache_read: 14,
            estimated_usd: Some(0.31),
            ..Default::default()
        };
        data.report.by_model.insert("gpt-5.4".into(), usage.clone());
        data.report.by_hour.insert(86400, usage.clone());
        data.report
            .breakdown
            .by_hour_provider
            .entry(86400)
            .or_default()
            .insert("codex".into(), usage);
        let report = super::super::history::mobile_report(&data, 0, 172800);
        assert_eq!(report.labels.len(), 24);
        assert_eq!(report.series[0].points[0], (139, Some(0.31)));
        assert_eq!(report.total.priced_subtotal(), Some(0.31));
        assert!(report.partial);
        data.report.breakdown.cache_savings.priced_tokens = 7;
        assert!(super::super::history::mobile_report(&data, 0, 172800).savings_partial);
        assert!(!serde_json::to_string(&report)
            .unwrap()
            .contains("private account"));
    }
}
