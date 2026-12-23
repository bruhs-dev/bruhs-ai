use super::*;
use peel::{document, editor, input, TextBuffer};

fn message(key: Key, text: impl Into<String>) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            text: appearance::theme().secondary,
            wrap_label: true,
            ..Default::default()
        })
        .height(42)
}
fn preview(key: Key, title: &str, text: &str) -> View<Action> {
    let mut buffer = TextBuffer::default();
    buffer.push_styled(text, appearance::theme().body);
    document(key, title, buffer.snapshot())
}
fn control(key: Key, title: &str, change: Edit) -> View<Action> {
    button(key, title, edit(change)).height(32)
}

impl Form {
    fn tabs(&self) -> View<Action> {
        row([
            ("move-in-openclaw", "OpenClaw", MoveInTab::OpenClaw),
            ("move-in-hermes", "Hermes Agent", MoveInTab::Hermes),
            ("move-in-prompt", BY_PROMPT_TAB, MoveInTab::ByPrompt),
        ]
        .into_iter()
        .map(|(key, title, tab)| {
            let active = self.tab == tab;
            let button = control(key, title, Edit::Tab(tab)).radio_group("move-in-tabs", active);
            if active {
                button
                    .background(appearance::theme().selection)
                    .corner_radius(7)
            } else {
                button
            }
        }))
        .gap(4)
        .height(34)
    }

    fn persona(&self, body: &mut Vec<View<Action>>) -> Vec<View<Action>> {
        body.push(self.tabs());
        body.push(message("move-in-privacy", AGENTS_PRIVACY));
        body.push(
            row([
                input(
                    FOLDER_FIELD,
                    "Folder or default locations",
                    &self.pane().folder,
                    |text| edit(Edit::Folder(text)),
                )
                .on_submit(edit(Edit::Scan)),
                control("move-in-look", LOOK_HERE, Edit::Scan).width(92),
                control("move-in-choose", CHOOSE_FOLDER, Edit::Choose).width(128),
            ])
            .height(34)
            .gap(6),
        );
        let pane = self.pane();
        let mut actions = Vec::new();
        if let Some(scan) = &pane.scan {
            body.push(message(
                "move-in-locations",
                looked_in_line(&scan.looked_in),
            ));
            if let Some(candidate) = self.selected() {
                if cfg!(target_os = "macos") && scan.personas.len() > 1 {
                    let rows =
                        Rows::new(scan.personas.iter().enumerate().map(|(index, persona)| {
                            let name = without_hidden_chars(&persona.name);
                            let path = without_hidden_chars(&persona.folder);
                            let row = Item::new(pane.first + index as u64, name)
                                .detail(path.clone())
                                .tooltip(path.as_str());
                            if pane.index == index {
                                row.trailing("Selected")
                            } else {
                                row
                            }
                        }))
                        .expect("distinct persona rows")
                        .with_row_tab_stops();
                    let height = if scan.personas.len() == 2 { 144 } else { 192 };
                    body.push(
                        list_box(PERSONAS, "Detected personas", rows, |id| {
                            edit(Edit::ChoosePersona(id))
                        })
                        .active_row(pane.first + pane.index as u64)
                        .height(height),
                    );
                }
                let mut text = format!("{}\n{}\n\n", candidate.name, candidate.folder);
                text.push_str(&persona_lines(candidate).join("\n"));
                text.push_str("\n\nJob\n");
                text.push_str(&candidate.instructions);
                if !candidate.memory.is_empty() {
                    text.push_str("\n\nProposed memory\n");
                    text.push_str(&candidate.memory);
                }
                body.push(preview(
                    "move-in-preview",
                    "Review persona",
                    &without_hidden_chars(&text),
                ));
                if scan.personas.len() > 1 {
                    actions.push(
                        control(
                            "move-in-next",
                            &format!("Next ({}/{})", pane.index + 1, scan.personas.len()),
                            Edit::Cycle,
                        )
                        .width(144),
                    );
                }
                actions.push(control("move-in-make", MAKE_BRUH, Edit::Make).width(152));
            } else {
                body.push(message(
                    "move-in-empty",
                    if self.tab == MoveInTab::OpenClaw {
                        NONE_FOUND_OPENCLAW
                    } else {
                        NONE_FOUND_HERMES
                    },
                ));
                body.push(spacer());
            }
        } else {
            if self.loading {
                body.push(message("move-in-reading", "Looking for personas…"));
            }
            body.push(spacer());
        }
        actions
    }
    fn prompt(&self, body: &mut Vec<View<Action>>) -> Vec<View<Action>> {
        body.push(self.tabs());
        body.push(
            row([
                message("move-in-explanation", MOVE_IN_HINT),
                control("move-in-copy", COPY_PROMPT, Edit::Copy).width(116),
            ])
            .height(42),
        );
        body.push(preview("move-in-question", "Prompt", MOVE_IN_PROMPT));
        body.push(label("move-in-answer-label", THEIR_ANSWER).height(20));
        body.push(editor(
            ANSWER,
            THEIR_ANSWER,
            self.serial,
            &self.answer,
            |answer| edit(Edit::Answer(answer)),
        ));
        let recipient = self.person().map_or_else(
            || {
                if self.fetching {
                    "Loading crew…"
                } else {
                    "Choose a bruh"
                }
            },
            |p| p.name.as_str(),
        );
        body.push(
            row([
                label("move-in-for", FOR_BRUH).width(88),
                control("move-in-target", recipient, Edit::Target).enabled(
                    self.crew
                        .as_ref()
                        .is_some_and(|crew| !crew.people.is_empty()),
                ),
                refresh(self),
            ])
            .height(34)
            .gap(6)
            .center_items(),
        );
        vec![
            control("move-in-make", MAKE_A_BRUH, Edit::Make).width(122),
            control("move-in-propose", PROPOSE_MEMORY, Edit::Submit)
                .width(146)
                .enabled(self.person().is_some() && !self.answer.trim().is_empty()),
        ]
    }

    fn create(&self, prefill: &ImportPrefill, body: &mut Vec<View<Action>>) -> Vec<View<Action>> {
        body.push(
            row([
                input("move-in-name", "Name", &prefill.draft.name, |value| {
                    edit(Edit::Name(value))
                }),
                refresh(self),
            ])
            .gap(6)
            .height(34),
        );
        body.push(label("move-in-job-label", "Job").height(20));
        body.push(editor(
            "move-in-job",
            "Job",
            self.serial,
            &prefill.draft.instructions,
            |v| edit(Edit::Job(v)),
        ));
        if !prefill.memory.is_empty() {
            body.push(
                label(
                    "move-in-memory-label",
                    "Proposed memory · requires separate approval",
                )
                .height(24),
            );
            body.push(preview(
                "move-in-memory",
                "Memory proposal",
                &prefill.memory,
            ));
        }
        body.push(message(
            "move-in-access",
            format!("{STARTS_READ_ONLY} Model: {}", prefill.draft.model),
        ));
        vec![
            control("move-in-back", "Back", Edit::Back).width(74),
            control("move-in-create", "Create bruh", Edit::Submit)
                .width(130)
                .enabled(self.crew.is_some()),
        ]
    }

    fn contents(&self, crew_available: bool) -> Vec<View<Action>> {
        let mut body = vec![heading(
            "move-in-title",
            if self.creation.is_some() && self.receipt.is_none() {
                "New bruh"
            } else {
                MOVE_IN_TITLE
            },
        )
        .height(28)];
        let mut actions = if let Some(receipt) = &self.receipt {
            body.push(heading("move-in-created", &receipt.name).height(26));
            body.push(message("move-in-result", receipt.status.clone()));
            if let Some(memory) = &receipt.unconfirmed {
                body.push(preview("move-in-unsaved", "Unconfirmed memory", memory));
            } else {
                body.push(spacer());
            }
            if crew_available {
                vec![control(
                    "move-in-open-bruh",
                    "Open bruh",
                    Edit::OpenBruh(receipt.id.clone()),
                )
                .width(140)]
            } else {
                Vec::new()
            }
        } else if self.saving {
            body.push(message(
                "move-in-busy",
                "Waiting for the background service…",
            ));
            body.push(spacer());
            Vec::new()
        } else if let Some((_, prefill)) = &self.creation {
            self.create(prefill, &mut body)
        } else if self.tab == MoveInTab::ByPrompt {
            self.prompt(&mut body)
        } else {
            self.persona(&mut body)
        };
        if !self.status.is_empty() {
            body.push(message("move-in-status", self.status.clone()));
        }
        if self
            .crew
            .as_ref()
            .is_some_and(|crew| crew.people.is_empty())
            && self.creation.is_none()
            && self.receipt.is_none()
            && self.tab == MoveInTab::ByPrompt
        {
            body.push(label("move-in-no-crew", NO_BRUHS).height(20));
        }
        actions.insert(0, spacer());
        actions.insert(
            0,
            control(
                "move-in-close",
                if self.receipt.is_some() {
                    "Done"
                } else {
                    "Cancel"
                },
                Edit::Close,
            )
            .width(78)
            .enabled(!self.saving),
        );
        if cfg!(target_os = "macos")
            && self.source().is_some()
            && self.creation.is_none()
            && self.receipt.is_none()
            && self
                .pane()
                .scan
                .as_ref()
                .is_some_and(|scan| scan.personas.len() > 1)
        {
            let content = body.split_off(1);
            body.push(
                column(content)
                    .gap(8)
                    .scroll_y("move-in-options", 448)
                    .scroll_label("Review detected personas"),
            );
        }
        body.push(row(actions).gap(7).height(34));
        body
    }
}
fn refresh(form: &Form) -> View<Action> {
    control(
        "move-in-refresh",
        if form.fetching {
            "Loading…"
        } else {
            "Refresh"
        },
        Edit::Load,
    )
    .width(100)
    .enabled(!form.fetching)
}

impl Sidebar {
    fn welcome_view(&self, narrow: bool) -> Vec<View<Action>> {
        let theme = appearance::theme();
        static FACE: std::sync::LazyLock<peel::Drawing> = std::sync::LazyLock::new(|| {
            let items = bruhs_models::logic::dither::bruh_dots(64.)
                .into_iter()
                .map(|dot| {
                    let peel::Rgb(r, g, b) = peel::Rgb::from_hex(dot.rgb());
                    let points = (0..12)
                        .map(|i| {
                            let (sin, cos) = (f64::from(i) * std::f64::consts::TAU / 12.).sin_cos();
                            (
                                f64::from(dot.x) + cos * f64::from(dot.radius),
                                f64::from(dot.y) + sin * f64::from(dot.radius),
                            )
                        })
                        .collect();
                    peel::DrawItem::Path {
                        points,
                        closed: true,
                        fill: Some([r, g, b, 255]),
                        stroke: None,
                    }
                })
                .collect();
            peel::Drawing {
                background: [0; 4],
                items,
            }
        });
        let mut actions = vec![row([
            peel::drawing("welcome-face", "bruhs", FACE.clone(), |_| None).width(64),
            spacer(),
        ])
        .height(64)];
        let mut add =
            |key, title: &str, name_key, name: &str, detail_key, detail: &str, destination| {
                let go = control(key, title, Edit::Go(destination))
                    .width(116)
                    .control_style(ControlStyle {
                        border: Some(appearance::pane_border(theme.surface)),
                        fill: Some(theme.surface),
                        radius: 7,
                        text: appearance::small_action(),
                        accessibility_label: Some(format!("{title}, {detail}")),
                        ..Default::default()
                    });
                let lines = detail
                    .chars()
                    .count()
                    .div_ceil(if narrow { 35 } else { 31 })
                    .clamp(1, 8);
                let h = u16::try_from(lines).expect("bounded welcome text") * 20;
                let copy = column([
                    label(name_key, name).height(22),
                    message(detail_key, detail).height(h),
                ])
                .gap(3)
                .height(h + 25);
                actions.push(if narrow {
                    column([copy, row([go, spacer()]).height(32)])
                        .gap(8)
                        .height(h + 65)
                } else {
                    row([copy, go]).center_items().gap(12).height(h + 28)
                });
            };
        if self.dock.runtimes.available() {
            add(
                "welcome-open-agents",
                "View agents",
                "welcome-agent-title",
                "Coding agents",
                "welcome-providers",
                &self.dock.runtimes.welcome_summary(),
                Destination::Agents,
            );
        }
        if self.can_choose_project() {
            let description = if self.offers_clone() {
                "Open a local folder or clone a Git repository."
            } else {
                "Open a local project folder."
            };
            add(
                "welcome-open-project",
                "Add project",
                "welcome-project-title",
                "Projects",
                "welcome-projects",
                description,
                Destination::Project,
            );
        }
        if self.dock.phone.available {
            add(
                "welcome-open-phone",
                "Set up phone",
                "welcome-mobile-title",
                "Mobile app",
                "welcome-phone",
                "Pair your phone with this host.",
                Destination::Phone,
            );
        }
        if self
            .live
            .as_ref()
            .is_some_and(|live| !live.read_only_store())
            && self.dock.library.writable
        {
            if self.dock.imports.host.is_some() {
                add(
                    "welcome-import",
                    "Import thread",
                    "welcome-thread-title",
                    "Conversations",
                    "welcome-chats",
                    "Review an existing conversation.",
                    Destination::Thread,
                );
            }
            if self.dock.move_in.host.is_some() {
                add(
                    "welcome-move-in",
                    MOVE_IN_TITLE,
                    "welcome-crew-title",
                    "Crew",
                    "welcome-personas",
                    "Bring a persona or memory into your crew.",
                    Destination::Move,
                );
            }
        }
        vec![
            row([
                heading("welcome-title", "Welcome to bruhs"),
                control("welcome-close", "×", Edit::Close)
                    .width(32)
                    .control_style(ControlStyle {
                        accessibility_label: Some("Close".into()),
                        ..Default::default()
                    }),
            ])
            .height(32)
            .center_items(),
            spacer()
                .height(1)
                .background(appearance::pane_border(theme.surface)),
            column(actions)
                .padding_xy(12, 8)
                .gap(20)
                .scroll_y_fit("welcome-actions")
                .scroll_label("Set up this device"),
        ]
    }
    pub(in crate::dock) fn move_in_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let welcome = self.dock.move_in.welcome.is_some();
        let width = (bounds.width - 24.).clamp(0., if welcome { 448. } else { 680. });
        let height = (bounds.height - 24.).clamp(0., if welcome { 564. } else { 584. });
        let body = if welcome {
            self.welcome_view(bounds.width < 740.)
        } else {
            self.dock
                .move_in
                .form
                .as_ref()?
                .contents(self.crew_available())
        };
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: column(body)
                .padding(18)
                .gap(8)
                .background(appearance::theme().surface)
                .corner_radius(14),
            dismiss: edit(Edit::Close),
        })
    }
}
