use super::*;
use bruhs_models::runtime_models::{
    listed_models, listing_error_line, replace_listing, Listing, RuntimeModels,
    DISCOVERABLE_PROVIDERS,
};
use peel::Key;
use std::collections::HashSet;

#[cfg(test)]
mod tests;

/// Lists what each agent runtime offers for a folder. Calls run off the UI
/// thread, only after the user opens a model picker or a phone asks.
pub trait RuntimeModelHost: Send + Sync {
    /// Runtimes turned off for `project`, after its own overrides.
    fn disabled(&self, project: &Path) -> io::Result<HashSet<AgentProvider>>;
    /// The models `provider` reports for `project`. ACP reports the choices of
    /// its instances that `project` turns on.
    fn list(&self, provider: AgentProvider, project: &Path) -> RuntimeModels;
    /// The agents ACP `instance` offers when it runs Kiro, from its saved
    /// session template. Runs on the UI thread, so read only local files.
    fn kiro_agents(&self, _instance: &str) -> Option<bruhs_models::agent_extensions::KiroAgents> {
        None
    }
    /// The colour each ACP instance shows beside its name, by instance id.
    fn accents(&self) -> std::collections::HashMap<String, u32> {
        std::collections::HashMap::new()
    }
}

pub(super) type Host = Arc<dyn RuntimeModelHost>;

impl crate::chat::DesktopServices {
    /// List Cursor, Antigravity and ACP models beside the launcher's catalog,
    /// and hide the runtimes a thread's folder turns off.
    #[must_use]
    pub fn with_runtime_models(mut self, host: impl RuntimeModelHost + 'static) -> Self {
        self.runtime_models = Some(Arc::new(host));
        self
    }
}

const AVAILABILITY: Key = "model-availability";

fn listed() -> impl Iterator<Item = AgentProvider> {
    [AgentProvider::Codex, AgentProvider::Claude]
        .into_iter()
        .chain(DISCOVERABLE_PROVIDERS)
        .chain([AgentProvider::Acp])
}

fn key(provider: AgentProvider) -> Key {
    match provider {
        AgentProvider::Claude => "model-catalog-claude",
        AgentProvider::Codex => "model-catalog-codex",
        AgentProvider::Cursor => "model-catalog-cursor",
        AgentProvider::Antigravity => "model-catalog-antigravity",
        AgentProvider::Grok => "model-catalog-grok",
        AgentProvider::OpenCode => "model-catalog-opencode",
        AgentProvider::Acp => "model-catalog-acp",
    }
}

pub(super) fn start(host: Option<&Host>, path: &str, cx: &mut Context<Action>) {
    cancel(cx);
    let Some(host) = host.cloned() else { return };
    let path = path.to_owned();
    cx.latest(AVAILABILITY, move || {
        Action::Model(Event::Available(
            host.disabled(Path::new(&path))
                .map(Arc::new)
                .map_err(Arc::new),
        ))
    });
}

pub(super) fn cancel(cx: &mut Context<Action>) {
    cx.cancel(AVAILABILITY);
    for provider in listed() {
        cx.cancel(key(provider));
    }
}

fn instance(id: &str) -> Option<&str> {
    AgentProvider::Acp
        .model_id(id)
        .split_once('/')
        .map(|(instance, _)| instance)
}

pub(super) type Availability = Result<Arc<HashSet<AgentProvider>>, Arc<io::Error>>;

#[derive(Default)]
pub(super) struct Runtimes {
    availability: Option<Availability>,
    listings: Vec<Listing>,
    pub(super) accents: super::marks::Accents,
}

impl Runtimes {
    pub(super) fn recolour(&mut self, accents: super::marks::Accents) -> bool {
        let changed = *self.accents != *accents;
        self.accents = accents;
        changed
    }

    pub(super) fn available(
        &mut self,
        availability: Availability,
        host: Option<&Host>,
        path: &str,
        cx: &mut Context<Action>,
    ) {
        if let (Ok(disabled), Some(host)) = (&availability, host) {
            for provider in listed().filter(|p| !disabled.contains(p)) {
                let host = host.clone();
                let path = path.to_owned();
                cx.latest(key(provider), move || {
                    let listing = Arc::new(host.list(provider, Path::new(&path)));
                    let accents =
                        (provider == AgentProvider::Acp).then(|| Arc::new(host.accents()));
                    Action::Model(Event::Runtime(provider, listing, accents))
                });
            }
        }
        self.availability = Some(availability);
    }

    pub(super) fn listed(&mut self, provider: AgentProvider, listing: &RuntimeModels) -> bool {
        replace_listing(&mut self.listings, provider, listing.clone())
    }

    pub(super) fn external(&self) -> Vec<ModelChoice> {
        if !matches!(self.availability, Some(Ok(_))) {
            return Vec::new();
        }
        listed_models(&self.listings)
            .into_iter()
            .filter(|model| model.provider.is_external())
            .collect()
    }

    pub(super) fn enabled(&self, id: &str, fallback: &HashSet<AgentProvider>) -> bool {
        let provider = AgentProvider::for_model(id);
        let hidden = match &self.availability {
            Some(Ok(disabled)) => disabled.as_ref(),
            Some(Err(_)) => return false,
            None => fallback,
        };
        !hidden.contains(&provider)
            && (provider != AgentProvider::Acp
                || instance(id).is_some_and(|wanted| {
                    self.listings
                        .iter()
                        .filter(|(listed, _)| *listed == AgentProvider::Acp)
                        .flat_map(|(_, listing)| &listing.models)
                        .any(|model| instance(&model.id) == Some(wanted))
                }))
    }

    pub(super) fn notices(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(Err(error)) = &self.availability {
            lines.push(format!("Could not read provider settings: {error}"));
        }
        lines.extend(listed().filter_map(|p| listing_error_line(&self.listings, p)));
        lines
    }
}

pub(crate) fn extend_catalog(
    host: &dyn RuntimeModelHost,
    project: &Path,
    catalog: &mut WriterCatalog,
) -> io::Result<()> {
    let disabled = host.disabled(project)?;
    let runtimes = Runtimes {
        listings: listed()
            .filter(|p| !disabled.contains(p))
            .map(|p| (p, host.list(p, project)))
            .collect(),
        availability: Some(Ok(Arc::new(disabled))),
        accents: Arc::default(),
    };
    let none = HashSet::new();
    let external: Vec<_> = runtimes
        .external()
        .into_iter()
        .filter(|model| runtimes.enabled(&model.id, &none))
        .map(|model| WriterCliModel {
            id: model.id,
            label: model.label,
            provider: model.provider,
            options: Vec::new(),
            is_legacy: false,
        })
        .collect();
    catalog
        .models
        .retain(|model| runtimes.enabled(&model.id, &none));
    catalog.models.extend(external);
    Ok(())
}
