use super::*;
use bruhs_ui::controls::{ButtonStyle, Controls};
use peel::{document, secure_input, TextBuffer};

const CARD_INSET: u16 = 14;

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

fn retry_notice(error: &str, width: f64) -> View<Action> {
    if error.len() >= 110 || error.contains('\n') {
        return message("backup-notice", "Open backup", error);
    }
    let text = TextStyle {
        foreground: Some(appearance::danger_text()),
        ..appearance::theme().body
    };
    let available = (width - f64::from(2 * CARD_INSET) - 6.).max(1.);
    let lines = text
        .wrapped_lines(error, available, error.len())
        .and_then(|n| u16::try_from(n).ok())
        .unwrap_or_else(|| {
            appearance::wrapped_lines(error, available, f64::from(text.size) * 0.65)
        });
    label("backup-notice", error)
        .control_style(ControlStyle {
            wrap_label: true,
            text,
            ..Default::default()
        })
        .height(22 * lines.max(1) + 2)
}

fn preview(data: &RestorePreview, version: &str) -> View<Action> {
    let mut text = TextBuffer::default();
    for (name, value) in model::preview_facts(data, version) {
        text.push_styled(name, appearance::theme().heading);
        text.push(&format!("\n{value}\n\n"));
    }
    document("backup-preview", "Backup contents", text.snapshot()).height(226)
}

fn caption(key: Key, title: &str) -> View<Action> {
    label(key, title)
        .control_style(ControlStyle {
            text: TextStyle {
                font: appearance::medium(),
                ..appearance::theme().body
            },
            ..Default::default()
        })
        .height(20)
}

fn password(
    key: Key,
    title: Key,
    name: Key,
    clear: u64,
    change: fn(SecretText) -> Action,
) -> View<Action> {
    column([
        caption(title, name),
        secure_input(key, name, clear, change).height(32),
    ])
    .gap(4)
    .height(56)
}

fn action(
    key: Key,
    title: Key,
    change: Change,
    variant: ButtonStyle,
    enabled: bool,
) -> View<Action> {
    let controls = appearance::controls();
    let surface = appearance::theme().surface;
    let button = if enabled {
        controls.button(key, title, act(change), variant, surface)
    } else {
        controls.small_button_disabled(key, title, act(change), variant, surface)
    };
    button
        .width(Controls::small_width(title, false) + 16)
        .height(32)
}

fn card(rows: impl IntoIterator<Item = View<Action>>) -> View<Action> {
    use bruhs_models::num::ToIntSaturating;
    let content = column(rows).padding_xy(CARD_INSET, 12).gap(8);
    let height = content.natural_height().to_u16_saturating();
    content
        .height(height)
        .background(appearance::theme().surface)
        .corner_radius(12)
}

fn option(kind: OptionKind, amount: u64, checked: bool) -> View<Action> {
    let (key, name, value) = match kind {
        OptionKind::Keychain => (
            "backup-keychain",
            "backup-keychain-label",
            "backup-keychain-amount",
        ),
        OptionKind::Audio => ("backup-audio", "backup-audio-label", "backup-audio-amount"),
        OptionKind::Browsers => (
            "backup-browsers",
            "backup-browsers-label",
            "backup-browsers-amount",
        ),
    };
    let text = format!(
        "{}  ·  {}",
        model::option_label(kind),
        model::option_amount_line(kind, amount)
    );
    let theme = appearance::theme();
    row([
        column([
            caption(name, model::option_label(kind)),
            note(value, model::option_amount_line(kind, amount), 20),
        ])
        .height(42)
        .gap(2),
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
    .height(64)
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
        let creating = self
            .overview
            .as_ref()
            .is_some_and(|data| data.supported && data.staged.is_none());
        let title = if creating {
            caption("backup-make-title", model::MAKE_GROUP)
        } else {
            heading("backup-title", model::BACKUP_TITLE)
        };
        body.push(
            row([
                title,
                action(
                    "backup-refresh",
                    "Refresh",
                    Change::Refresh,
                    ButtonStyle::Outline,
                    true,
                ),
            ])
            .height(32)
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
            if width < 410. {
                60
            } else if width < 570. {
                42
            } else {
                22
            },
        ));
        if let Some(last) = data.last {
            body.push(note("backup-last", model::last_backup_line(&last), 42));
        }
        if let Some(line) = model::outside_roots_line(&data.outside_roots) {
            body.push(message("backup-outside", "Excluded folders", &line));
        }
        let fields = [
            password(
                "backup-password",
                "backup-password-label",
                model::PASSWORD,
                self.clear,
                |value| act(Change::Password(value)),
            ),
            password(
                "backup-again",
                "backup-again-label",
                "Confirm password",
                self.clear,
                |value| act(Change::Again(value)),
            ),
        ];
        let compact = width < 410.;
        let fields = if compact {
            column(fields).gap(8).height(120)
        } else {
            row(fields).gap(12).height(56)
        };
        let hint = if self.password.is_empty() || self.again.is_empty() {
            model::PASSWORD_HINT
        } else {
            self.error().unwrap_or(model::PASSWORD_HINT)
        };
        let hint_height = if compact {
            60
        } else if width < 575. {
            42
        } else {
            22
        };
        let options = column([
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
        .gap(0);
        let make = action(
            "backup-make",
            model::MAKE_BACKUP,
            Change::Choose(true),
            ButtonStyle::Primary,
            self.error().is_none(),
        );
        body.push(card([
            options,
            fields,
            note("backup-hint", hint, hint_height),
            make,
        ]));
        body.push(caption("backup-restore-title", model::RESTORE_GROUP).padding_xy(CARD_INSET, 0));
        let mut restore = Vec::new();
        if let Some(file) = &self.source {
            let name = file
                .file_name()
                .unwrap_or(file.as_os_str())
                .to_string_lossy();
            let choose = action(
                "backup-choose",
                "Change file",
                Change::Choose(false),
                ButtonStyle::Outline,
                true,
            );
            let selected = label("backup-file", name.into_owned()).control_style(ControlStyle {
                truncate_tail: true,
                text: appearance::theme().secondary,
                ..Default::default()
            });
            if width < 348. {
                restore.extend([choose.height(34), selected.height(22)]);
            } else {
                restore.push(
                    row([choose.width(116), selected])
                        .gap(8)
                        .center_items()
                        .height(34),
                );
            }
            restore.push(
                password(
                    "backup-unlock",
                    "backup-unlock-label",
                    model::PASSWORD,
                    self.clear,
                    |value| act(Change::Unlock(value)),
                )
                .width(320),
            );
            let valid = model::validate_password(self.open_password.expose());
            if let Err(message) = valid {
                if !self.open_password.is_empty() {
                    restore.push(note("backup-unlock-error", message, 40));
                }
            }
            restore.push(action(
                "backup-open",
                "Preview backup",
                Change::Open,
                ButtonStyle::Primary,
                valid.is_ok(),
            ));
            if let Some(error) = &self.open_error {
                restore.push(retry_notice(error, width));
            }
        } else {
            let choose = action(
                "backup-choose",
                model::CHOOSE_FILE,
                Change::Choose(false),
                ButtonStyle::Outline,
                true,
            );
            restore.push(choose);
        }
        body.push(card(restore));
        if let Some(set) = data.pre_restores.get(self.index) {
            body.push(caption("backup-kept", model::KEPT_GROUP));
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
            let stamp = &set.stamp;
            let put_back = action(
                "backup-put-back",
                model::PUT_BACK,
                Change::Kept(stamp.clone(), false),
                ButtonStyle::Outline,
                !self.blocked.contains(stamp),
            );
            let delete = action(
                "backup-delete",
                model::DELETE,
                Change::Kept(stamp.clone(), true),
                ButtonStyle::Outline,
                true,
            );
            let stacked = width < 590.;
            let info_height = if width < 410. { 68 } else { 44 };
            let info = column([
                note(
                    "backup-kept-info",
                    model::pre_restore_title(set),
                    info_height - 22,
                ),
                note("backup-kept-size", model::format_bytes(set.bytes), 22),
            ])
            .gap(0)
            .height(info_height);
            let actions = row([put_back, delete]).gap(8).height(32);
            let card = if stacked {
                column([info, actions]).gap(8).height(info_height + 64)
            } else {
                row([info, actions.width(196)])
                    .gap(8)
                    .height(info_height + 24)
                    .center_items()
            };
            body.push(
                card.padding_xy(CARD_INSET, 12)
                    .background(appearance::theme().surface)
                    .corner_radius(12),
            );
        }
    }
}
