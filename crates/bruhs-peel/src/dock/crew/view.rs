use super::*;
use record::Request;
fn note(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into()).control_style(ControlStyle {
        text: appearance::theme().secondary,
        wrap_label: true,
        ..Default::default()
    })
}
fn composer(
    key: Key,
    title: &str,
    id: u64,
    value: &str,
    change: fn(String) -> Action,
) -> View<Action> {
    let theme = appearance::theme();
    peel::editor(key, title, id, value, change).control_style(ControlStyle {
        text_padding: Some((10, 8)),
        fill: Some(theme.surface),
        ..appearance::outline(&theme, theme.surface)
    })
}

fn reading_column(content: View<Action>) -> View<Action> {
    row([spacer(), content.width(720), spacer()]).gap(0)
}

impl Crew {
    fn mac_header(&self, enabled: bool, compact: bool) -> Option<View<Action>> {
        let b = self.bruh()?;
        let a = self.agent()?;
        let status = self
            .targets
            .iter()
            .position(|t| self.selected.as_ref() == Some(t))
            .and_then(|i| self.rows.items().get(i))
            .and_then(|row| row.detail.as_deref())
            .unwrap_or_else(|| b.status.label());
        let face = label("crew-face", format!("{} · {}", b.name, b.status.label()))
            .control_style(ControlStyle {
                row_mark: self.portrait.clone(),
                ..Default::default()
            })
            .width(48)
            .height(48);
        let description = column([
            heading("crew-name-heading", &b.name)
                .control_style(ControlStyle {
                    text: appearance::theme().heading,
                    truncate_tail: true,
                    ..Default::default()
                })
                .height(22),
            label("crew-job-line", job_line(&a.instructions))
                .control_style(ControlStyle {
                    text: appearance::theme().body,
                    truncate_tail: true,
                    ..Default::default()
                })
                .height(18),
            label("crew-status-line", status.to_owned())
                .control_style(ControlStyle {
                    truncate_tail: true,
                    text: appearance::theme().secondary,
                    ..Default::default()
                })
                .height(18),
        ])
        .gap(0);
        let stop = if b.status == BruhStatus::Paused {
            "Resume"
        } else {
            "Stop"
        };
        let stop = button("crew-stop", stop, edit(Edit::Review(Intent::Stop)))
            .enabled(enabled)
            .height(28)
            .width(if stop == "Stop" { 52 } else { 68 });
        Some(if compact {
            column([
                row([face, description]).gap(12).height(60).center_items(),
                row([stop, spacer()]).height(28),
            ])
            .gap(8)
            .height(96)
        } else {
            row([face, description, stop])
                .gap(12)
                .height(60)
                .center_items()
        })
    }

    #[cfg(target_os = "macos")]
    fn mac_tabs(&self, enabled: bool, compact: bool) -> View<Action> {
        let controls = appearance::controls();
        let surface = appearance::theme().window;
        let editing = self.profile_open();
        let choice = |key, title, tab| {
            (
                key,
                title,
                edit(Edit::Tab(tab)),
                !editing && self.tab == tab,
            )
        };
        let memory = self.proposals().len();
        let requests = self.requests().len();
        let memory = if memory > 99 {
            "Memory (99+)".into()
        } else if memory > 0 {
            format!("Memory ({memory})")
        } else {
            "Memory".into()
        };
        let requests = if requests > 99 {
            "Requests (99+)".into()
        } else if requests > 0 {
            format!("Requests ({requests})")
        } else {
            "Requests".into()
        };
        let chat = choice("crew-conversation", "Chat", Tab::Chat);
        let computer = choice("crew-computer-tab", "Computer", Tab::Computer);
        let memory = choice("crew-memory", &memory, Tab::Memory);
        let routines = choice("crew-routines", "Routines", Tab::Routines);
        let requests = choice("crew-requests", &requests, Tab::Requests);
        let access = choice("crew-access", "Access", Tab::Access);
        let settings = button("crew-edit", "Settings", edit(Edit::Modify))
            .toggled(editing)
            .background(if editing {
                appearance::theme().selection
            } else {
                surface
            })
            .corner_radius(6)
            .enabled(enabled)
            .width(84)
            .height(28);
        if compact {
            column([
                controls.segmented("crew-tabs", surface, [chat, computer, memory]),
                row([
                    controls.segmented("crew-more-tabs", surface, [routines, requests, access]),
                    settings,
                ])
                .gap(6)
                .height(32)
                .center_items(),
            ])
            .gap(4)
            .height(68)
        } else {
            row([
                controls.segmented_fit(
                    "crew-tabs",
                    surface,
                    [chat, computer, memory, routines, requests, access],
                ),
                settings,
                spacer(),
            ])
            .gap(6)
            .height(32)
            .center_items()
        }
    }
    fn mac_message(&self, enabled: bool) -> View<Action> {
        let theme = appearance::theme();
        let editor = peel::editor(WRITE, "Message", self.rev, self.draft(), |text| {
            let caret = text.len();
            edit(Edit::Draft(text, Some(caret)))
        })
        .control_style(ControlStyle {
            accessibility_label: Some("Message this bruh".into()),
            text_padding: Some((16, 10)),
            fill: Some(theme.surface),
            ..appearance::outline(&theme, theme.surface)
        });
        let send = replies::primary(
            "crew-send",
            "Send",
            edit(Edit::Review(Intent::Send)),
            enabled && !self.draft().trim().is_empty(),
            theme.window,
        )
        .width(50)
        .height(28);
        reading_column(row([editor, column([spacer(), send]).width(50).gap(0)]).gap(8)).height(56)
    }
    fn list(&self) -> View<Action> {
        let selected = self
            .targets
            .iter()
            .position(|t| Some(t) == self.selected.as_ref())
            .unwrap_or_default();
        let active = self.first + selected as u64;
        list_box(LIST, "Bruhs and rooms", self.rows.clone(), |id| {
            edit(Edit::Select(id))
        })
        .wrap_navigation()
        .initial_selection(active)
        .active_row(active)
    }
    fn toolbar(&self, enabled: bool) -> View<Action> {
        let theme = appearance::theme();
        let icon = |key, title: &'static str, path: &'static str, ink, event, allowed| {
            button(key, title, edit(event))
                .icon(appearance::icon(path, "").bytes)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        foreground: ink,
                        ..theme.secondary
                    },
                    accessibility_label: Some(title.into()),
                    ..Default::default()
                })
                .enabled(allowed)
                .width(28)
                .height(28)
                .corner_radius(8)
                .hover_background(theme.surface)
        };
        let mut parts = vec![
            label("crew-title", "Crew")
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                })
                .width(40)
                .height(18),
            peel::spacer()
                .height(1)
                .background(appearance::card_ring(theme.window)),
        ];
        if self
            .snapshot
            .bruhs
            .iter()
            .any(|b| !matches!(b.status, BruhStatus::Paused | BruhStatus::Off))
        {
            parts.push(icon(
                "crew-stop-all",
                "Stop all",
                icons::SQUARE,
                Some(appearance::danger_text()),
                Edit::Review(Intent::StopAll),
                enabled,
            ));
        }
        if self
            .snapshot
            .bruhs
            .iter()
            .any(|b| b.status == BruhStatus::Paused)
        {
            parts.push(icon(
                "crew-resume-all",
                "Resume all",
                icons::IconName::Play.path(),
                Some(appearance::fruit(0x68c358, 0x21762a)),
                Edit::Review(Intent::ResumeAll),
                enabled,
            ));
        }
        parts.push(icon(
            "crew-new-bruh",
            "New bruh",
            icons::USER_PLUS,
            theme.secondary.foreground,
            Edit::New(false),
            enabled,
        ));
        parts.push(icon(
            "crew-new-room",
            NEW_ROOM,
            icons::PLUS,
            theme.secondary.foreground,
            Edit::New(true),
            enabled
                && new_room_block(Some(self.snapshot.protocol), self.snapshot.bruhs.len())
                    .is_none(),
        ));
        row(parts).center_items().height(32).gap(6).padding_xy(6, 0)
    }
    fn welcome(&self, enabled: bool, pane_width: f64) -> View<Action> {
        let theme = appearance::theme();
        let room_block = new_room_block(Some(self.snapshot.protocol), self.snapshot.bruhs.len());
        let centered = |text| ControlStyle {
            text,
            centered: true,
            wrap_label: true,
            ..Default::default()
        };
        let width = if pane_width >= 376. {
            336
        } else if pane_width >= 312. {
            272
        } else {
            208
        };
        let action = |key, name: &'static str, room: bool| {
            let reason = if room { room_block } else { None };
            button(key, name, edit(Edit::New(room)))
                .control_style(ControlStyle {
                    centered: true,
                    text: theme.body,
                    ..appearance::outline(&theme, theme.window)
                })
                .background(theme.window)
                .corner_radius(8)
                .accessibility(
                    reason.map_or_else(|| name.to_string(), |message| format!("{name}, {message}")),
                )
                .enabled(enabled && reason.is_none())
                .width(90)
                .height(32)
        };
        let text_height = if width < 280 { 100 } else { 60 };
        let message = column([
            label("crew-empty", "Your crew").control_style(centered(peel::TextStyle {size:14, ..theme.heading})).height(20),
            label("crew-explainer", "Bruhs are agents that keep working on their own. Make one, or a room for a few to share.")
                .control_style(centered(peel::TextStyle {size:14, ..theme.secondary})).height(text_height),
            row([spacer(),action("crew-welcome-bruh", "New bruh", false),action("crew-welcome-room", NEW_ROOM, true),spacer()]).gap(8).height(32),
        ]).gap(6).width(width).height(text_height + 64);
        column([
            spacer(),
            row([spacer(), message, spacer()])
                .gap(0)
                .height(text_height + 64),
            spacer(),
        ])
        .gap(0)
    }
    fn controls(&self, enabled: bool) -> View<Action> {
        let room = enabled
            && new_room_block(Some(self.snapshot.protocol), self.snapshot.bruhs.len()).is_none();
        row([
            button("crew-new-bruh", "New bruh", edit(Edit::New(false))).enabled(enabled),
            button("crew-new-room", NEW_ROOM, edit(Edit::New(true))).enabled(room),
        ])
        .gap(6)
        .height(32)
    }
    fn stop_all(&self, enabled: bool) -> View<Action> {
        button(
            "crew-stop-all",
            "Stop all",
            edit(Edit::Review(Intent::StopAll)),
        )
        .enabled(enabled && !self.snapshot.bruhs.is_empty())
        .height(32)
    }
    fn content(
        &self,
        parts: &mut Vec<View<Action>>,
        enabled: bool,
        compact: bool,
        pane_width: f64,
    ) {
        if self.bruh().is_some() && cfg!(target_os = "macos") {
            #[cfg(target_os = "macos")]
            parts.push(self.mac_tabs(enabled, compact));
            #[cfg(target_os = "macos")]
            if let Some(form) = self.form.as_ref().filter(|f| !f.new) {
                if let Some(profile) = &form.profile {
                    parts.push(profile.panel(self, form, compact));
                    return;
                }
            }
        } else if self.bruh().is_some() {
            let count = self.requests().len();
            let proposals = self.proposals().len();
            let tab = |id, name: &str, n, tab| {
                let title = if n == 0 {
                    name.to_owned()
                } else {
                    format!("{name} ({n})")
                };
                let control = button(id, title, edit(Edit::Tab(tab)));
                if self.tab == tab {
                    control
                        .background(appearance::theme().selection)
                        .corner_radius(7)
                } else {
                    control
                }
            };
            let tabs = vec![
                tab("crew-conversation", "Messages", 0, Tab::Chat),
                tab("crew-memory", "Memory", proposals, Tab::Memory),
                tab("crew-requests", "Requests", count, Tab::Requests),
                tab("crew-access", "Access", 0, Tab::Access),
            ];
            parts.push(row(tabs).height(32).gap(6));
        }
        #[cfg(target_os = "macos")]
        if self.tab == Tab::Computer {
            self.computer_content(parts, enabled, compact);
            return;
        }
        if self.tab == Tab::Routines {
            return;
        }
        if self.count() > 1 {
            parts.push(
                button(
                    "crew-next",
                    format!("Next · {} of {}", self.index + 1, self.count()),
                    edit(Edit::Next),
                )
                .height(30),
            );
        }
        if self.fetching && self.tab == Tab::Chat {
            parts.push(note("crew-loading", "Loading history…").height(22));
        } else if self.cursor.is_some() && self.tab == Tab::Chat {
            parts.push(button("crew-earlier", LOAD_EARLIER, edit(Edit::Earlier)).height(28));
        }
        if let Some(detail) = &self.detail {
            let transcript = document(
                "crew-transcript",
                if self.tab == Tab::Access {
                    "Bruh access"
                } else {
                    "Crew conversation"
                },
                detail.clone(),
            );
            let transcript = if enabled && !self.links.is_empty() {
                transcript.text_actions(self.links.clone())
            } else {
                transcript
            };
            if cfg!(target_os = "macos") && self.tab == Tab::Chat && self.bruh().is_some() {
                let transcript = self.with_replies(transcript, enabled, pane_width);
                parts.push(reading_column(transcript.control_style(ControlStyle {
                    fill: Some(appearance::theme().window),
                    text_padding: Some((0, 10)),
                    ..Default::default()
                })));
            } else {
                parts.push(transcript);
            }
        }
        if self.tab == Tab::Access {
            self.permission_controls(parts, enabled);
        }
        if self.tab == Tab::Chat || self.question().is_some() {
            if !enabled {
                parts.push(
                    note(
                        "crew-unavailable",
                        if self.refresh_needed {
                            "Refresh Crew before sending again."
                        } else {
                            "This conversation is read only."
                        },
                    )
                    .height(36),
                );
            } else if let Some(reason) = self.block().filter(|_| self.tab == Tab::Chat) {
                parts.push(note("crew-paused", reason).height(40));
            } else if cfg!(target_os = "macos") && self.tab == Tab::Chat && self.bruh().is_some() {
                parts.push(self.mac_message(enabled));
            } else {
                let caption = if self.room().is_some() {
                    "Post to the room · Use @name to hand off work"
                } else if self.question().is_some() {
                    "Answer this question"
                } else {
                    "Message this bruh"
                };
                parts.push(note("crew-message-caption", caption).height(22));
                let field = composer(WRITE, caption, self.rev, self.draft(), |s| {
                    let caret = s.len();
                    edit(Edit::Draft(s, Some(caret)))
                })
                .height(if compact { 52 } else { 82 });
                parts.push(if self.room().is_some() {
                    self.mentions.bind(field)
                } else {
                    field
                });
                if self.tab == Tab::Chat {
                    if self.mentions.visible() {
                        parts.push(self.mentions.view());
                    }
                    parts.push(
                        row([
                            spacer(),
                            button(
                                "crew-send",
                                if self.room().is_some() {
                                    "Post"
                                } else {
                                    "Send"
                                },
                                edit(Edit::Review(Intent::Send)),
                            )
                            .enabled(enabled && !self.draft().trim().is_empty())
                            .width(88)
                            .background(appearance::theme().selection)
                            .corner_radius(8),
                        ])
                        .height(34),
                    );
                }
            }
        }
        if self.tab != Tab::Chat && self.count() > 0 {
            let (negative, positive) = match self.request() {
                Some(Request::Run(_)) => ("Dismiss", Some("Run")),
                Some(Request::Item(item)) if item.approval.is_some() => {
                    ("Decline", Some("Approve"))
                }
                Some(Request::Item(_)) => ("Dismiss", self.question().map(|_| "Answer")),
                None => ("Decline", Some(imports::APPROVE_MEMORY)),
            };
            let mut actions = vec![button(
                "crew-decline",
                negative,
                edit(Edit::Review(Intent::Decide(false))),
            )
            .enabled(enabled)];
            if let Some(title) = positive {
                actions.push(
                    button(
                        "crew-approve",
                        title,
                        edit(Edit::Review(Intent::Decide(true))),
                    )
                    .enabled(
                        enabled && (self.question().is_none() || !self.draft().trim().is_empty()),
                    ),
                );
            }
            parts.push(row(actions).gap(8).height(34));
        }
    }

    pub(in crate::dock) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let theme = appearance::theme();
        #[cfg(target_os = "macos")]
        if self.review.is_none() {
            if let Some(form) = self.form.as_ref().filter(|f| !f.discarding) {
                if let Some(leads) = &form.leads {
                    if bounds.height < 528. || self.dialog_error.is_some() {
                        return Some(lead_dialog(form, leads.first, &leads.choices, bounds));
                    }
                }
                if let Some(create) = &form.profile {
                    return form.new.then(|| create.dialog(self, form, bounds));
                }
            }
        }
        let width = (bounds.width - 24.).clamp(0., 538.);
        let mut height = (bounds.height - 24.).clamp(0., 504.);
        let mut parts = Vec::new();
        let (back, submit, key, event, enabled) = if let Some(review) = &self.review {
            parts.push(heading("crew-title", format!("{}?", review.title)).height(28));
            parts.push(document(
                "crew-review-text",
                "Review Crew changes",
                review.summary.clone(),
            ));
            (
                if self.form.is_some() {
                    "Back"
                } else {
                    "Cancel"
                },
                review.title,
                "crew-confirm",
                Edit::Confirm(self.review_id),
                true,
            )
        } else {
            let f = self.form.as_ref()?;
            if f.discarding {
                height = height.min(170.);
                parts.push(heading("crew-title", "Discard changes?").height(26));
                parts.push(note("crew-warning", "Your edits haven’t been saved."));
                (
                    "Keep editing",
                    "Discard",
                    "crew-discard",
                    Edit::Discard,
                    true,
                )
            } else {
                let title = match (f.room, f.new) {
                    (true, true) => NEW_ROOM,
                    (true, false) => ROOM_SETTINGS,
                    (false, true) => "New bruh",
                    (false, false) => "Edit bruh",
                };
                parts.push(heading("crew-title", title).height(26));
                parts.push(note("crew-label", "Name").height(20));
                parts.push(
                    peel::input("crew-name", "Name", &f.fields.name, |s| edit(Edit::Name(s)))
                        .height(34),
                );
                if f.room {
                    parts.push(
                        note(
                            "crew-members-label",
                            "Members · Select a name to include or remove it",
                        )
                        .height(24),
                    );
                    let members =
                        Rows::new(self.snapshot.bruhs.iter().enumerate().map(|(i, b)| {
                            let selected = f.fields.members.contains(&b.agent_id);
                            let member = Item::new(i as u64, b.name.as_str());
                            if cfg!(target_os = "macos") {
                                member.checked(selected)
                            } else {
                                member.trailing(if selected { "Included" } else { "Add" })
                            }
                        }))
                        .expect("distinct Crew members");
                    let list = list_box("crew-members", "Room members", members, |i| {
                        edit(Edit::Member(i, None))
                    });
                    parts.push(if cfg!(target_os = "macos") {
                        list.on_check(|id, checked| edit(Edit::Member(id, Some(checked))))
                    } else {
                        list
                    });
                    let lead = f.fields.lead.as_ref().map_or_else(
                        || NO_LEAD.to_string(),
                        |id| author_name(id, &self.snapshot.bruhs),
                    );
                    let toggle =
                        button("crew-lead", format!("Lead · {lead}"), edit(Edit::Lead)).height(34);
                    #[cfg(target_os = "macos")]
                    let toggle = toggle.expanded(f.leads.is_some());
                    parts.push(toggle);
                    #[cfg(target_os = "macos")]
                    if let Some(leads) = &f.leads {
                        parts.push(lead_list(f, leads.first, &leads.choices).height(96));
                    }
                    if !f.new {
                        parts.push(
                            button(
                                "crew-delete-room",
                                DELETE_ROOM,
                                edit(Edit::Review(Intent::DeleteRoom)),
                            )
                            .enabled(self.deletable().is_some())
                            .height(32),
                        );
                    }
                } else {
                    parts.push(note("crew-job-label", "Instructions").height(22));
                    parts.push(composer(
                        "crew-job",
                        "Instructions",
                        self.rev,
                        &f.instructions,
                        |s| edit(Edit::Instructions(s)),
                    ));
                    let model = if f.model.is_empty() {
                        "Choose a model"
                    } else {
                        &f.model
                    };
                    parts.push(
                        button(
                            "crew-model",
                            format!("Model · {model}"),
                            edit(Edit::NextModel),
                        )
                        .height(34)
                        .enabled(!f.choices.is_empty()),
                    );
                    parts.push(
                        note(
                            "crew-project",
                            if f.project.is_empty() {
                                "No project"
                            } else {
                                &f.project
                            },
                        )
                        .height(38),
                    );
                }
                if let Some(e) = &self.dialog_error {
                    parts.push(note("crew-dialog-error", e).height(42));
                }
                (
                    "Cancel",
                    "Review",
                    "crew-review",
                    Edit::Review(Intent::Save),
                    f.room || !f.choices.is_empty(),
                )
            }
        };
        parts.push(
            row([
                spacer(),
                button("crew-cancel", back, edit(Edit::Cancel))
                    .enabled(!self.saving)
                    .width(102),
                button(
                    key,
                    if self.saving { "Saving…" } else { submit },
                    edit(event),
                )
                .enabled(enabled && !self.saving)
                .width(142)
                .background(theme.selection)
                .corner_radius(8),
            ])
            .height(34)
            .gap(6),
        );
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column(parts)
                .gap(8)
                .padding(16)
                .background(theme.surface)
                .corner_radius(14),
            dismiss: edit(Edit::Cancel),
        })
    }
}

impl Sidebar {
    pub(in crate::dock) fn agents_tabs(&self) -> Option<View<Action>> {
        (cfg!(target_os = "macos") && self.crew_available()).then(|| {
            appearance::controls().segmented(
                "agents-tabs",
                appearance::theme().surface,
                [
                    (
                        "agents-crew",
                        "Crew",
                        action(Event::AgentsTab(Page::Crew)),
                        self.dock.page == Page::Crew,
                    ),
                    (
                        "agents-workflows",
                        "Workflows",
                        action(Event::AgentsTab(Page::Automations)),
                        self.dock.page == Page::Automations,
                    ),
                ],
            )
        })
    }
    pub(crate) fn crew_sidebar(&self) -> View<Action> {
        let page = &self.dock.crew;
        let enabled = self.can_change_automations() && page.writable();
        if let Some(tabs) = self.agents_tabs() {
            let body = if page.targets.is_empty() && !page.loading && page.error.is_none() {
                column([note("crew-no-members", NO_BRUHS_YET).height(20), spacer()])
                    .padding_xy(6, 0)
            } else {
                page.list()
            };
            return column([tabs, page.toolbar(enabled), body]).gap(4);
        }
        column([page.controls(enabled), page.list(), page.stop_all(enabled)])
            .padding(8)
            .gap(6)
    }
    pub(in crate::dock) fn crew_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        let page = &self.dock.crew;
        let enabled = self.can_change_automations() && page.writable();
        let side = self.visible && !compact;
        let pane_width = bounds.width
            - if side {
                f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
            } else {
                0.
            };
        let narrow = cfg!(target_os = "macos") && pane_width < 690.;
        let mut parts = vec![row([
            self.dock_back(compact),
            heading("crew-heading", "Crew"),
            button("crew-refresh", "Refresh", edit(Edit::Reload))
                .width(74)
                .enabled(!page.loading),
            button("crew-chat", "Chat", action(Event::Chat)).width(50),
        ])
        .height(if compact { 42 } else { 32 })
        .center_items()];
        if !side {
            parts.extend(self.agents_tabs());
            parts.push(if cfg!(target_os = "macos") {
                page.toolbar(enabled)
            } else {
                row([page.controls(enabled), page.stop_all(enabled).width(74)])
                    .gap(6)
                    .height(32)
            });
            if !page.targets.is_empty() {
                parts.push(page.list().height(114));
            }
        }
        if let Some(error) = &page.error {
            parts.push(note("crew-error", error).height(44));
        }
        if page.loading {
            parts.push(note("crew-load", "Loading Crew…"));
        } else if page.detail.is_some() {
            if let Some(header) = cfg!(target_os = "macos")
                .then(|| page.mac_header(enabled, narrow))
                .flatten()
            {
                parts.push(header);
            } else {
                let mut heading_row = Vec::new();
                if let Some(b) = page.bruh() {
                    let style = face_view(&b.look, b.status, 0, true).style;
                    let mut scene = peel::Scene::new(appearance::theme().window);
                    for dot in bruhs_models::logic::dither::bruh_dots_styled(34., &style) {
                        scene.fill(
                            dot.x - dot.radius,
                            dot.y - dot.radius,
                            2. * dot.radius,
                            2. * dot.radius,
                            peel::Rgb::from_hex(dot.rgb_in(&style)),
                        );
                    }
                    heading_row.push(
                        peel::canvas(
                            "crew-face",
                            format!("{} · {}", b.name, b.status.label()),
                            scene,
                        )
                        .width(34)
                        .height(34),
                    );
                    heading_row.push(heading("crew-name-heading", &b.name));
                    let stop = if b.status == BruhStatus::Paused {
                        "Resume"
                    } else {
                        "Stop"
                    };
                    heading_row.push(
                        button("crew-stop", stop, edit(Edit::Review(Intent::Stop)))
                            .enabled(enabled)
                            .width(76),
                    );
                } else if let Some(r) = page.room() {
                    heading_row.push(heading("crew-name-heading", &r.name));
                }
                heading_row.push(
                    button("crew-edit", "Settings", edit(Edit::Modify))
                        .enabled(enabled)
                        .width(84),
                );
                parts.push(row(heading_row).height(34).center_items());
                if let (Some(a), Some(b)) = (page.agent(), page.bruh()) {
                    parts.push(
                        note(
                            "crew-job-line",
                            format!(
                                "{} · {} · {}",
                                b.status.label(),
                                b.access.level.label(),
                                job_line(&a.instructions)
                            ),
                        )
                        .height(24),
                    );
                }
            }
            page.content(
                &mut parts,
                enabled,
                compact || narrow || (page.profile_open() && pane_width < 784.),
                pane_width,
            );
            #[cfg(target_os = "macos")]
            if !page.profile_open() {
                page.screen(&mut parts, pane_width, bounds.height, compact);
            }
            if page.routine_agent().is_some() && !page.profile_open() {
                self.automation_content(&mut parts, compact, pane_width);
            }
        } else if cfg!(target_os = "macos") && page.error.is_none() {
            parts.push(page.welcome(enabled, pane_width));
        } else if page.error.is_none() {
            parts.push(heading("crew-empty", NO_BRUHS_YET).height(36));
            parts.push(note(
                "crew-explainer",
                "Create a bruh to give it a job, then add it to a room.",
            ));
        }
        let main = column(parts)
            .gap(if compact { 6 } else { 10 })
            .padding(if compact { 10 } else { 18 });
        #[cfg(target_os = "macos")]
        let main = if (page.tab == Tab::Computer || page.targets.is_empty())
            && main.natural_height() > bounds.height
        {
            main.scroll_y_fit("crew-computer-scroll")
                .scroll_label("Computer")
        } else {
            main
        };
        row(side.then(|| self.sidebar(false)).into_iter().chain([main])).gap(0)
    }
}

#[cfg(target_os = "macos")]
fn lead_list(form: &Form, first: u64, choices: &[(String, String)]) -> View<Action> {
    let active = form.fields.lead.as_deref().unwrap_or_default();
    let mut selected = first;
    let rows = Rows::new((first..).zip(choices).map(|(id, (agent, name))| {
        if agent == active {
            selected = id;
        }
        Item::new(id, name.as_str()).trailing(if agent == active { "Selected" } else { "" })
    }))
    .expect("distinct lead choices");
    list_box("crew-leads", ROOM_LEAD, rows, |id| {
        edit(Edit::ChooseLead(id))
    })
    .initial_selection(selected)
}

#[cfg(target_os = "macos")]
fn lead_dialog(
    form: &Form,
    first: u64,
    choices: &[(String, String)],
    bounds: Rect,
) -> Dialog<Action> {
    let width = (bounds.width - 24.).clamp(0., 420.);
    let height = (bounds.height - 24.).clamp(0., 386.);
    let cancel = edit(Edit::Cancel);
    let list = lead_list(form, first, choices);
    Dialog {
        bounds: Rect {
            x: (bounds.width - width) * 0.5,
            y: (bounds.height - height) * 0.5,
            width,
            height,
        },
        body: column([
            heading("crew-title", ROOM_LEAD).height(26),
            list,
            row([
                spacer(),
                button("crew-cancel", "Cancel", cancel.clone()).width(102),
            ])
            .height(34),
        ])
        .padding(16)
        .gap(8)
        .background(appearance::theme().surface)
        .corner_radius(14),
        dismiss: cancel,
    }
}
