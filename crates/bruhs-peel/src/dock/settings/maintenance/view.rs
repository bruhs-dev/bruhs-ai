use super::*;

fn period(days: u16) -> String {
    match days {
        0 => "Off".into(),
        1 => "1 day".into(),
        days => format!("{days} days"),
    }
}

fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            wrap_label: true,
            text: appearance::theme().secondary,
            ..Default::default()
        })
        .height(46)
}

impl Menu {
    fn title(self) -> Key {
        match self {
            Self::Logs => "Rotated log retention",
            Self::Captures => "Browser capture retention",
        }
    }
    fn option(self, state: &State, enabled: bool) -> View<Action> {
        let title = self.title();
        let (value, action) = if let Some(days) = self.days(state) {
            (period(days), Change::Choose(self))
        } else if state.busy {
            ("Loading…".into(), Change::Retry)
        } else {
            ("Retry".into(), Change::Retry)
        };
        let key = match self {
            Self::Logs => "log-retention-label",
            Self::Captures => "capture-retention-label",
        };
        row([
            label(key, title).control_style(ControlStyle {
                wrap_label: true,
                ..Default::default()
            }),
            button(
                self.key(),
                if state.busy || matches!(action, Change::Retry) {
                    value.clone()
                } else {
                    format!("{value}  ⌄")
                },
                act(action),
            )
            .control_style(ControlStyle {
                accessibility_label: Some(format!("{title}, {value}")),
                ..appearance::outline(&appearance::theme(), appearance::theme().surface)
            })
            .enabled(enabled && !state.busy)
            .width(112)
            .height(32),
        ])
        .gap(6)
        .center_items()
        .height(44)
    }
    fn choices_view(self, state: &State) -> View<Action> {
        let days = self.choices(state);
        let selected = days
            .iter()
            .position(|d| Some(*d) == self.days(state))
            .unwrap_or_default();
        let items = Rows::new(
            days.into_iter()
                .enumerate()
                .map(|(i, d)| Item::new(i as u64, period(d))),
        )
        .expect("different retention choices");
        column([
            heading("settings-retention-title", self.title()).height(26),
            list_box(OPTIONS, self.title(), items, |id| act(Change::Select(id)))
                .initial_selection(selected as u64)
                .wrap_navigation()
                .height(210),
            button("settings-retention-cancel", "Cancel", act(Change::Back))
                .width(104)
                .height(32),
        ])
        .gap(12)
    }
}

fn card(rows: Vec<View<Action>>) -> View<Action> {
    let height = 20 + 44 * u16::try_from(rows.len()).expect("bounded maintenance rows");
    column(rows)
        .height(height)
        .padding_xy(14, 10)
        .gap(0)
        .background(appearance::theme().surface)
        .corner_radius(12)
}

impl Page {
    pub(in crate::dock::settings) fn view(&self, sidebar: &Sidebar) -> View<Action> {
        let state = &sidebar.dock.maintenance;
        let Some(prefs) = state.prefs else {
            return note(
                "maintenance-invalid",
                "These preferences use an unsupported format. They’ve been left unchanged.",
            );
        };
        let enabled = sidebar.maintenance_writable();
        let mut body = Vec::new();
        match self {
            Self::Choose(menu) => return menu.choices_view(state),
            Self::Review(logs, captures) => {
                body.push(heading("maintenance-confirm-title", "Delete expired files?").height(26));
                if *logs > 0 {
                    body.push(note("maintenance-confirm-logs",format!("Remove the rotated desktop log if it is at least {} old. The active log stays.",period(*logs))));
                }
                if *captures > 0 {
                    body.push(note(
                        "maintenance-confirm-captures",
                        format!(
                            "Remove browser captures older than {}. This cannot be undone.",
                            period(*captures)
                        ),
                    ));
                }
                body.push(
                    row([
                        button("settings-cleanup-cancel", "Cancel", act(Change::Back)),
                        button(
                            "settings-cleanup-confirm",
                            "Delete expired files",
                            act(Change::Confirm),
                        )
                        .enabled(enabled && !state.busy),
                    ])
                    .height(34)
                    .gap(8),
                );
                return column(body).gap(12);
            }
            Self::Main => {}
        }
        if !enabled {
            body.push(note(
                "maintenance-readonly",
                "Maintenance settings are read only in this window.",
            ));
        }
        let theme = appearance::theme();
        let title = "Prevent sleep while threads run";
        body.push(heading("maintenance-agent", "Agent work").height(26));
        body.push(card(vec![row([
            label("maintenance-sleep-title", title).control_style(ControlStyle {
                wrap_label: true,
                ..Default::default()
            }),
            appearance::controls()
                .switch(
                    SLEEP,
                    title,
                    (prefs.keep_awake, enabled),
                    act(Change::Sleep),
                    theme.surface,
                    theme.window,
                )
                .height(36),
        ])
        .center_items()
        .gap(8)
        .height(44)]));
        body.push(heading("maintenance-cleanup", "Cleanup").height(26));
        let mut rows = Vec::new();
        if state.host.is_some() && enabled {
            rows.push(Menu::Captures.option(state, enabled));
        }
        rows.push(Menu::Logs.option(state, enabled));
        if state.host.is_some() && enabled && state.scope() != (0, 0) {
            let title = match state.scope() {
                (0, _) => "Expired browser captures",
                (_, 0) => "Expired logs",
                _ => "Expired captures and logs",
            };
            rows.push(
                row([
                    label("maintenance-expired", title).control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
                    button(CLEAN, "Delete now", act(Change::Review))
                        .control_style(ControlStyle {
                            accessibility_label: Some(format!("Delete now — {title}")),
                            ..appearance::outline(&theme, theme.surface)
                        })
                        .width(112)
                        .height(32)
                        .enabled(!state.busy),
                ])
                .gap(6)
                .center_items()
                .height(44),
            );
        }
        body.push(card(rows));
        if state.busy {
            body.push(note("maintenance-progress", "Updating cleanup settings…"));
        }
        if let Some(status) = &state.status {
            body.push(note("maintenance-status", status));
        }
        column(body).gap(12)
    }
}
