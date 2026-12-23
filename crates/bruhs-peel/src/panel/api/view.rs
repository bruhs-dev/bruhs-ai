use super::*;
use crate::appearance;
use peel::{
    button, column, document, editor, heading, input, label, list_box, row, spacer, ControlStyle,
    Dialog, Rect, View,
};

fn note(key: Key, value: impl Into<String>) -> View<Action> {
    label(key, value.into()).control_style(ControlStyle {
        text: appearance::theme().secondary,
        wrap_label: true,
        ..Default::default()
    })
}
fn mark(view: View<Action>, active: bool) -> View<Action> {
    let view = view.toggled(active);
    if active {
        view.background(appearance::theme().selection)
            .corner_radius(7)
    } else {
        view
    }
}
fn control(key: Key, text: &str, action: Edit) -> View<Action> {
    button(key, text, edit(action)).control_style(ControlStyle {
        text: appearance::small_action(),
        ..Default::default()
    })
}
fn area(
    key: Key,
    title: &str,
    id: u64,
    value: &str,
    on_edit: fn(String) -> Action,
) -> View<Action> {
    let theme = appearance::theme();
    editor(key, title, id, value, on_edit).control_style(ControlStyle {
        text_padding: Some((10, 8)),
        fill: Some(theme.surface),
        ..appearance::outline(&theme, theme.surface)
    })
}
fn response_info(response: &ApiResponse, width: u16) -> View<Action> {
    use peel::Rgb;
    let theme = appearance::theme();
    let colors = appearance::prose().palette;
    let badge = |key, value: String, ink, fill| {
        let mut text = appearance::small_label();
        text.foreground = Some(ink);
        let width = appearance::small_action_width(&value, text.size).saturating_add(12);
        label(key, value)
            .control_style(ControlStyle {
                text,
                centered: true,
                ..Default::default()
            })
            .width(width)
            .background(fill)
            .corner_radius(4)
    };
    let (ink, tint, opacity) = if response.status < 400 {
        (
            appearance::fruit(0x7fcc6e, 0x245521),
            appearance::fruit(0x3f9931, 0x287124),
            36,
        )
    } else {
        (
            appearance::danger_text(),
            appearance::fruit(0xdf3f37, 0xa92e37),
            41,
        )
    };
    let neutral = Rgb::from_hex(colors.text[3]);
    let mut parts = vec![row([
        badge(
            "api-response-status",
            format!("HTTP {}", response.status),
            ink,
            appearance::overlay(theme.window, tint, opacity),
        ),
        badge(
            "api-response-time",
            format!("{} ms", response.elapsed_ms),
            neutral,
            theme.surface,
        ),
        badge(
            "api-response-size",
            format!("{} bytes", response.size_bytes),
            neutral,
            theme.surface,
        ),
        spacer(),
    ])
    .gap(6)
    .height(22)];
    if response.redacted {
        parts.push(
            row([
                badge(
                    "api-response-redacted",
                    "Credentials redacted".into(),
                    Rgb::from_hex(colors.accent[3]),
                    appearance::overlay(theme.window, Rgb::from_hex(colors.accent[5]), 41),
                ),
                spacer(),
            ])
            .height(22),
        );
    }
    let hint = if width >= 410 { 20 } else { 38 };
    parts.push(
        note(
            "api-response-hint",
            "Response from the last send. HTML is displayed as text.",
        )
        .height(hint),
    );
    column(parts)
        .gap(5)
        .height(hint + if response.redacted { 54 } else { 27 })
}

fn review_document(text: &str) -> View<Action> {
    let mut data = TextBuffer::default();
    data.push(text);
    document(
        "api-review-text",
        "Review API action",
        data.snapshot().start_at_top(true),
    )
}

impl Client {
    fn request_controls(&self, parts: &mut Vec<View<Action>>, write: bool) {
        let d = &self.draft;
        if !write {
            parts.push(
                note(
                    "api-read-only",
                    "Read-only workspace. Request editing and sending are unavailable.",
                )
                .height(54),
            );
            let mut data = TextBuffer::default();
            data.push(&format!(
                "{}\n{} {}\n\n{}\n\n{}",
                d.request.name, d.request.method, d.request.url, d.headers, d.request.body
            ));
            parts.push(document(
                "api-read-only-request",
                "Saved request",
                data.snapshot().start_at_top(true),
            ));
            return;
        }
        parts.push(
            row([
                control("api-new", "New", Edit::New),
                control("api-import", "Import cURL", Edit::Import),
                control("api-save", "Save", Edit::Save).enabled(self.snapshot.is_some()),
            ])
            .height(30)
            .gap(6),
        );
        parts.push(
            input("api-name", "Request name", &d.request.name, |s| {
                edit(Edit::Text(Field::Name, s))
            })
            .height(32),
        );
        parts.push(
            row([
                input("api-method", "HTTP method", &d.request.method, |s| {
                    edit(Edit::Text(Field::Method, s))
                })
                .width(78),
                input("api-url", "Request URL", &d.request.url, |s| {
                    edit(Edit::Text(Field::Url, s))
                }),
            ])
            .height(32)
            .gap(6),
        );
        let tab = |key, title, part| mark(control(key, title, Edit::Part(part)), self.part == part);
        parts.push(
            row([
                tab("api-headers", "Headers", Part::Headers),
                tab("api-body", "Body", Part::Body),
                tab("api-values", "Variables", Part::Values),
                tab("api-secrets", "Keychain", Part::Secrets),
            ])
            .height(30)
            .gap(4),
        );
        let (title, content, hint) = match self.part {
            Part::Headers => (
                "Request headers",
                &d.headers,
                "One header per line. Use keychain references for sensitive values.",
            ),
            Part::Body => (
                "Request body",
                &d.request.body,
                "Write {{variable}} to insert an environment value.",
            ),
            Part::Values => (
                "Environment values",
                &d.values,
                "One name=value per line. Saving stores ordinary values as plain text in this project.",
            ),
            Part::Secrets => (
                "Keychain references",
                &d.secrets,
                "Enter name=credential_name. Save actual values separately in the keychain.",
            ),
        };
        parts.push(note("api-hint", hint).height(46));
        parts.push(area(
            "api-content",
            title,
            self.editor_id,
            content,
            |text| edit(Edit::Text(Field::Content, text)),
        ));
        if self.part == Part::Secrets {
            parts.push(control("api-credential", "Save credential…", Edit::Credential).height(32));
        }
        parts.push(
            mark(
                button("api-send", "Review and send", edit(Edit::Send)),
                true,
            )
            .height(34),
        );
    }
    fn list(&self, name: &str) -> View<Action> {
        let mut rows = self.rows.clone();
        if cfg!(target_os = "macos") && self.tab == Tab::Response {
            let theme = appearance::theme();
            let edge = appearance::pane_border(theme.window);
            rows = rows.with_headers(|_| 1).with_cards(peel::CardStyle {
                fill: theme.window,
                ring: edge,
                divider: edge,
                radius: 8,
                max_width: 0,
                margin: 0,
            });
        }
        list_box(LIST, name, rows, |i| edit(Edit::Select(i)))
            .initial_selection(self.first)
            .wrap_navigation()
    }
    fn response_controls(&self, parts: &mut Vec<View<Action>>, write: bool, width: u16) {
        let Some(response) = &self.response else {
            return;
        };
        if cfg!(target_os = "macos") {
            parts.push(response_info(response, width));
            let tabs = appearance::controls().segmented_fit(
                "api-response-tabs",
                appearance::theme().window,
                [
                    ("api-json", "JSON tree", Display::Json),
                    ("api-response-body", "Body", Display::Body),
                    ("api-response-headers", "Headers", Display::Headers),
                ]
                .map(|(key, title, mode)| {
                    (key, title, edit(Edit::Display(mode)), self.display == mode)
                }),
            );
            parts.push(row([tabs, spacer()]).height(32));
        } else {
            let tab = |k, title, d| mark(control(k, title, Edit::Display(d)), self.display == d);
            parts.push(
                note(
                    "api-response-status",
                    format!(
                        "HTTP {} · {} ms · {} bytes{}",
                        response.status,
                        response.elapsed_ms,
                        response.size_bytes,
                        if response.redacted {
                            " · Redacted"
                        } else {
                            ""
                        }
                    ),
                )
                .height(38),
            );
            parts.push(
                row([
                    tab("api-response-body", "Body", Display::Body),
                    tab("api-response-headers", "Headers", Display::Headers),
                    tab("api-json", "JSON", Display::Json),
                ])
                .height(30)
                .gap(6),
            );
        }
        if self.display == Display::Json {
            if !self.rows.items().is_empty() {
                parts.push(self.list("JSON response"));
            } else {
                parts.push(spacer());
            }
        } else if let Some(text) = &self.detail {
            parts.push(document("api-response", "API response", text.clone()));
        }
        let attach = if cfg!(target_os = "macos") {
            appearance::controls()
                .small_button(
                    "api-attach",
                    "Add response to draft",
                    None,
                    edit(Edit::Attach),
                    bruhs_ui::controls::ButtonStyle::Outline,
                    appearance::theme().window,
                )
                .width(width)
        } else {
            control("api-attach", "Add response to draft", Edit::Attach).height(34)
        };
        parts.push(attach.enabled(write));
    }
    pub(in crate::panel) fn view(&self, write: bool, width: u16) -> View<Action> {
        let mut parts = vec![row([
            heading("api-heading", "API client"),
            control("api-refresh", "Reload", Edit::Refresh)
                .enabled(!self.busy())
                .width(74),
        ])
        .height(32)
        .center_items()];
        if self.busy() {
            if self.in_flight.is_some() {
                parts.push(control("api-cancel", "Cancel request", Edit::Cancel).height(34));
            }
            parts.push(note("api-loading", "Working…"));
        } else {
            let tab = |key, title, tab| mark(control(key, title, Edit::Tab(tab)), self.tab == tab);
            parts.push(
                row([
                    tab("api-request", "Request", Tab::Request),
                    tab("api-collection", "Saved", Tab::Saved),
                    tab("api-approvals", "Approvals", Tab::Approvals),
                    tab("api-result", "Response", Tab::Response).enabled(self.response.is_some()),
                ])
                .height(32)
                .gap(4),
            );
            if self.plan.is_none() {
                if let Some(error) = &self.error {
                    parts.push(note("api-error", error).height(54));
                } else if let Some(status) = &self.notice {
                    parts.push(note("api-notice", status).height(48));
                }
            }
            match self.tab {
                Tab::Request => self.request_controls(&mut parts, write),
                Tab::Saved => {
                    parts.push(note("api-collection-path", COLLECTION_FILE).height(24));
                    if self.rows.items().is_empty() {
                        parts.push(note("api-empty", "No requests saved in this project."));
                    } else {
                        parts.push(self.list("Saved API requests"));
                    }
                }
                Tab::Approvals => {
                    parts.push(control("api-poll", "Refresh approvals", Edit::Poll).height(32));
                    if self.rows.items().is_empty() {
                        parts.push(note("api-empty", "No proposals in this project."));
                    } else {
                        parts.push(self.list("Project API proposals"));
                    }
                }
                Tab::Response => {
                    self.response_controls(&mut parts, write, width.saturating_sub(20))
                }
            }
        }
        column(parts).gap(8).padding(10)
    }
    pub(in crate::panel) fn dialog(&self, bounds: Rect, write: bool) -> Option<Dialog<Action>> {
        let plan = self.plan.as_ref()?;
        let theme = appearance::theme();
        let mut parts = Vec::new();
        let (title, key, submit) = match plan {
            Plan::Import(curl) => {
                let hint = if self.draft.dirty {
                    "Import replaces the edited request. Review the imported draft before sending."
                } else {
                    "Paste one cURL command. Import only fills the draft."
                };
                parts.push(note("api-import-hint", hint).height(42));
                parts.push(area(
                    "api-curl",
                    "cURL command",
                    self.editor_id,
                    curl,
                    |s| edit(Edit::Text(Field::Curl, s)),
                ));
                ("Import cURL", "api-import-confirm", "Import")
            }
            Plan::Credential {
                review: false, key, ..
            } => {
                parts.push(
                    note(
                        "api-secret-hint",
                        "The credential value is kept out of the project collection.",
                    )
                    .height(42),
                );
                parts.push(label("api-name-label", "Credential name").height(22));
                parts.push(
                    input("api-credential-name", "Credential name", key, |s| {
                        edit(Edit::Text(Field::Credential, s))
                    })
                    .height(34),
                );
                parts.push(label("api-secret-label", "Credential value").height(22));
                parts.push(
                    peel::secure_input("api-secret", "Credential value", self.revision, |s| {
                        edit(Edit::Secret(s))
                    })
                    .height(34),
                );
                parts.push(spacer());
                ("Save a credential", "api-credential-review", "Review")
            }
            Plan::Credential { key, .. } => {
                parts.push(review_document(&format!(
                    "Save or replace {key} in the OS keychain for this project.\n\n{}",
                    review_text(&self.project)
                )));
                ("Save credential?", "api-confirm", "Save")
            }
            Plan::Replace(_) => {
                parts.push(
                    note(
                        "api-discard-message",
                        "The edited request and environment have unsaved changes.",
                    )
                    .height(62),
                );
                parts.push(spacer());
                ("Discard changes?", "api-confirm", "Discard")
            }
            Plan::Send(text) => {
                parts.push(review_document(text));
                ("Send this request?", "api-confirm", "Send")
            }
            Plan::Save(text) => {
                parts.push(review_document(text));
                ("Save to this project?", "api-confirm", "Save")
            }
            Plan::Attach(text) => {
                parts.push(review_document(text));
                ("Add this response to chat?", "api-confirm", "Add to draft")
            }
            Plan::Decision(p) => {
                parts.push(
                    note(
                        "api-warning",
                        "Approving sends this request and returns its response to the requesting turn.",
                    ).height(44),
                );
                parts.push(review_document(&api_approval_review(p)));
                ("Review API proposal", "api-confirm", "Approve")
            }
        };
        parts.insert(0, heading("api-title", title).height(28));
        if let Some(error) = &self.error {
            parts.push(note("api-review-error", error).height(44));
        }
        let mut actions = vec![
            spacer(),
            button("api-dismiss", "Cancel", edit(Edit::Dismiss)).width(78),
        ];
        if matches!(plan, Plan::Decision(_)) {
            actions.push(
                button("api-decline", "Decline", edit(Edit::Decline))
                    .enabled(write)
                    .width(82),
            );
        }
        actions.push(
            mark(button(key, submit, edit(Edit::Confirm)), true)
                .enabled(write)
                .width(112),
        );
        parts.push(row(actions).height(34).gap(6));
        let width = (bounds.width - 24.).clamp(0., 560.);
        let height = (bounds.height - 24.).clamp(
            0.,
            match plan {
                Plan::Replace(_) => 190.,
                Plan::Credential { .. } => 360.,
                _ => 520.,
            },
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
            dismiss: edit(Edit::Dismiss),
        })
    }
}
