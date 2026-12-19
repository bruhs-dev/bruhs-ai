use super::*;
use bruhs_models::runtime_models::{
    cursor_effort_groups, model_variant_label, order_cursor_efforts, third_party_model_maker,
};

pub(super) const FAVORITES: &str = "favorites";
pub(super) const RAIL: peel::Key = "model-providers";

fn route(id: &str) -> &str {
    match id
        .strip_prefix("acp/")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((instance, _)) => &id[.."acp/".len() + instance.len()],
        None => AgentProvider::for_model(id).as_str(),
    }
}

pub(super) struct Browser {
    pub(super) tabs: Vec<String>,
    pub(super) active: String,
}

impl Browser {
    pub(super) fn new<'a>(
        ids: impl Iterator<Item = &'a str>,
        selected: Option<&str>,
        current: &str,
        favorites: &BTreeSet<String>,
    ) -> Self {
        let mut tabs = vec![FAVORITES.to_owned()];
        let mut has_favorites = false;
        for id in ids {
            let tab = route(id);
            if !tabs.iter().any(|name| name == tab) {
                tabs.push(tab.to_owned());
            }
            has_favorites |= favorites.contains(&favorite_key(id));
        }
        let initial = if has_favorites {
            FAVORITES
        } else {
            route(current)
        };
        let active = selected
            .filter(|s| tabs.iter().any(|name| name == *s))
            .or_else(|| tabs.iter().any(|name| name == initial).then_some(initial))
            .unwrap_or_else(|| tabs.get(1).map_or(FAVORITES, String::as_str))
            .to_owned();
        Self { tabs, active }
    }

    pub(super) fn includes(&self, id: &str, favorites: &BTreeSet<String>) -> bool {
        if self.active == FAVORITES {
            favorites.contains(&favorite_key(id))
        } else {
            route(id) == self.active
        }
    }
}

pub(super) fn tab_label(tab: &str, models: &[ModelChoice]) -> String {
    if tab == FAVORITES {
        return "Favorites".into();
    }
    if tab.starts_with("acp/") {
        let named = models
            .iter()
            .filter(|m| route(&m.id) == tab)
            .find_map(|m| m.label.split_once(": ").map(|(name, _)| name.to_owned()));
        return named.unwrap_or_else(|| tab["acp/".len()..].to_owned());
    }
    AgentProvider::ALL
        .into_iter()
        .find(|p| p.as_str() == tab)
        .map_or_else(|| tab.to_owned(), |p| provider_label(p).to_owned())
}

pub(super) fn description(model: &ModelChoice) -> String {
    let runtime = provider_label(model.provider);
    third_party_model_maker(&model.id, &model.label).map_or_else(
        || runtime.to_owned(),
        |maker| format!("{} via {runtime}", maker.label()),
    )
}

pub(super) struct Row {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) effort: Option<&'static str>,
    pub(super) description: String,
}

pub(super) fn grouped(models: Vec<ModelChoice>, current: &str) -> Vec<Row> {
    let models = order_cursor_efforts(models);
    cursor_effort_groups(&models)
        .into_iter()
        .map(|group| {
            let shown = group
                .iter()
                .copied()
                .find(|&i| models[i].id == current)
                .unwrap_or(group[0]);
            let model = &models[shown];
            let (label, effort) = model_variant_label(&model.id, &model.label);
            let consolidated = group.len() > 1;
            Row {
                id: model.id.clone(),
                label: label.to_owned(),
                effort: effort.filter(|_| !consolidated),
                description: description(model),
            }
        })
        .collect()
}

pub(super) fn effort_choices(models: &[ModelChoice], current: &str) -> Vec<(String, String)> {
    let models = order_cursor_efforts(models.to_vec());
    cursor_effort_groups(&models)
        .into_iter()
        .find(|group| group.len() > 1 && group.iter().any(|&i| models[i].id == current))
        .map(|group| {
            group
                .into_iter()
                .map(|i| {
                    let model = &models[i];
                    let (_, effort) = model_variant_label(&model.id, &model.label);
                    (model.id.clone(), effort.unwrap_or_default().to_owned())
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn adjacent(tabs: &[String], active: Option<&str>, forward: bool) -> Option<String> {
    let index = tabs.iter().position(|tab| Some(tab.as_str()) == active)?;
    let step = if forward { 1 } else { tabs.len() - 1 };
    tabs.get((index + step) % tabs.len()).cloned()
}
