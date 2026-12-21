use super::*;
use peel::{document, secure_input, TextBuffer};

fn note(key: Key, text: impl Into<String>, height: u16) -> View<Action> {
    label(key, text.into())
        .control_style(ControlStyle {
            wrap_label: true,
            text: appearance::theme().secondary,
            ..Default::default()
        })
        .height(height)
}

fn message(key: Key, title: Key, text: &str) -> View<Action> {
    if text.len() < 110 && !text.contains('\n') {
        return note(key, text, 52);
    }
    let mut body = TextBuffer::default();
    body.push(text);
    document(key, title, body.snapshot()).height(112)
}

fn preview(data: &RestorePreview, version: &str) -> View<Action> {
    let mut text = TextBuffer::default();
    for (name, value) in model::preview_facts(data, version) {
        text.push_styled(name, appearance::theme().heading);
        text.push(&format!("\n{value}\n\n"));
    }
    document("backup-preview", "Backup contents", text.snapshot()).height(226)
}

fn option(kind: OptionKind, amount: u64, checked: bool) -> View<Action> {
    let (key, caption) = match kind {
        OptionKind::Keychain => ("backup-keychain", "backup-keychain-label"),
        OptionKind::Audio => ("backup-audio", "backup-audio-label"),
        OptionKind::Browsers => ("backup-browsers", "backup-browsers-label"),
    };
    let text = format!(
        "{}  ·  {}",
        model::option_label(kind),
        model::option_amount_line(kind, amount)
    );
    let theme = appearance::theme();
    row([
        label(caption, &text).control_style(ControlStyle {
            wrap_label: true,
            ..Default::default()
        }),
        appearance::controls()
            .switch(
                key,
                &text,
                (checked, true),
                act(Change::Toggle(kind)),
                theme.surface,
                theme.window,
            )
            .height(32),
    ])
    .gap(6)
    .center_items()
    .height(40)
}

impl Ask {
    fn view(&self, id: u64, version: &str) -> View<Action> {
        let (detail, warning, yes) = match self {
            Self::Replace(stage) => (
                preview(stage, version),
                model::REPLACE_WARNING,
                model::REPLACE,
            ),
            Self::PutBack(set) => (
                note("backup-kept-info", model::pre_restore_line(set), 50),
                model::PUT_BACK_CONFIRM,
                model::PUT_BACK,
            ),
            Self::Delete(set) => (
                note("backup-kept-info", model::pre_restore_line(set), 50),
                model::DELETE_PRE_RESTORE_CONFIRM,
                model::DELETE,
            ),
            Self::Overwrite(path) => (
                message(
                    "backup-file",
                    "Backup destination",
                    &path.display().to_string(),
                ),
                "Replace the existing file? The previous backup will be lost.",
                "Replace file",
            ),
        };
        column([
            heading("backup-confirm-heading", yes).height(26),
            detail,
            note("backup-warning", warning, 60),
            row([
                button(
                    "backup-keep",
                    if matches!(self, Self::Delete(_)) {
                        model::KEEP
                    } else {
                        model::CANCEL
                    },
                    act(Change::Back),
                ),
                appearance::destructive("backup-confirm", yes, act(Change::Confirm(id))),
            ])
            .gap(8)
            .height(34),
        ])
        .gap(12)
    }
}

impl Page {
    pub(in crate::dock::settings) fn view(&self, state: &State, width: f64) -> View<Action> {
        if self.unavailable {
            return note(
                "backup-unavailable",
                "Open Backup in the main desktop window to make or restore a backup.",
                60,
            );
        }
        if state.stopping || state.pending {
            return note(
                "backup-pending",
                if state.stopping {
                    model::STOPPING
                } else {
                    model::RESTORE_PENDING
                },
                72,
            );
        }
        if let Some((id, ask)) = &self.review {
            return ask.view(*id, self.version);
        }
        if let Some(job) = &self.job {
            return column([
                heading("backup-progress-title", "Backup in progress").height(26),
                note(
                    "backup-job",
                    model::job_line(&job.state).unwrap_or_default(),
                    46,
                ),
                button(
                    "backup-cancel-job",
                    model::CANCEL,
                    act(Change::Cancel(job.id.clone())),
                )
                .height(32)
                .enabled(!state.busy),
            ])
            .gap(12);
        }
        if state.busy {
            return note(
                "backup-loading",
                if state.applying {
                    model::STOPPING
                } else {
                    model::BACKUP_LOADING
                },
                46,
            );
        }
        let mut body = Vec::new();
        for (key, title, text) in [
            ("backup-notice", "Backup status", &self.notice),
            ("backup-result", "Restore result", &self.result),
        ] {
            if let Some(value) = text {
                body.push(message(key, title, value));
            }
        }
        body.push(
            row([
                heading("backup-title", model::BACKUP_TITLE),
                button("backup-refresh", "Refresh", act(Change::Refresh)).width(96),
            ])
            .height(30)
            .center_items(),
        );
        match &self.overview {
            None => {}
            Some(data) if !data.supported => {
                body.push(note("backup-unsupported", model::UNSUPPORTED_PLATFORM, 40))
            }
            Some(data) if data.staged.is_some() => {
                if let Some(stage) = &data.staged {
                    let id = &stage.preview.id;
                    body.push(preview(&stage.preview, self.version));
                    body.push(note("backup-replace-warning", model::REPLACE_WARNING, 58));
                    body.push(
                        row([
                            button(
                                "backup-discard",
                                model::CANCEL,
                                act(Change::Discard(id.clone())),
                            ),
                            button(
                                "backup-replace",
                                model::REPLACE,
                                act(Change::Replace(id.clone())),
                            ),
                        ])
                        .gap(8)
                        .height(34),
                    );
                }
            }
            Some(data) => self.forms(&mut body, data, width),
        }
        column(body).gap(10)
    }
    fn forms(&self, body: &mut Vec<View<Action>>, data: &BackupOverview, width: f64) {
        body.push(note(
            "backup-description",
            model::BACKUP_DESCRIPTION,
            if width < 410. { 80 } else { 42 },
        ));
        if let Some(last) = data.last {
            body.push(note("backup-last", model::last_backup_line(&last), 42));
        }
        if let Some(line) = model::outside_roots_line(&data.outside_roots) {
            body.push(message("backup-outside", "Excluded folders", &line));
        }
        body.push(heading("backup-make-title", model::MAKE_GROUP).height(26));
        body.push(
            column([
                option(
                    OptionKind::Keychain,
                    u64::from(data.keychain_items),
                    self.options.keychain,
                ),
                option(
                    OptionKind::Audio,
                    data.sizes.audio_bytes,
                    self.options.audio,
                ),
                option(
                    OptionKind::Browsers,
                    data.sizes.browser_bytes,
                    self.options.browser_profiles,
                ),
            ])
            .height(136)
            .padding_xy(12, 8)
            .gap(0)
            .background(appearance::theme().surface)
            .corner_radius(12),
        );
        let fields = [
            secure_input("backup-password", model::PASSWORD, self.clear, |value| {
                act(Change::Password(value))
            })
            .height(34),
            secure_input("backup-again", model::PASSWORD_AGAIN, self.clear, |value| {
                act(Change::Again(value))
            })
            .height(34),
        ];
        if width < 410. {
            body.extend(fields);
        } else {
            body.push(row(fields).gap(8).height(34));
        }
        let hint = if self.password.is_empty() || self.again.is_empty() {
            model::PASSWORD_HINT
        } else {
            self.error().unwrap_or(model::PASSWORD_HINT)
        };
        body.extend([
            note("backup-hint", hint, 40),
            button("backup-make", model::MAKE_BACKUP, act(Change::Choose(true)))
                .enabled(self.error().is_none())
                .height(34),
            heading("backup-restore-title", model::RESTORE_GROUP).height(26),
            button(
                "backup-choose",
                model::CHOOSE_FILE,
                act(Change::Choose(false)),
            )
            .height(34),
        ]);
        if let Some(file) = &self.source {
            body.push(message(
                "backup-file",
                "Selected backup",
                &file.display().to_string(),
            ));
            body.push(
                secure_input("backup-unlock", "Backup password", self.clear, |value| {
                    act(Change::Unlock(value))
                })
                .height(34),
            );
            let valid = model::validate_password(self.open_password.expose());
            if let Err(message) = valid {
                if !self.open_password.is_empty() {
                    body.push(note("backup-unlock-error", message, 40));
                }
            }
            body.push(
                button("backup-open", model::OPEN_BACKUP, act(Change::Open))
                    .enabled(valid.is_ok())
                    .height(34),
            );
        }
        if let Some(set) = data.pre_restores.get(self.index) {
            body.push(heading("backup-kept", model::KEPT_GROUP).height(26));
            let total = data.pre_restores.len();
            if total > 1 {
                body.push(
                    row([
                        button(
                            "backup-previous",
                            "Previous",
                            act(Change::Select(self.index.saturating_sub(1))),
                        )
                        .enabled(self.index > 0),
                        label("backup-page", format!("{} of {total}", self.index + 1)),
                        button("backup-next", "Next", act(Change::Select(self.index + 1)))
                            .enabled(self.index + 1 < total),
                    ])
                    .gap(8)
                    .height(32),
                );
            }
            body.push(note("backup-kept-info", model::pre_restore_line(set), 44));
            let stamp = &set.stamp;
            body.push(
                row([
                    button(
                        "backup-put-back",
                        model::PUT_BACK,
                        act(Change::Kept(stamp.clone(), false)),
                    )
                    .enabled(!self.blocked.contains(stamp)),
                    button(
                        "backup-delete",
                        model::DELETE,
                        act(Change::Kept(stamp.clone(), true)),
                    ),
                ])
                .gap(8)
                .height(34),
            );
        }
    }
}
