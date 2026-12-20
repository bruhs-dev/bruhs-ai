use super::*;
use crate::phone::{Dispatch, Outcome};
use bruhs_models::{agent::ModelId, mobile::text_slice, secrets::review_text};
use std::collections::HashSet;

#[cfg(test)]
mod tests;

fn offered(catalog: &WriterCatalog) -> impl Iterator<Item = (&WriterCliModel, ModelChoice)> {
    let mut seen = HashSet::new();
    let mut remaining = 31usize * 1024;
    catalog.models.iter().filter_map(move |entry| {
        let provider = entry.provider;
        if AgentProvider::for_model(&entry.id) != provider
            || entry.id.parse::<ModelId>().is_err()
            || !seen.insert(entry.id.as_str())
        {
            return None;
        }
        let visible = review_text(&entry.label);
        let choice = ModelChoice {
            id: entry.id.clone(),
            label: text_slice(&visible, 0, 128).ok()?.0.to_owned(),
            provider,
        };
        let size = serde_json::to_vec(&choice).ok()?.len() + 1;
        remaining = remaining.checked_sub(size)?;
        Some((entry, choice))
    })
}

impl Sidebar {
    pub(crate) fn phone_catalog(&self, catalog: &WriterCatalog) -> Vec<ModelChoice> {
        offered(catalog).map(|(_, choice)| choice).collect()
    }

    #[cfg(test)]
    pub(crate) fn phone_models(
        &self,
        id: &str,
        catalog: &WriterCatalog,
    ) -> Option<Vec<ModelChoice>> {
        if !self.phone_visible(id) {
            return None;
        }
        Some(self.phone_catalog(catalog))
    }

    pub(crate) fn phone_selection(
        &self,
        catalog: &WriterCatalog,
        provider: Option<&str>,
        id: &str,
    ) -> Option<Selection> {
        let (entry, _) = offered(catalog).find(|(entry, _)| {
            entry.id == id && provider.is_none_or(|name| name == entry.provider.as_str())
        })?;
        let mut selection = Selection::new(entry.id.clone());
        selection.metadata = Some(Arc::new(entry.clone()));
        Some(selection)
    }

    #[cfg(test)]
    pub(crate) fn phone_set_model(
        &mut self,
        id: &str,
        expected: &str,
        model: &str,
        catalog: &WriterCatalog,
    ) -> Outcome {
        self.phone_set_model_for(id, expected, model, catalog, None)
    }

    pub(crate) fn phone_set_model_for(
        &mut self,
        id: &str,
        expected: &str,
        model: &str,
        catalog: &WriterCatalog,
        projects: Option<&crate::phone::Projects>,
    ) -> Outcome {
        const CHANGED: &str = "Refresh this thread before choosing a model.";
        if !self.phone_visible_for(id, projects) {
            return Err(CHANGED);
        }
        if self.current == id && self.models.is_open() {
            return Err("Finish choosing a model on the desktop first.");
        }
        let live = self.live.as_ref().ok_or(CHANGED)?;
        let thread = self.threads.get(id).ok_or(CHANGED)?;
        if thread.model.id != expected || favorite_key(expected) == favorite_key(model) {
            return Err(CHANGED);
        }
        if !live.phone_ready(thread) || !live.phone_model_idle(thread.key) {
            return Err("Check the desktop setup and finish pending turns before changing models.");
        }
        let next = self
            .phone_selection(catalog, None, model)
            .ok_or("Choose a model from the current list.")?;
        self.threads.get_mut(id).ok_or(CHANGED)?.model = next;
        Ok(Dispatch::Applied)
    }
}
