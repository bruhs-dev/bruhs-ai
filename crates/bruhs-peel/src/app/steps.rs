use super::*;

impl Sidebar {
    pub(super) fn thread_steps(
        &self,
        narrow: bool,
        small: bool,
        height: u16,
        can_step: bool,
        toggle: impl Fn(View<Action>, bool) -> View<Action>,
    ) -> [View<Action>; 2] {
        [
            if self.terminal.available() {
                let button = button(
                    "terminal-toggle",
                    self.keybindings.hints.terminal.as_str(),
                    Action::Terminal(terminal::Event::Toggle),
                )
                .width(if narrow { 82 } else { 150 })
                .height(height)
                .icon(appearance::icon(icons::PANEL_BOTTOM, "").bytes);
                toggle(button, self.terminal.open)
            } else {
                button(
                    "previous",
                    if narrow {
                        "Previous"
                    } else {
                        "Previous thread"
                    },
                    Action::Step(-1),
                )
                .enabled(can_step)
                .width(if small {
                    82
                } else if narrow {
                    88
                } else {
                    150
                })
                .height(height)
                .icon(appearance::icon(icons::CHEVRON_LEFT, "").bytes)
            },
            if self.panel.available() {
                let button = button(
                    "panel-toggle",
                    if narrow && !cfg!(target_os = "macos") {
                        "Panel"
                    } else {
                        self.keybindings.hints.panel.as_str()
                    },
                    Action::Panel(panel::Event::Toggle(None)),
                )
                .width(if narrow { 60 } else { 120 })
                .height(height)
                .icon(appearance::icon(icons::PANEL_RIGHT, "").bytes);
                toggle(button, self.panel.open)
            } else {
                button(
                    "next",
                    if narrow { "Next" } else { "Next thread" },
                    Action::Step(1),
                )
                .enabled(can_step)
                .width(if narrow { 60 } else { 120 })
                .height(height)
                .icon(appearance::icon(icons::CHEVRON_RIGHT, "").bytes)
            },
        ]
    }
}
