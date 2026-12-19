use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Per-thread Kiro session options. Older clients omit both values.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KiroSelection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl KiroSelection {
    pub fn is_empty(&self) -> bool {
        self.agent.is_none() && self.effort.is_none()
    }
}

/// One agent a Kiro instance offers in its session template.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KiroAgent {
    pub value: String,
    pub name: String,
    pub description: Option<String>,
}

/// The agents a Kiro instance offers and the one its template starts with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KiroAgents {
    pub choices: Vec<KiroAgent>,
    pub current: Option<String>,
}

/// A thread's Kiro choices as the desktop store keeps them under
/// `kiro_choices`: agents by ACP instance id, efforts by full model id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KiroChoices {
    pub agents: BTreeMap<String, String>,
    pub efforts: BTreeMap<String, String>,
}

/// The ACP instance id and Kiro model id of an `acp/<instance>/<model>` id.
pub fn kiro_model(model: &str) -> Option<(&str, &str)> {
    model.strip_prefix("acp/")?.split_once('/')
}

impl KiroChoices {
    /// The saved agent of `model`'s instance and the saved effort of `model`.
    pub fn selection(&self, model: &str) -> KiroSelection {
        let Some((id, _)) = kiro_model(model) else {
            return KiroSelection::default();
        };
        KiroSelection {
            agent: self.agents.get(id).cloned(),
            effort: self.efforts.get(model).cloned(),
        }
    }

    /// Save or clear (`None`) the agent of `model`'s instance, or the effort
    /// of `model` when `agent` is false.
    pub fn set(&mut self, model: &str, agent: bool, value: Option<String>) {
        let Some((id, _)) = kiro_model(model) else {
            return;
        };
        let (store, key) = if agent {
            (&mut self.agents, id)
        } else {
            (&mut self.efforts, model)
        };
        if let Some(v) = value {
            store.insert(key.into(), v);
        } else {
            store.remove(key);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.agents.is_empty() && self.efforts.is_empty()
    }
}

/// The effort levels a Kiro model accepts and its default. Kiro's model
/// listing omits reasoning capabilities; the session confirms each level.
pub fn kiro_effort_levels(model: &str) -> (&'static [&'static str], Option<&'static str>) {
    const CLAUDE: &[&str] = &["low", "medium", "high", "xhigh", "max"];
    match model {
        "claude-opus-4.6" | "claude-sonnet-4.6" => {
            (&["low", "medium", "high", "max"], Some("high"))
        }
        "claude-opus-4.7" => (CLAUDE, Some("xhigh")),
        "claude-opus-5.5" => (CLAUDE, Some("medium")),
        "claude-fable-5.1" | "claude-opus-5" | "claude-opus-4.8" | "claude-sonnet-5.5"
        | "claude-sonnet-5" => (CLAUDE, Some("high")),
        "gpt-5.6-sol" | "gpt-5.6-terra" | "gpt-5.6-luna" => (
            &["none", "low", "medium", "high", "xhigh", "max"],
            Some("high"),
        ),
        "kimi-k3" => (&["low", "high", "max"], Some("max")),
        _ => (&[], None),
    }
}

/// The name a picker shows for a Kiro effort level.
pub fn kiro_effort_label(level: &str) -> &str {
    match level {
        "none" => "None",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" => "Extra High",
        "max" => "Max",
        _ => level,
    }
}

#[cfg(test)]
#[path = "kiro_tests.rs"]
mod tests;
