use super::*;

fn list(name: &'static str, items: Vec<Item>) -> View<Action> {
    if items.is_empty() {
        return label("linked-no-options", "No choices available.").height(36);
    }
    list_box(CHOICES, name, shared_rows(items), |id| {
        event(Edit::Select(id))
    })
    .wrap_navigation()
    .height(220)
}

impl Page {
    pub(super) fn option_rows(&self, t: &LinkedThreadSummary) -> Vec<(OptionKind, String, String)> {
        let mut rows = Vec::new();
        for option in model_options(&t.checkout.model) {
            let current = self.controls.options.effective(&option);
            for &(value, title) in option.choices {
                let mark = if value == current { "✓ " } else { "" };
                rows.push((
                    option.kind,
                    value.into(),
                    format!("{mark}{} · {title}", option.label),
                ))
            }
        }
        rows
    }

    pub(in super::super) fn inline_decision(&self) -> Option<View<Action>> {
        let c = &self.controls;
        let [request] = c.approvals.as_slice() else {
            return None;
        };
        if request.id.is_empty() || self.draft.locked() || self.draft.sending() || self.draft.fresh
        {
            return None;
        }
        let host = &self.sources[self.source].title;
        let name = format!("Approve {} on {host}?", request.tool);
        let (text, height) = c.preview.get_or_init(|| {
            let json = serde_json::to_string_pretty(&request.input)
                .unwrap_or_else(|_| request.input.to_string());
            let lines = u16::try_from(json.lines().take(9).count()).unwrap_or(9);
            let mut body = TextBuffer::default();
            body.push(&json);
            (
                body.snapshot().start_at_top(true),
                (lines * 18 + 16).clamp(58, 160),
            )
        });
        let action = |id, label: &'static str, allow| {
            appearance::controls()
                .small_button(
                    id,
                    label,
                    None,
                    event(Edit::Decide(c.generation, allow)),
                    bruhs_ui::controls::ButtonStyle::Outline,
                    appearance::theme().window,
                )
                .accessibility(format!("{label} · {} on {host}", request.tool))
                .width(if allow { 104 } else { 68 })
        };
        let theme = appearance::theme();
        let card = column([
            label("linked-decision-tool", name).height(24),
            document("linked-decision-input", "Requested operation", text.clone()).height(*height),
            row([
                action("linked-decision-deny", "Deny", false),
                action("linked-decision-allow", "Allow once", true),
                peel::spacer(),
            ])
            .gap(8)
            .height(32),
        ])
        .gap(6)
        .padding(10)
        .background(theme.window)
        .corner_radius(8);
        Some(
            column([card])
                .padding(1)
                .background(appearance::card_ring(theme.window))
                .corner_radius(9)
                .height(*height + 90),
        )
    }

    pub(in super::super) fn project_bar(&self, t: &LinkedThreadSummary) -> View<Action> {
        self.project_toolbar(t, false).0
    }

    pub(in super::super) fn project_toolbar(
        &self,
        t: &LinkedThreadSummary,
        compact: bool,
    ) -> (View<Action>, u16) {
        let c = &self.controls;
        let can_change = !self.draft.sending() && !self.draft.locked();
        let show = |screen| event(Edit::Show(c.generation, screen));
        let mut buttons = vec![button(
            "linked-model-picker",
            format!("Model · {}", t.checkout.model),
            show(Screen::Models),
        )
        .enabled(can_change && !c.active())];
        if !model_options(&t.checkout.model).is_empty() {
            buttons.push(
                button("linked-model-options", "Options", show(Screen::Settings))
                    .width(80)
                    .enabled(can_change && !c.active()),
            );
        }
        let files = match self.draft.files.len() {
            0 => "Attach files".to_owned(),
            1 => "1 file".into(),
            n => format!("{n} files"),
        };
        buttons.push(
            button("linked-files", files, show(Screen::Files))
                .width(110)
                .enabled(can_change),
        );
        let split = buttons.len();
        if !c.approvals.is_empty() {
            buttons.push(
                button(
                    "linked-review",
                    format!("Review ({})", c.approvals.len()),
                    show(Screen::Approval(0)),
                )
                .width(110)
                .enabled(can_change),
            );
        }
        if c.active() {
            let stop = show(Screen::Stop);
            buttons.push(if self.project_open() {
                let control = button("linked-stop", "Interrupt", stop).enabled(can_change);
                crate::chat::stop_control(control, 32, false)
                    .0
                    .accessibility("Interrupt")
            } else {
                button("linked-stop", "Stop", stop)
                    .width(72)
                    .enabled(can_change)
            });
        }
        if compact && buttons.len() > split {
            let actions = buttons.split_off(split);
            return (
                column([
                    row(buttons).height(32).gap(4),
                    row(actions).height(32).gap(4),
                ])
                .height(68)
                .gap(4),
                68,
            );
        }
        (row(buttons).height(32).gap(if compact { 4 } else { 8 }), 32)
    }

    pub(in super::super) fn project_overlay(&self) -> Option<View<Action>> {
        self.project_review(188, false)
    }

    pub(in super::super) fn project_review(
        &self,
        request_height: u16,
        compact: bool,
    ) -> Option<View<Action>> {
        let c = &self.controls;
        if c.busy() {
            let message = match c.pending.as_ref().map(|(_, p)| p) {
                Some(Pending::Upload(..)) => "Uploading to the shared checkout…",
                Some(Pending::Act(_)) => "Confirming with the host…",
                Some(_) => "Checking shared access…",
                None => "Choose files to review…",
            };
            return Some(label("linked-action-busy", message).height(48));
        }
        if c.screen == Screen::Chat {
            return None;
        }
        let t = self.project_target()?;
        let key = c.generation;
        let host = &self.sources[self.source];
        let name = match c.screen {
            Screen::Chat => return None,
            Screen::Models => "Host model",
            Screen::Settings => "Model options",
            Screen::Files => "Attachments",
            Screen::Stop => "Stop the current run?",
            Screen::Approval(_) => "Review request",
        };
        let mut widgets = vec![
            row([
                button("linked-review-cancel", "Back", back()).width(76),
                heading("linked-review-title", name),
            ])
            .gap(8)
            .height(32)
            .center_items(),
            label(
                "linked-review-host",
                if compact {
                    format!("{} · {}\n{}", host.title, host.address, t.checkout.path)
                } else {
                    format!("{} · {} · {}", host.title, host.address, t.checkout.path)
                },
            )
            .height(if compact { 40 } else { 26 })
            .control_style(ControlStyle {
                wrap_label: compact,
                text: appearance::theme().secondary,
                ..Default::default()
            }),
        ];
        let confirm = |allow| event(Edit::Confirm(key, allow));
        match c.screen {
            Screen::Chat => return None,
            Screen::Models => widgets.push(list(
                "Host model",
                c.models
                    .models
                    .iter()
                    .enumerate()
                    .map(|(i, m)| {
                        let mark = if m.id == t.checkout.model { "✓ " } else { "" };
                        let starred = self.favorites.contains(&favorite_key(&m.id));
                        let star = if starred { " ★" } else { "" };
                        item(key + i as u64, &format!("{mark}{}{star}", m.label), &m.id)
                    })
                    .collect(),
            )),
            Screen::Settings => widgets.push(list(
                "Model options",
                self.option_rows(t)
                    .into_iter()
                    .enumerate()
                    .map(|(i, (_, _, title))| item(key + i as u64, &title, &t.checkout.model))
                    .collect(),
            )),
            Screen::Stop => {
                widgets.push(
                    label(
                        "linked-stop-hint",
                        format!("Stop {} on {}?", t.title, host.title),
                    )
                    .height(40),
                );
                widgets.push(button("linked-stop-confirm", "Stop run", confirm(true)).height(32));
            }
            Screen::Approval(index) => {
                let approval = c.approvals.get(index)?;
                let title = format!("Allow “{}” on {}?", approval.tool, host.title);
                widgets.push(label("linked-review-tool", title).height(32));
                let mut input = TextBuffer::default();
                input.push(
                    &serde_json::to_string_pretty(
                        &serde_json::json!({"tool":approval.tool,"input":approval.input}),
                    )
                    .ok()?,
                );
                widgets.push(
                    document(
                        "linked-review-input",
                        "Requested operation",
                        input.snapshot().start_at_top(true),
                    )
                    .height(request_height),
                );
                let mut actions = vec![
                    button("linked-approval-deny", "Deny", confirm(false)),
                    button("linked-approval-allow", "Allow once", confirm(true)),
                ];
                if c.approvals.len() > 1 {
                    actions.push(button(
                        "linked-next-request",
                        "Next request",
                        event(Edit::Show(
                            key,
                            Screen::Approval((index + 1) % c.approvals.len()),
                        )),
                    ));
                }
                widgets.push(row(actions).height(32).gap(10))
            }
            Screen::Files => {
                if let Some(prompt) = c.transfer.prompt() {
                    widgets.push(prompt);
                    widgets
                        .push(button("linked-upload", "Upload to host", confirm(true)).height(32))
                } else {
                    widgets.push(
                        button(
                            "linked-select-files",
                            "Choose files…",
                            event(Edit::Pick(key)),
                        )
                        .height(32),
                    );
                    if !self.draft.files.is_empty() {
                        widgets.push(
                            label(
                                "linked-files-help",
                                "Select a file to remove it from this message.",
                            )
                            .height(26),
                        );
                        widgets.push(list(
                            "Remove an attachment",
                            self.draft
                                .files
                                .iter()
                                .enumerate()
                                .map(|(i, f)| {
                                    item(key + i as u64, &f.name, &format!("{} bytes", f.bytes))
                                })
                                .collect(),
                        ))
                    }
                }
            }
        }
        if let Some(message) = &c.error {
            widgets.push(
                label("linked-operation-error", message.as_str())
                    .height(40)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
        }
        Some(column(widgets).gap(10))
    }
}
