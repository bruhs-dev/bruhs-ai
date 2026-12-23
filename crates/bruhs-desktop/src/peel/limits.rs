use bruhs_core::{
    secret_sources::{self, SecretReference},
    usage_hubs::{self as api, ManagementKey},
};
use bruhs_models::{agent_extensions::UsageLimitSnapshot, Uuid};
use bruhs_peel::chat::{HubEdit, LimitHost, UsageFeed, UsageKey, UsageSources};
use std::sync::Arc;

pub(super) struct Host(pub(super) tokio::runtime::Handle);

#[cfg(test)]
#[path = "limits/tests.rs"]
mod tests;

fn subscribe(
    runtime: &tokio::runtime::Handle,
    directory: impl FnOnce() -> std::io::Result<std::path::PathBuf> + Send + 'static,
) -> UsageFeed {
    use bruhs_core::agent_extensions::{watch_usage_at, UsageChanges};
    let start = runtime.spawn_blocking(move || directory().ok().map(watch_usage_at));
    let state = Arc::new(tokio::sync::Mutex::new((Some(start), None::<UsageChanges>)));
    Box::new(move || {
        let state = state.clone();
        Box::pin(async move {
            let mut state = state.lock().await;
            if let Some(start) = state.0.take() {
                state.1 = start.await.ok().flatten();
            }
            match state.1.as_mut() {
                Some(listener) => listener.next().await.is_some(),
                None => false,
            }
        })
    })
}

impl LimitHost for Host {
    fn watch(&self) -> Option<UsageFeed> {
        Some(subscribe(&self.0, bruhs_core::agent_extensions::directory))
    }

    fn prices(&self, scope: Option<&[String]>) -> bruhs_peel::chat::PriceBook {
        use crate::usage_pricing::{initial_selection, PriceTarget};
        let (targets, problem) = self.0.block_on(PriceTarget::discover());
        let (selected, hint) = initial_selection(&targets, scope);
        let names = targets.iter().map(|t| t.name().to_owned()).collect();
        let targets = Arc::new(targets);
        let reads = targets.clone();
        let reader = self.0.clone();
        let writer = self.0.clone();
        bruhs_peel::chat::PriceBook {
            names,
            selected,
            warning: hint.or(problem),
            read: Arc::new(move |i| {
                reader.block_on(reads.get(i).ok_or("Select an environment.")?.load())
            }),
            write: Arc::new(move |attempt| {
                let Some(target) = targets.get(attempt.index) else {
                    return (None, Err("Select an environment.".into()));
                };
                writer.block_on(target.apply(attempt))
            }),
        }
    }

    fn sources(&self) -> Result<UsageSources, String> {
        let rows = api::list().map_err(|_| "Unable to read usage hubs.")?;
        let secrets = secret_sources::review_configuration()
            .map_err(|_| "Unable to read management key sources.")?;
        Ok(UsageSources {
            hubs: rows
                .iter()
                .map(|hub| (hub.label.clone(), hub.url.clone()))
                .collect(),
            sources: secrets
                .sources
                .iter()
                .map(|(id, source)| (id.clone(), source.name.clone()))
                .collect(),
            valid_url: |url| api::normalize_url(url).is_ok(),
            valid_reference: |value| secret_sources::validate_reference(value).is_ok(),
            apply: Arc::new(move |edit| {
                let result = match edit {
                    HubEdit::Remove(i) => {
                        api::remove(rows.get(i).ok_or("Refresh the usage hubs and try again.")?)
                    }
                    HubEdit::Save { url, label, key } => {
                        let normalized =
                            api::normalize_url(&url).map_err(|_| "Check the usage hub URL.")?;
                        let previous = rows.iter().find(|row| row.url == normalized.as_str());
                        let key = match key {
                            UsageKey::Device(secret) => {
                                ManagementKey::Device(secret.expose().trim().to_owned().into())
                            }
                            UsageKey::Reference { source, reference } => {
                                let latest = secret_sources::review_configuration()
                                    .map_err(|_| "Refresh management key sources.")?;
                                if !secrets.sources.contains_key(&source)
                                    || latest.sources.get(&source) != secrets.sources.get(&source)
                                {
                                    return Err("The selected 1Password source changed. Refresh before saving.".into());
                                }
                                ManagementKey::Reference(SecretReference { source, reference })
                            }
                        };
                        api::save(&url, &label, key, previous)
                    }
                };
                result.map(|_| ()).map_err(|_| {
                    "Unable to update this hub. Refresh sources and check the key.".into()
                })
            }),
        })
    }
    fn read(
        &self,
        environment: Option<&str>,
        provider: Option<&str>,
    ) -> Result<UsageLimitSnapshot, String> {
        let owner = super::automations::owner()?;
        self.0
            .block_on(owner.usage_limits(environment, provider))
            .map_err(|_| {
                "Unable to read subscription limits. Check the desktop connection and retry.".into()
            })
    }

    fn redeem(&self, handle: Uuid) -> Result<String, String> {
        let owner = super::automations::owner()?;
        self.0
            .block_on(owner.redeem_usage_credit(handle))
            .map_err(|_| "Could not confirm the reset. Refresh limits before trying again.".into())
    }

    fn manage(&self, url: &str) -> bool {
        self.0.block_on(super::open_browser(url))
    }
}
