//! Shared selection rules for the companion's usage reports.
use crate::{
    agent::AgentProvider,
    agent_extensions::{usage_provider_bit, ALL_USAGE_PROVIDERS},
    logic::usage_dashboard::Metric,
    mobile::MobileUsageQuery,
};

pub fn toggle_provider(mask: u8, bit: Option<u8>) -> u8 {
    let Some(bit) = bit else {
        return ALL_USAGE_PROVIDERS;
    };
    match mask {
        ALL_USAGE_PROVIDERS => bit,
        current if current == bit => ALL_USAGE_PROVIDERS,
        _ => mask ^ bit,
    }
}

pub fn toggle_environment(selected: &mut Option<Vec<String>>, name: Option<String>) {
    let Some(name) = name else {
        *selected = None;
        return;
    };
    let names = selected.get_or_insert_with(Vec::new);
    if let Some(index) = names.iter().position(|n| n == &name) {
        names.remove(index);
        if names.is_empty() {
            *selected = None;
        }
    } else {
        names.push(name);
    }
}

#[derive(Clone, Default)]
pub struct UsageFilters {
    pub query: MobileUsageQuery,
    pub limit_environment: Option<String>,
    pub limit_provider: Option<String>,
}

impl UsageFilters {
    pub fn filtered(&self, metric: Metric) -> bool {
        if metric == Metric::Limits {
            self.limit_environment.is_some() || self.limit_provider.is_some()
        } else {
            self.query.environments.is_some() || self.query.providers != ALL_USAGE_PROVIDERS
        }
    }

    pub fn reset(&mut self, metric: Metric) {
        if metric == Metric::Limits {
            self.limit_environment = None;
            self.limit_provider = None;
        } else {
            self.query.environments = None;
            self.query.providers = ALL_USAGE_PROVIDERS;
        }
    }

    pub fn summary(&self, metric: Metric) -> String {
        let (provider, environment) = if metric == Metric::Limits {
            (self.limit_provider.clone(), self.limit_environment.clone())
        } else {
            let mask = self.query.providers;
            let provider = (mask != ALL_USAGE_PROVIDERS).then(|| {
                AgentProvider::ALL
                    .into_iter()
                    .find(|p| usage_provider_bit(*p) == mask)
                    .map_or_else(
                        || format!("{} providers", mask.count_ones()),
                        |p| p.label().to_owned(),
                    )
            });
            let environment = self.query.environments.as_deref().map(|names| match names {
                [name] => name.clone(),
                names => format!("{} environments", names.len()),
            });
            (provider, environment)
        };
        [provider, environment]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub fn requires_reload(&self, next: &Self, metric: Metric) -> bool {
        if metric == Metric::Limits {
            self.limit_environment != next.limit_environment
        } else {
            self.query != next.query
        }
    }
}
