use super::*;
use peel::{document, TextBuffer, TextSnapshot};

pub(super) mod approvals {
    use peel::Key;
    pub const BACK: Key = "sharing-approvals-back";
    pub const TOGGLE: Key = "sharing-approvals-prompts";
    pub const CONFIRM: Key = "sharing-approvals-confirm";
}

pub(super) mod terminal {
    use peel::Key;
    pub const BACK: Key = "sharing-terminal-back";
    pub const TOGGLE: Key = "sharing-terminal-input";
    pub const CONFIRM: Key = "sharing-terminal-confirm";
}

#[derive(Clone, Copy)]
pub(super) enum Grant {
    Approvals,
    Terminal,
}

pub(super) struct Panel {
    pub(super) binding: ButtonBinding,
    pub(super) period: Lifetime,
    grant: Grant,
    extra: bool,
    warning: TextSnapshot,
}

impl Panel {
    pub(super) fn new(grant: Grant, extra: bool, period: Lifetime) -> Self {
        let mut text = TextBuffer::default();
        match grant {
            Grant::Approvals => {
                text.push("Anyone with this one-time code can read project chats, see potentially private tool inputs and approve or deny requests. Approval can let an agent act on this computer.\n\n");
                text.push(if extra {
                    "The phone can also send and queue prompts, change models, select answers, type replies and skip questions."
                } else {
                    "Prompts, model changes and questions stay on the desktop."
                });
            }
            Grant::Terminal => {
                text.push(if extra {
                    "Anyone with this one-time code can send input to the active terminal, including commands that run on this computer."
                } else {
                    "Anyone with this one-time code can view the active terminal but cannot send input."
                });
                text.push("\n\nThe phone can read project chats and sensitive terminal text. It follows the active terminal when you switch tabs, even when the drawer is hidden.");
                text.push("\n\nPrompts, questions and tool approvals stay on the desktop.");
            }
        }
        text.push("\n\nEach use renews access for ");
        text.push(period.label());
        text.push(".");
        Self {
            binding: ButtonBinding::default(),
            grant,
            period,
            extra,
            warning: text.snapshot().start_at_top(true),
        }
    }

    pub(super) fn origin(&self) -> Key {
        match self.grant {
            Grant::Terminal => TERMINAL,
            Grant::Approvals => APPROVALS,
        }
    }

    pub(super) fn toggle(&mut self) -> Key {
        *self = Self::new(self.grant, !self.extra, self.period);
        match self.grant {
            Grant::Terminal => terminal::TOGGLE,
            Grant::Approvals => approvals::TOGGLE,
        }
    }

    pub(super) fn command(&self) -> Command {
        match self.grant {
            Grant::Terminal => Command::PairTerminal { input: self.extra },
            Grant::Approvals if self.extra => Command::PairReviews,
            Grant::Approvals => Command::PairApprovals,
        }
    }

    pub(super) fn view(&self, width: f64, busy: bool) -> View<Action> {
        let (back_key, toggle_key, confirm_key, warning_key) = match self.grant {
            Grant::Terminal => (
                terminal::BACK,
                terminal::TOGGLE,
                terminal::CONFIRM,
                "sharing-terminal-warning",
            ),
            Grant::Approvals => (
                approvals::BACK,
                approvals::TOGGLE,
                approvals::CONFIRM,
                "sharing-approvals-warning",
            ),
        };
        let (title, toggle, allow) = match (self.grant, self.extra) {
            (Grant::Terminal, false) => ("View terminal", "Add terminal input", "Allow viewing"),
            (Grant::Terminal, true) => ("Terminal input", "Remove terminal input", "Allow input"),
            (Grant::Approvals, true) => (
                "Prompts + approvals",
                "Remove prompts and questions",
                "Allow both",
            ),
            (Grant::Approvals, false) => (
                "Tool approvals",
                "Add prompts and questions",
                "Allow approvals",
            ),
        };
        let toggle = button(
            toggle_key,
            toggle,
            change(Change::ToggleExtra(self.binding.clone())),
        )
        .button_binding(&self.binding)
        .enabled(!busy)
        .height(34);
        let confirm = button(
            confirm_key,
            allow,
            change(Change::ConfirmReview(self.binding.clone())),
        )
        .button_binding(&self.binding)
        .enabled(!busy)
        .height(34);
        let back = button(back_key, "Back", change(Change::Keep)).height(34);
        let controls = if width < 300. {
            column([back, confirm]).gap(6).height(74)
        } else {
            row([back, confirm]).gap(8).height(34)
        };
        column([
            heading("sharing-title", title).height(30),
            document(
                warning_key,
                "Phone permissions and risks",
                self.warning.clone(),
            ),
            toggle,
            controls,
        ])
        .gap(8)
    }
}
