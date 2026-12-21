use crate::server_client::ServerClient;
use bruhs_core::agent_extensions::{directory, edit_usage_model_prices_at, usage_model_pricing_at};
use bruhs_core::delivery::writer::desktop_state_file;
use bruhs_core::usage_hubs::linked::{self, PriceDestination};
use bruhs_models::{
    agent_extensions::{UsageModelPricingChange, THIS_COMPUTER as LOCAL},
    logic::usage_prices::batch::{Attempt, PriceRows},
};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(crate) enum PriceTarget {
    Local,
    Linked(PriceDestination),
}

impl PriceTarget {
    pub(crate) fn name(&self) -> &str {
        match self {
            Self::Local => LOCAL,
            Self::Linked(destination) => &destination.name,
        }
    }

    pub(crate) async fn discover() -> (Vec<Self>, Option<String>) {
        let mut targets = vec![Self::Local];
        match linked::price_destinations(desktop_state_file().as_deref()).await {
            Ok(destinations) => {
                let mut seen = BTreeSet::new();
                targets.extend(
                    destinations
                        .into_iter()
                        .filter(|d| seen.insert(d.id))
                        .map(Self::Linked),
                );
                (targets, None)
            }
            Err(_) => (targets, Some("Could not read linked environments.".into())),
        }
    }

    async fn tunnels(
        destination: &PriceDestination,
    ) -> Option<bruhs_models::remote_hosts::RemoteHostSnapshot> {
        if destination.needs_tunnel() {
            ServerClient::workbench_client()
                .remote_hosts(None)
                .await
                .ok()
        } else {
            None
        }
    }

    pub(crate) async fn load(&self) -> Result<PriceRows, String> {
        match self {
            Self::Local => tokio::task::spawn_blocking(|| {
                directory()
                    .and_then(|root| usage_model_pricing_at(&root))
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| error.to_string())?,
            Self::Linked(target) => {
                let path = desktop_state_file().ok_or("The environments store is unavailable.")?;
                let tunnels = Self::tunnels(target).await;
                linked::read_model_prices(&path, target, tunnels.as_ref()).await
            }
        }
    }

    async fn save(&self, changes: Vec<UsageModelPricingChange>) -> Result<(), String> {
        match self {
            Self::Local => tokio::task::spawn_blocking(move || {
                directory()
                    .and_then(|root| edit_usage_model_prices_at(&root, changes))
                    .map_err(|error| error.to_string())
            })
            .await
            .map_err(|error| error.to_string())?,
            Self::Linked(target) => {
                let path = desktop_state_file().ok_or("The environments store is unavailable.")?;
                let tunnels = Self::tunnels(target).await;
                linked::save_model_prices(&path, target, tunnels.as_ref(), &changes).await
            }
        }
    }

    pub(crate) async fn apply(
        &self,
        attempt: Attempt,
    ) -> (
        Option<PriceRows>,
        Result<Vec<UsageModelPricingChange>, String>,
    ) {
        let fetched;
        let rows = if let Some(rows) = &attempt.rows {
            rows
        } else {
            fetched = match self.load().await {
                Ok(rows) => rows,
                Err(error) => return (None, Err(error)),
            };
            &fetched
        };
        let result = async {
            let changes = attempt.changes(rows)?;
            if !changes.is_empty() {
                self.save(changes.clone()).await?;
            }
            Ok(changes)
        }
        .await;
        (attempt.rows.is_none().then(|| rows.clone()), result)
    }
}

pub(crate) fn initial_selection(
    targets: &[PriceTarget],
    scope: Option<&[String]>,
) -> (BTreeSet<usize>, Option<String>) {
    let Some(names) = scope else {
        return ((0..targets.len()).collect(), None);
    };
    let mut selected = BTreeSet::new();
    for name in names {
        let mut matches = targets
            .iter()
            .enumerate()
            .filter(|(_, target)| target.name() == name);
        if let Some((index, _)) = matches.next() {
            if name == LOCAL || matches.next().is_none() {
                selected.insert(index);
                continue;
            }
            return (
                BTreeSet::new(),
                Some(
                    "More than one environment has this name. Choose where to apply changes."
                        .into(),
                ),
            );
        }
        return (BTreeSet::new(), Some("Link an environment grant that allows editing model prices, or choose another destination.".into()));
    }
    (selected, None)
}
