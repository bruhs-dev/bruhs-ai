use super::*;
use bruhs_models::num::ToIntSaturating;
use peel::{Rgb, TextStyle};

impl Agenda {
    pub(in crate::dock::agenda) fn meeting_modal(&self) -> bool {
        self.link.blocked()
            || self.history.filing.is_some()
            || self
                .history
                .summary
                .as_ref()
                .is_some_and(|d| !d.saved || d.panel.is_some() || d.confirming_delete())
    }

    pub(in crate::dock::agenda) fn blocks_detail_action(
        &mut self,
        cmd: &Edit,
        cx: &mut Context<Action>,
    ) -> bool {
        if self.meeting_modal()
            || (self.viewing_note() && matches!(cmd, Edit::Save | Edit::Delete | Edit::Confirm))
        {
            return true;
        }
        if self.history.summary.is_none()
            || self.link.editing()
            || (self.form.is_none() && matches!(cmd, Edit::Folder(_)))
        {
            return false;
        }
        if self.form.is_none()
            && matches!(cmd, Edit::Calendar | Edit::Meetings | Edit::Upcoming { .. })
        {
            self.history.clear(cx);
            return false;
        }
        true
    }
}

impl Sidebar {
    pub(in crate::dock) fn cancel_saved_meeting(&self) -> Option<Action> {
        self.dock
            .agenda
            .history
            .summary
            .as_ref()
            .map(|_| command(Command::Close))
            .or_else(|| self.dock.agenda.note_back())
    }

    pub(in crate::dock) fn saved_meeting_page(
        &self,
        compact: bool,
        bounds: Rect,
    ) -> Option<View<Action>> {
        let agenda = &self.dock.agenda;
        if let Some(view) = self.saved_note_page(compact, bounds) {
            return Some(view);
        }
        let detail = agenda
            .history
            .summary
            .as_ref()
            .filter(|detail| detail.saved)?;
        let width = if self.visible && !compact {
            bounds.width - f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
        } else {
            bounds.width
        };
        let can_write = self.meeting_controls(&detail.record);
        let wide = width >= if can_write { 940. } else { 820. };
        let mut toolbar = Vec::new();
        if wide {
            toolbar.push(self.dock_back(compact));
        }
        toolbar.push(ghost(
            "meeting-summary-close",
            "Meetings",
            Some(icons::ARROW_LEFT),
            command(Command::Close),
            100,
        ));
        let mut actions = Vec::new();
        if self.local_writable() && bruhs_models::ids::validate_id(&detail.record.id).is_ok() {
            if !agenda.folders.unavailable {
                actions.push(ghost(
                    filing::BUTTON,
                    "Add to folder",
                    Some(icons::FOLDER),
                    filing::open(detail.row),
                    146,
                ));
            }
            actions.push(
                ghost(
                    "meeting-new-linked-note",
                    if width < 370. {
                        "New note"
                    } else {
                        "New linked note"
                    },
                    Some(icons::FILE_TEXT),
                    notes::new_action(detail.row),
                    if width < 370. { 108 } else { 158 },
                )
                .enabled(!detail.showing || detail.transcript.is_some()),
            );
            if detail.showing
                && !detail.services.busy
                && detail.speakers_enabled
                && matches!(&detail.transcript,Some(Ok(text)) if text.editable)
            {
                actions.push(ghost(
                    speakers::OPEN,
                    "Speakers",
                    None,
                    command(Command::Speaker(speakers::Edit::Open)),
                    92,
                ));
            }
        }
        if can_write {
            if self.allows_general_chat() {
                actions.push(
                    ghost(
                        "meeting-chat",
                        "Chat",
                        Some(icons::MESSAGE_SQUARE),
                        detail.click(actions::Intent::Chat),
                        82,
                    )
                    .enabled(!detail.services.busy && detail.record.checkpoint == Ok(None)),
                );
            }
            if detail.record.checkpoint == Ok(None) && !detail.services.has_foreign() {
                actions.push(
                    ghost(
                        "meeting-more",
                        "More",
                        Some(icons::ELLIPSIS),
                        detail.click(actions::Intent::More),
                        84,
                    )
                    .enabled(!detail.services.busy),
                );
            }
        }
        let sections = || {
            [
                ghost(
                    "meeting-summary-tab",
                    "Summary",
                    None,
                    command(Command::Summary),
                    72,
                ),
                ghost(
                    "meeting-transcript-tab",
                    "Transcript",
                    None,
                    command(Command::ShowTranscript),
                    98,
                ),
            ]
        };
        let narrow = width < 470.;
        if !narrow {
            toolbar.extend(sections());
        }
        toolbar.push(spacer());
        if narrow && !actions.is_empty() {
            toolbar.push(actions.remove(0));
        }
        if wide {
            toolbar.append(&mut actions);
        }
        let mut page = vec![row(toolbar)
            .padding_xy(10, 6)
            .height(44)
            .center_items()
            .gap(2)];
        if !wide {
            let mut secondary = Vec::new();
            if narrow {
                secondary.extend(sections());
            }
            secondary.push(spacer());
            let count = if width < 350. {
                0
            } else if narrow {
                1
            } else if width < 600. {
                2
            } else {
                actions.len()
            };
            secondary.extend(actions.drain(..count.min(actions.len())));
            page.push(
                row(secondary)
                    .padding_xy(10, 0)
                    .height(32)
                    .gap(2)
                    .center_items(),
            );
            while !actions.is_empty() {
                let mut extra = vec![spacer()];
                let count = if width < 350. {
                    2
                } else if width < 470. {
                    3
                } else {
                    4
                };
                extra.extend(actions.drain(..count.min(actions.len())));
                page.push(
                    row(extra)
                        .padding_xy(10, 0)
                        .height(32)
                        .gap(2)
                        .center_items(),
                );
            }
        }
        let theme = appearance::theme();
        page.push(spacer().height(1).background(appearance::overlay(
            theme.window,
            theme.heading.foreground.unwrap_or(theme.surface),
            10,
        )));
        let extract = self
            .dock
            .meetings
            .prefs
            .as_ref()
            .is_some_and(|p| p.personality.extract_observations);
        let body = detail.main_section(narrow, bounds.height, can_write, extract);
        if width >= 780. {
            page.push(row([spacer(), body.width(760), spacer()]).gap(0));
        } else {
            page.push(body);
        }
        if let Some(copy) = &self.workspace_copy {
            page.push(copy.notice().height(32));
        } else if self.live.as_ref().is_some_and(|l| l.failed_save()) {
            page.push(button("retry-save", "Save failed, retry", Action::RetrySave).height(32));
        }
        let page = column(page).gap(0).background(theme.window);
        Some(
            row((self.visible && !compact)
                .then(|| self.sidebar(false))
                .into_iter()
                .chain([page]))
            .gap(0),
        )
    }
}

fn ghost(
    key: Key,
    title: &str,
    icon: Option<&'static str>,
    event: Action,
    width: u16,
) -> View<Action> {
    let theme = appearance::theme();
    button(key, title, event)
        .control_style(ControlStyle {
            text: TextStyle {
                font: appearance::medium(),
                size: 13,
                foreground: theme.heading.foreground,
                ..theme.body
            },
            accessibility_label: match key {
                "meeting-new-linked-note" => Some("New linked note".into()),
                "meeting-chat" => Some("Chat with this meeting".into()),
                "meeting-more" => Some("More meeting actions".into()),
                _ => None,
            },
            svg: icon.map(|path| appearance::icon(path, "").bytes),
            svg_size: Some(14),
            svg_spacing: 6,
            ..Default::default()
        })
        .width(width)
        .height(28)
}

impl Record {
    pub(in crate::dock::agenda::history) fn started_label(&self) -> String {
        let started = EpochMs::saturating_from_f64(self.started).as_millis();
        wall(started).map_or_else(String::new, |t| {
            format!(
                "{} {}",
                t.format("%Y-%m-%d"),
                t.format(bruhs_ui::clock_format::pattern())
            )
        })
    }

    pub(in crate::dock::agenda::history) fn metadata(&self) -> String {
        let when = self.started_label();
        let Some(end) = self.ended else { return when };
        let seconds = ((end - self.started) / 1000.).to_u64_saturating();
        let duration = match seconds {
            0..60 => format!("{seconds}s"),
            60..3600 => format!("{}m {}s", seconds / 60, seconds % 60),
            _ => format!("{}h {}m", seconds / 3600, (seconds % 3600) / 60),
        };
        format!("{when}  {duration}")
    }
}

impl Detail {
    fn main_section(
        &self,
        narrow: bool,
        height: f64,
        can_write: bool,
        extract: bool,
    ) -> View<Action> {
        let theme = appearance::theme();
        let mut body = Vec::new();
        if self.showing {
            self.transcript_section(narrow, &mut body);
        } else {
            let card = can_write
                && self.record.summary.is_none()
                && !self.services.busy
                && self.record.checkpoint == Ok(None)
                && !self.services.has_foreign();
            let summary_height = if card {
                54
            } else if self.record.summary.is_some() {
                let maximum = (height * 0.45).clamp(196., 370.).to_u16_saturating();
                if self.summary.byte_len() > 2048 {
                    maximum
                } else {
                    let width = if narrow { 250. } else { 560. };
                    let lines = self.summary.text().lines().fold(0u16, |n, line| {
                        n.saturating_add(appearance::wrapped_lines(line, width, 8.))
                    });
                    (32u16.saturating_add(lines.saturating_mul(19))).clamp(174, maximum)
                }
            } else {
                132
            };
            body.push(
                document(
                    "meeting-summary",
                    "Saved meeting summary",
                    if card {
                        self.record.summary_text(true)
                    } else {
                        self.summary.clone()
                    },
                )
                .control_style(ControlStyle {
                    fill: Some(theme.window),
                    text_padding: Some((0, 0)),
                    text: theme.body,
                    ..Default::default()
                })
                .height(summary_height),
            );
            if let Some(list) = self.sources.view() {
                body.push(list);
            }
            self.summary_controls(can_write, extract, narrow, &mut body);
            if let Some(list) = self.tasks.view() {
                body.push(list);
            }
            let heading = heading("meeting-transcript-title", "Transcript")
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 18,
                        ..theme.heading
                    },
                    ..Default::default()
                })
                .height(28);
            let open = |title| {
                button(
                    "meeting-open-transcript",
                    title,
                    command(Command::ShowTranscript),
                )
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[2])),
                        size: 13,
                        ..theme.body
                    },
                    leading: true,
                    text_padding: Some((12, 0)),
                    ..appearance::outline(&theme, theme.surface)
                })
                .corner_radius(8)
            };
            if let Some(preview) = self.preview.as_ref().filter(|p| p.height > 0) {
                let search = open("Read and search").width(152).height(30);
                body.push(row([heading, search]).height(32).gap(4).center_items());
                body.push(
                    document(
                        "meeting-transcript-preview",
                        "Saved transcript preview",
                        preview.body.clone(),
                    )
                    .height(preview.height),
                );
            } else {
                body.push(heading);
                let title = if self.preview.is_some() {
                    if narrow {
                        "No saved transcript yet."
                    } else {
                        "No transcript has been saved for this meeting yet."
                    }
                } else if narrow {
                    "Read and search transcript"
                } else {
                    "Read and search the saved transcript"
                };
                body.push(open(title).height(40));
            }
            self.app_context(narrow, &mut body);
            body.push(spacer());
        }
        let content = column(body).padding_xy(16, 16).gap(12);
        if self.showing {
            content
        } else {
            content
                .scroll_y_fit("meeting-detail-page")
                .scroll_label("Meeting details")
        }
    }
}
