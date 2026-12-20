use super::*;
use bruhs_models::runtime_models::{
    cursor_effort_groups, model_variant_label, order_cursor_efforts, third_party_model_maker,
};

pub(super) use bruhs_models::runtime_models::{
    model_route as route, ModelBrowser as Browser, FAVORITES_TAB as FAVORITES,
};
pub(super) const RAIL: peel::Key = "model-providers";
pub(super) const FAVORITES_LABEL: &str = "Favorites";

pub(super) fn tab_label(tab: &str, models: &[ModelChoice]) -> String {
    if tab == FAVORITES {
        return FAVORITES_LABEL.into();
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
    pub(super) variants: Vec<(peel::Key, String)>,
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
            let variants = group
                .iter()
                .filter(|_| consolidated)
                .map(|&i| {
                    let variant = &models[i];
                    let (_, effort) = model_variant_label(&variant.id, &variant.label);
                    (effort.expect("grouped Cursor effort"), variant.id.clone())
                })
                .collect();
            Row {
                id: model.id.clone(),
                label: label.to_owned(),
                effort: effort.filter(|_| !consolidated || model.id == current),
                variants,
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
