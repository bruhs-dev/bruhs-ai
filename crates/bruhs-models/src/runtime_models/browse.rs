use super::favorite_key;
use crate::agent::AgentProvider;
use std::collections::BTreeSet;

/// The tab listing the user's starred models.
pub const FAVORITES_TAB: &str = "favorites";

/// The tab a model belongs to: its runtime, or `acp/<instance>` for an ACP
/// agent instance.
pub fn model_route(id: &str) -> &str {
    match id
        .strip_prefix("acp/")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((instance, _)) => &id[.."acp/".len() + instance.len()],
        None => AgentProvider::for_model(id).as_str(),
    }
}

/// The tab after `active` in `tabs`, or before it, wrapping at the ends.
/// `None` when `active` is not one of `tabs`.
pub fn adjacent_tab(tabs: &[String], active: &str, forward: bool) -> Option<String> {
    let index = tabs.iter().position(|tab| tab == active)?;
    let step = if forward { 1 } else { tabs.len() - 1 };
    tabs.get((index + step) % tabs.len()).cloned()
}

/// The picker's provider tabs for a set of listed models, and the open one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelBrowser {
    /// Favorites first, then each runtime or ACP instance in listing order.
    pub tabs: Vec<String>,
    pub active: String,
}

impl ModelBrowser {
    /// Tabs for `ids`. The `selected` tab stays open while it exists;
    /// otherwise Favorites opens when any listed model is starred, then the
    /// tab of the `current` model, then the first runtime.
    pub fn new<'a>(
        ids: impl Iterator<Item = &'a str>,
        selected: Option<&str>,
        current: &str,
        favorites: &BTreeSet<String>,
    ) -> Self {
        let mut tabs = vec![FAVORITES_TAB.to_owned()];
        let mut has_favorites = false;
        for id in ids {
            let tab = model_route(id);
            if !tabs.iter().any(|name| name == tab) {
                tabs.push(tab.to_owned());
            }
            has_favorites |= favorites.contains(&favorite_key(id));
        }
        let initial = if has_favorites {
            FAVORITES_TAB
        } else {
            model_route(current)
        };
        let active = selected
            .filter(|s| tabs.iter().any(|name| name == *s))
            .or_else(|| tabs.iter().any(|name| name == initial).then_some(initial))
            .unwrap_or_else(|| tabs.get(1).map_or(FAVORITES_TAB, String::as_str))
            .to_owned();
        Self { tabs, active }
    }

    /// Whether the open tab lists `id`.
    pub fn includes(&self, id: &str, favorites: &BTreeSet<String>) -> bool {
        if self.active == FAVORITES_TAB {
            favorites.contains(&favorite_key(id))
        } else {
            model_route(id) == self.active
        }
    }

    /// The tab after the open one, or before it, wrapping at the ends.
    pub fn adjacent_tab(&self, forward: bool) -> String {
        adjacent_tab(&self.tabs, &self.active, forward).unwrap_or_else(|| self.active.clone())
    }
}

#[cfg(test)]
#[path = "browse_tests.rs"]
mod tests;
