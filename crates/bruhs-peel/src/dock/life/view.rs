use super::*;
use peel::{document, editor, input};

mod cards;
mod dashboard;
mod header;
mod overview;

const FINANCE: [(Key, Kind); 6] = [
    ("life-spend", Kind::Spend),
    ("life-account", Kind::Account),
    ("life-budget", Kind::Budget),
    ("life-income", Kind::Income),
    ("life-holding", Kind::Holding),
    ("life-csv", Kind::Csv),
];
const HEALTH: [(Key, Kind); 4] = [
    ("life-workout", Kind::Workout),
    ("life-sleep", Kind::Sleep),
    ("life-recovery", Kind::Recovery),
    ("life-habit", Kind::Habit),
];

fn content_width(bounds: Rect, sidebar: bool) -> f64 {
    bounds.width
        - 32.
        - if sidebar {
            f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
        } else {
            0.
        }
}

fn single_line(text: &str, width: f64) -> bool {
    let style = appearance::theme().body;
    style.size <= 15 && style.wrapped_lines(text, width, 2) == Some(1)
}

fn tab(key: Key, title: &str, selected: bool, command: Command) -> View<Action> {
    let theme = appearance::theme();
    button(key, title, edit(command)).control_style(ControlStyle {
        text: appearance::small_action(),
        fill: selected.then_some(theme.selection),
        accessibility_label: selected.then(|| format!("{title}, selected")),
        ..appearance::outline(
            &theme,
            if selected {
                theme.selection
            } else {
                theme.surface
            },
        )
    })
}

impl Life {
    fn sections(&self) -> &'static [(Key, Kind)] {
        if self.kind.finance() {
            &FINANCE
        } else {
            &HEALTH
        }
    }
    fn section(&self, &(key, kind): &(Key, Kind)) -> View<Action> {
        tab(
            key,
            kind.form().title,
            self.kind == kind && self.panel == Panel::Entries,
            Command::Section(kind),
        )
        .enabled(self.ready())
        .focus_group("life-sections")
        .height(34)
    }
    pub(crate) fn sidebar(&self) -> View<Action> {
        if cfg!(target_os = "macos") {
            return self.domain_sidebar();
        }
        let mut parts = vec![heading(
            "life-side-title",
            if self.kind.finance() {
                "Finance"
            } else {
                "Health"
            },
        )
        .height(32)];
        parts.extend(self.sections().iter().map(|entry| self.section(entry)));
        parts.push(spacer());
        column(parts).gap(4)
    }

    fn save_button(&self, key: Key, label: &str, change: Change) -> View<Action> {
        button(
            key,
            label,
            edit(Command::Save(self.binding.clone(), change)),
        )
        .button_binding(&self.binding)
        .enabled(self.ready())
    }

    fn form(&self, narrow: bool, short: bool) -> View<Action> {
        let form = self.kind.form();
        let data = self.drafts.get(&self.kind);
        let mut parts = Vec::new();
        let handlers: [fn(String) -> Action; 3] = [
            |v| edit(Command::Field(0, v)),
            |v| edit(Command::Field(1, v)),
            |v| edit(Command::Field(2, v)),
        ];
        let csv_height = if short { 74 } else { 96 };
        let labels = ["life-label-first", "life-label-second", "life-label-third"];
        for (i, field) in form.fields.iter().enumerate() {
            let value = data.and_then(|v| v.get(i)).map_or("", String::as_str);
            let control = if self.kind == Kind::Csv {
                editor(FIRST, field.placeholder, self.first, value, handlers[i])
                    .control_style(ControlStyle {
                        accessibility_label: Some(field.label.into()),
                        editor_reveal_below: 54,
                        ..appearance::field_style(true, None)
                    })
                    .height(csv_height)
            } else {
                let submit = if i + 1 < form.fields.len() {
                    Command::Focus(INPUTS[i + 1])
                } else {
                    Command::Save(self.binding.clone(), Change::Add(self.kind))
                };
                input(INPUTS[i], field.placeholder, value, handlers[i])
                    .control_style(ControlStyle {
                        accessibility_label: Some(field.label.into()),
                        ..Default::default()
                    })
                    .on_submit(edit(submit))
                    .height(34)
            };
            let caption = label(labels[i], field.label)
                .height(18)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                });
            if short && narrow && self.kind != Kind::Csv {
                parts.push(
                    row([caption.width(132), control])
                        .gap(4)
                        .center_items()
                        .height(34),
                );
            } else {
                parts.push(
                    column([caption, control])
                        .gap(4)
                        .height(if self.kind == Kind::Csv {
                            csv_height + 22
                        } else {
                            56
                        }),
                );
            }
        }
        let submit = self
            .save_button("life-save", form.submit, Change::Add(self.kind))
            .height(34);
        if self.kind == Kind::Csv {
            parts.push(submit);
            return column(parts).height(csv_height + 62).gap(6);
        }
        if narrow {
            let count = u16::try_from(parts.len()).expect("bounded fields");
            parts.push(submit);
            column(parts)
                .height(count * if short { 40 } else { 62 } + 34)
                .gap(6)
        } else {
            parts.push(column([spacer().height(18), submit]).gap(4).width(98));
            row(parts).height(56).gap(10)
        }
    }

    fn privacy(&self, data: &LifeContext, writable: bool) -> View<Action> {
        let finance = self.kind.finance();
        let enabled = if finance {
            data.finance.privacy.allow_agent_context
        } else {
            data.health.privacy.allow_agent_context
        };
        let mut copy = TextBuffer::default();
        copy.push(if finance {
            "Finance privacy"
        } else {
            "Health privacy"
        });
        copy.push(if enabled {
            "\nAgent access is on."
        } else {
            "\nAgent access is off."
        });
        if finance {
            copy.push(
                if enabled && data.finance.privacy.reveal_exact_amounts_to_agent {
                    " Exact amounts are included."
                } else {
                    " Exact amounts are hidden."
                },
            );
        }
        copy.push("\nAsk agent prepares a draft using all enabled Life sections. Review it in Chat before sending.");
        let mut parts = vec![document(
            "life-privacy-text",
            "Agent access",
            copy.snapshot().start_at_top(true),
        )];
        if writable {
            parts.push(
                self.save_button(
                    "life-access",
                    if enabled {
                        "Disable agent access"
                    } else {
                        "Enable agent access"
                    },
                    Change::Access,
                )
                .toggled(enabled)
                .height(36),
            );
            if finance {
                parts.push(
                    self.save_button(
                        "life-amounts",
                        if data.finance.privacy.reveal_exact_amounts_to_agent {
                            "Hide exact amounts"
                        } else {
                            "Share exact amounts"
                        },
                        Change::Amounts,
                    )
                    .toggled(enabled && data.finance.privacy.reveal_exact_amounts_to_agent)
                    .enabled(enabled)
                    .height(36),
                );
            }
        }
        column(parts).gap(8)
    }

    fn list(&self, writable: bool) -> View<Action> {
        if self.records.is_empty() {
            return label(
                "life-empty",
                if self.panel == Panel::Insights {
                    "No observations yet."
                } else {
                    "No entries yet."
                },
            );
        }
        let mut list = list_box(LIST, "Life records", self.rows.clone(), |id| {
            edit(Command::Select(id))
        })
        .without_default_selection();
        if writable && self.ledger() {
            let binding = self.binding.clone();
            list =
                list.on_context_menu(move |id, key| edit(Command::Row(binding.clone(), id, key)));
        }
        if let Some(selected) = self.selected {
            list =
                list.initial_selection(self.first + u64::try_from(selected).expect("record index"));
        }
        let mut parts = vec![list.flex_basis(62)];
        if let Some(text) = &self.detail {
            parts.push(document("life-detail", "Selected record", text.clone()).height(80));
        }
        if writable {
            if let Some(record) = self.selected.and_then(|i| self.records.get(i)) {
                let title = match record.operation.as_ref() {
                    Some(Operation::DeleteTransaction(_)) => Some("Delete transaction"),
                    Some(Operation::DeleteAccount(_)) => Some("Delete account"),
                    Some(Operation::Dismiss(_)) => Some("Dismiss observation"),
                    Some(Operation::ToggleHabit { done: true, .. }) => Some("Unmark today"),
                    Some(Operation::ToggleHabit { .. }) => Some("Mark done"),
                    None => None,
                };
                if let Some(title) = title {
                    parts.push(
                        self.save_button("life-action", title, Change::Selected)
                            .height(36),
                    );
                }
            }
        }
        column(parts).gap(6)
    }
}

impl Sidebar {
    pub(super) fn has_finance_dashboard(&self, bounds: Rect) -> bool {
        let life = &self.dock.life;
        life.ledger()
            && life.ready()
            && life.metrics.is_some()
            && self.dock.library.writable
            && bounds.height >= 740.
            && content_width(bounds, self.visible) >= 860.
    }

    pub(crate) fn life_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        let life = &self.dock.life;
        let writable = self.dock.library.writable;
        let sidebar = self.visible && !compact;
        let width = content_width(bounds, sidebar);
        let narrow = width < 520.;
        let short = bounds.height < if narrow { 740. } else { 520. };
        let mac = cfg!(target_os = "macos");
        let overview = mac && width >= 740. && bounds.height >= 740. && life.metrics.is_some();
        let dashboard = self.has_finance_dashboard(bounds);
        let has_notice = life.ready() && !life.notice.is_empty();
        let inline = dashboard && sidebar && has_notice && single_line(&life.notice, 270.);
        let mut parts = if mac {
            self.life_header(
                compact,
                width,
                dashboard,
                inline.then(|| life.result_bar(true, 32)),
            )
        } else {
            vec![row([
                self.dock_back(compact),
                appearance::page_title("life-title", "Life"),
                button("life-refresh", "Refresh", edit(Command::Refresh))
                    .enabled(life.pending == Pending::Idle)
                    .width(76),
                button("life-chat", "Chat", action(Event::Chat)).width(52),
            ])
            .height(if compact { 44 } else { 32 })
            .center_items()]
        };
        if let Some(data) = life.data.as_ref().filter(|_| life.ready()) {
            let pages = [
                tab(
                    "life-entries",
                    "Records",
                    life.panel == Panel::Entries,
                    Command::Panel(Panel::Entries),
                ),
                tab(
                    "life-privacy",
                    "Privacy",
                    life.panel == Panel::Privacy,
                    Command::Panel(Panel::Privacy),
                ),
                tab(
                    "life-insights",
                    "Insights",
                    life.panel == Panel::Insights,
                    Command::Panel(Panel::Insights),
                ),
                tab(
                    "life-providers",
                    "Providers",
                    life.panel == Panel::Providers,
                    Command::Panel(Panel::Providers),
                ),
            ];
            let mut navigation = None;
            if dashboard {
                navigation = Some(life.dashboard_navigation(pages));
            } else if mac {
                parts.push(self.life_sections(pages, width, sidebar));
            } else {
                let finance = life.kind.finance();
                let tabs = [
                    tab(
                        "life-finance",
                        "Finance",
                        finance,
                        Command::Section(Kind::Spend),
                    ),
                    tab(
                        "life-health",
                        "Health",
                        !finance,
                        Command::Section(Kind::Workout),
                    ),
                    button("life-ask", "Ask agent", edit(Command::Ask))
                        .enabled(self.can_append_workspace_prompt()),
                ];
                if width < 740. {
                    parts.push(row(tabs).height(34));
                    parts.push(row(pages).height(34));
                } else {
                    parts.push(
                        row([row(tabs).width(300), spacer(), row(pages).width(406)]).height(34),
                    );
                }
            }
            if !dashboard && (!sidebar || mac) && life.panel == Panel::Entries {
                for group in life.sections().chunks(if narrow { 3 } else { 6 }) {
                    parts.push(row(group.iter().map(|entry| life.section(entry))).height(34));
                }
            }
            if has_notice && !inline {
                let single = mac && single_line(&life.notice, width - 102.);
                parts.push(life.result_bar(single, 46).height(46));
            }
            if !writable {
                parts.push(label("life-read-only", "Saved workspace (read only)").height(22));
            }
            if overview && !dashboard {
                parts.push(life.overview(data, writable));
            }
            if let Some(navigation) = navigation {
                parts.push(life.dashboard(data, navigation, width));
            } else if life.panel == Panel::Privacy {
                let privacy = life.privacy(data, writable && !overview);
                parts.push(if overview {
                    privacy.height(108)
                } else {
                    privacy
                });
                if overview {
                    parts.push(spacer());
                }
            } else if overview
                && width >= 860.
                && life.kind != Kind::Csv
                && life.peer_kind().is_some()
            {
                parts.push(life.finance_cards(writable));
            } else {
                if life.panel == Panel::Entries {
                    if let Some(summary) = life
                        .summary
                        .as_ref()
                        .filter(|_| !overview || life.kind == Kind::Csv)
                    {
                        parts.push(document("life-summary", "Summary", summary.clone()).height(
                            if short && life.kind == Kind::Csv {
                                58
                            } else if short {
                                36
                            } else if narrow {
                                76
                            } else {
                                54
                            },
                        ));
                    }
                    if writable {
                        parts.push(life.form(narrow, short));
                    }
                }
                let details = if life.detail.is_some() {
                    if writable {
                        188
                    } else {
                        148
                    }
                } else {
                    62
                };
                parts.push(life.list(writable).flex_basis(details));
            }
        } else {
            parts.push(label(
                "life-status",
                match life.pending {
                    Pending::Idle => life.notice.as_str(),
                    Pending::Loading => "Reading Life…",
                    Pending::Preparing => "Checking agent access…",
                    Pending::Saving => "Saving…",
                },
            ));
        }
        let pane = column(parts)
            .gap(if short { 4 } else { 8 })
            .padding_xy(16, 6);
        row(sidebar
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane]))
        .gap(0)
    }
}
