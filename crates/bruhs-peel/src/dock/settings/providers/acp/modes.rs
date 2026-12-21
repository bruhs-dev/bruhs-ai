use super::*;
use bruhs_models::agent::PermissionMode;

#[derive(Clone)]
pub(crate) enum Mapping {
    Toggle,
    Mode(PermissionMode, String),
    ModeOption(String),
    ModelOption(String),
}

impl Editor {
    pub(super) fn map_access(&mut self, change: Mapping, cx: &mut Context<Action>) {
        if self.kiro() || self.step != Step::Details {
            return;
        }
        match change {
            Mapping::Toggle => {
                self.show_modes = !self.show_modes;
                cx.focus(if self.show_modes {
                    "acp-default"
                } else {
                    "acp-modes"
                });
            }
            Mapping::Mode(mode, value) if self.show_modes => {
                self.draft.modes.insert(mode.as_str().into(), value);
            }
            Mapping::ModeOption(value) if self.show_modes => {
                self.draft.mode_config_id = Some(value)
            }
            Mapping::ModelOption(value) if self.show_modes => {
                self.draft.model_config_id = Some(value)
            }
            _ => {}
        }
    }

    pub(super) fn selectors(&self, items: &mut Vec<View<Action>>, inline: bool) {
        use PermissionMode::{AcceptEdits, BypassPermissions, Default, Plan};
        items.push(
            small(
                "acp-modes",
                if self.show_modes {
                    "Hide access modes"
                } else {
                    "Configure access modes"
                },
                Event::Mapping(Mapping::Toggle),
                ButtonStyle::Outline,
            )
            .height(32),
        );
        if !self.show_modes {
            return;
        }
        let line = if inline { 26 } else { 46 };
        items.push(
            hint(
                "acp-modes-hint",
                "Enter the mode ID this agent advertises for each access level you use.",
            )
            .height(line),
        );
        type ModeEdit = fn(String) -> Action;
        let modes: [(PermissionMode, Key, ModeEdit); 4] = [
            (Default, "acp-default", |v| {
                action(Event::Mapping(Mapping::Mode(Default, v)))
            }),
            (Plan, "acp-plan", |v| {
                action(Event::Mapping(Mapping::Mode(Plan, v)))
            }),
            (AcceptEdits, "acp-accept-edits", |v| {
                action(Event::Mapping(Mapping::Mode(AcceptEdits, v)))
            }),
            (BypassPermissions, "acp-bypass", |v| {
                action(Event::Mapping(Mapping::Mode(BypassPermissions, v)))
            }),
        ];
        for (mode, key, edit) in modes {
            let value = self
                .draft
                .modes
                .get(mode.as_str())
                .map_or("", String::as_str);
            items.push(self.field(key, mode.label(), value, edit, inline));
        }
        items.push(self.field(
            "acp-mode-option",
            "Mode config option ID",
            self.draft.mode_config_id.as_deref().unwrap_or_default(),
            |v| action(Event::Mapping(Mapping::ModeOption(v))),
            inline,
        ));
        items.push(self.field(
            "acp-model-option",
            "Model config option ID",
            self.draft.model_config_id.as_deref().unwrap_or_default(),
            |v| action(Event::Mapping(Mapping::ModelOption(v))),
            inline,
        ));
        items.push(
            hint(
                "acp-options-hint",
                "Leave blank to use the standard ACP selectors.",
            )
            .height(line),
        );
    }
}

pub(super) fn normalize(next: &mut AcpInstance) {
    use PermissionMode::{AcceptEdits, BypassPermissions, Default, Plan};
    for mode in [Default, Plan, AcceptEdits, BypassPermissions] {
        if let Some(value) = next.modes.get_mut(mode.as_str()) {
            *value = value.trim().to_owned();
            if value.is_empty() {
                next.modes.remove(mode.as_str());
            }
        }
    }
    for selector in [&mut next.mode_config_id, &mut next.model_config_id] {
        *selector = selector
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned);
    }
}
