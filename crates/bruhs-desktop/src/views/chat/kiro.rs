use super::*;
use bruhs_core::agent_extensions::kiro::{effort_levels, Agents, Catalog, Selection};
use bruhs_ui::dropdown::{Dropdown, DropdownGroup, DropdownOption, Listbox};

pub(crate) use bruhs_models::agent_extensions::{kiro_effort_label as effort_label, KiroChoices};

impl ChatView {
    fn kiro_model(&self) -> Option<(&str, &str)> {
        self.model_id.strip_prefix("acp/")?.split_once('/')
    }
    pub(super) fn refresh_kiro_choices(&mut self) {
        self.kiro_agents = self.kiro_model().and_then(|(id, _)| {
            let instance = bruhs_core::agent_extensions::load_config()
                .ok()?
                .acp
                .into_iter()
                .find(|a| {
                    a.id == id && a.driver == Some(bruhs_models::agent_extensions::AcpDriver::Kiro)
                })?;
            Some(Catalog::load(&instance).agents)
        });
        self.kiro_agent_menu = false;
    }
    pub(super) fn kiro_efforts(&self) -> &'static [&'static str] {
        self.kiro_model()
            .filter(|_| self.kiro_agents.is_some())
            .map_or(&[], |(_, model)| effort_levels(model).0)
    }
    pub(super) fn kiro_display_effort(&self) -> Option<&str> {
        let (_, model) = self.kiro_model()?;
        let (levels, default) = effort_levels(model);
        self.kiro_choices
            .efforts
            .get(&self.model_id)
            .map(String::as_str)
            .filter(|v| levels.contains(v))
            .or(default)
    }
    pub(super) fn kiro_selection(&self) -> Selection {
        if self.kiro_agents.is_none() {
            return Selection::default();
        }
        let mut selection = self.kiro_choices.selection(&self.model_id);
        selection.effort = selection
            .effort
            .filter(|value| self.kiro_efforts().contains(&value.as_str()));
        selection
    }
    pub(super) fn choose_kiro_effort(&mut self, value: Option<String>, cx: &mut Context<'_, Self>) {
        self.kiro_choices.set(&self.model_id, false, value);
        cx.emit(ChatViewEvent::ThreadOptionsChanged);
    }
    pub(super) fn kiro_agent_visible(&self) -> bool {
        self.kiro_agents
            .as_ref()
            .is_some_and(|a| a.choices.len() > 1)
    }
    pub(super) fn render_kiro_agents(&self, cx: &Context<'_, Self>) -> AnyElement {
        let agents: &Agents = self.kiro_agents.as_ref().expect("visible Kiro selector");
        let selected = self.kiro_selection().agent;
        let index_value = |i| SharedString::from(format!("kiro-agent-{i}"));
        let mut options = Vec::new();
        let selected = selected
            .as_ref()
            .filter(|s| agents.choices.iter().any(|a| &a.value == *s))
            .or(agents.current.as_ref());
        let mut value = SharedString::from("default");
        if agents.current.is_none() {
            options.push(DropdownOption {
                value: value.clone(),
                label: "Provider default".into(),
                description: None,
            });
        }
        for (i, agent) in agents.choices.iter().enumerate() {
            let key = index_value(i);
            if selected == Some(&agent.value) {
                value = key.clone();
            }
            options.push(DropdownOption {
                value: key,
                label: agent.name.clone(),
                description: agent.description.clone(),
            });
        }
        let entity = cx.weak_entity();
        let toggle = std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
            let _ = entity.update(cx, |chat, cx| {
                chat.kiro_agent_menu = !chat.kiro_agent_menu;
                cx.notify()
            });
        });
        let entity = cx.weak_entity();
        let select = std::rc::Rc::new(move |value: &str, _: &mut Window, cx: &mut App| {
            let _ = entity.update(cx, |chat, cx| {
                let Some((id, _)) = chat.kiro_model() else {
                    return;
                };
                let id = id.to_owned();
                if let Some(agent) = value
                    .strip_prefix("kiro-agent-")
                    .and_then(|s| s.parse::<usize>().ok())
                    .and_then(|i| chat.kiro_agents.as_ref()?.choices.get(i))
                {
                    chat.kiro_choices.agents.insert(id, agent.value.clone());
                } else if value == "default" {
                    chat.kiro_choices.agents.remove(&id);
                }
                chat.kiro_agent_menu = false;
                cx.emit(ChatViewEvent::ThreadOptionsChanged);
                cx.notify();
            });
        });
        Dropdown::new(
            "kiro-thread-agent",
            "Agent",
            value.as_ref(),
            vec![DropdownGroup {
                label: None,
                mark: None,
                options,
            }],
            if self.kiro_agent_menu {
                Listbox::Popover
            } else {
                Listbox::Closed
            },
            toggle,
            select,
        )
        .into_any_element()
    }
}
