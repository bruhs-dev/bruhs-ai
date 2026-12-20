use super::{runtime::Host, Effort, Selection};
use bruhs_models::agent_extensions::{
    kiro_effort_label, kiro_effort_levels, kiro_model, KiroAgents, KiroSelection,
};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

#[derive(Default)]
pub(crate) struct Agents {
    pub(crate) host: Option<Host>,
    known: RefCell<HashMap<String, Option<Arc<KiroAgents>>>>,
}

impl Agents {
    pub(crate) fn of(&self, model: &str) -> Option<Arc<KiroAgents>> {
        let (instance, _) = kiro_model(model)?;
        let host = self.host.as_ref()?;
        self.known
            .borrow_mut()
            .entry(instance.to_owned())
            .or_insert_with(|| host.kiro_agents(instance).map(Arc::new))
            .clone()
    }

    pub(crate) fn forget(&self) {
        self.known.borrow_mut().clear();
    }

    pub(crate) fn turn(&self, selection: &Selection) -> Option<KiroSelection> {
        self.of(&selection.id)?;
        let mut chosen = selection.kiro.selection(&selection.id);
        chosen.effort = chosen
            .effort
            .filter(|value| efforts(&selection.id).contains(&value.as_str()));
        Some(chosen)
    }

    pub(super) fn shown_effort(&self, selection: &Selection) -> Option<Effort<'static>> {
        self.of(&selection.id)?;
        let (_, model) = kiro_model(&selection.id)?;
        let (levels, default) = kiro_effort_levels(model);
        let saved = selection
            .kiro
            .efforts
            .get(&selection.id)
            .map(String::as_str);
        let index = saved
            .and_then(|value| levels.iter().position(|&level| level == value))
            .or_else(|| levels.iter().position(|&level| Some(level) == default))?;
        Some(Effort {
            label: kiro_effort_label(levels[index]),
            count: levels.len(),
            filled: index + 1,
        })
    }
}

pub(crate) fn efforts(model: &str) -> &'static [&'static str] {
    kiro_model(model).map_or(&[], |(_, model)| kiro_effort_levels(model).0)
}

#[derive(Clone)]
pub(super) enum Row {
    Effort(&'static str),
    Agent(Option<String>),
}

pub(super) fn rows(selection: &Selection, agents: &KiroAgents) -> Vec<(Row, String, String, bool)> {
    let (levels, default) =
        kiro_model(&selection.id).map_or((&[][..], None), |(_, model)| kiro_effort_levels(model));
    let saved = selection.kiro.selection(&selection.id);
    let effort = saved
        .effort
        .as_deref()
        .and_then(|value| levels.iter().copied().find(|level| *level == value))
        .or(default);
    let mut rows: Vec<_> = levels
        .iter()
        .map(|&level| {
            (
                Row::Effort(level),
                kiro_effort_label(level).to_owned(),
                "Effort".to_owned(),
                effort == Some(level),
            )
        })
        .collect();
    if agents.choices.len() > 1 {
        let chosen = saved
            .agent
            .as_ref()
            .filter(|value| agents.choices.iter().any(|a| &a.value == *value))
            .or(agents.current.as_ref());
        if agents.current.is_none() {
            rows.push((
                Row::Agent(None),
                "Provider default".into(),
                "Agent".into(),
                chosen.is_none(),
            ));
        }
        for agent in &agents.choices {
            rows.push((
                Row::Agent(Some(agent.value.clone())),
                agent.name.clone(),
                agent.description.clone().unwrap_or_else(|| "Agent".into()),
                chosen == Some(&agent.value),
            ));
        }
    }
    rows
}

pub(super) fn choose(selection: &mut Selection, row: &Row) -> bool {
    let before = selection.kiro.clone();
    let id = selection.id.clone();
    match row {
        Row::Effort(level) => selection.kiro.set(&id, false, Some((*level).to_owned())),
        Row::Agent(value) => selection.kiro.set(&id, true, value.clone()),
    }
    selection.kiro != before
}

#[cfg(test)]
#[path = "kiro_tests.rs"]
mod tests;
