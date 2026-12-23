use super::{rows::RowKey, *};

impl History {
    #[cfg(target_os = "macos")]
    pub(crate) const SCROLL_TO_END: peel::ScrollToEnd = peel::ScrollToEnd {
        name: "Scroll to end",
        icon: peel::Raster {
            png: include_bytes!("../../assets/chevron-down@3x.png"),
            scale: std::num::NonZeroU8::new(3).expect("positive scale"),
        },
        distance: 100,
    };
    fn append_activity(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<peel::TextAction<crate::Action>>,
        index: usize,
        latest: bool,
        live_answer: Option<Paragraph>,
    ) -> Option<std::ops::Range<usize>> {
        let message = &self.messages[index];
        let prose = appearance::transcript();
        let calls: Vec<_> = message
            .tool_calls
            .iter()
            .enumerate()
            .filter_map(|(at, call)| {
                let state = tool_state(call, message.streaming);
                self.visibility.shows(state).then_some((at, call, state))
            })
            .collect();
        let show_errors = self.visibility != Visibility::ShowAll
            && calls.iter().any(|(_, _, state)| *state == ToolState::Error);
        let row = TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[3])),
            ..prose.body
        };
        let detail = TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[4])),
            size: 12,
            ..prose.body
        };
        let toggle = |label: &str, open: bool| {
            format!(
                "{label}, {} activity",
                if open { "collapse" } else { "expand" }
            )
        };
        let start = buffer.snapshot().utf16_len();
        let line = |buffer: &mut TextBuffer,
                    actions: &mut Vec<peel::TextAction<crate::Action>>,
                    text: &str,
                    style,
                    layout,
                    toggle: Option<(String, RowKey, bool)>| {
            if buffer.snapshot().utf16_len() > start {
                buffer.push_styled("\n", style);
            }
            buffer.set_paragraph(Some(layout));
            let start = buffer.snapshot().utf16_len();
            buffer.push_styled(text, style);
            if let Some((name, key, open)) = toggle {
                let mut action = peel::TextAction::new(
                    start..buffer.snapshot().utf16_len(),
                    name,
                    crate::Action::Meta(MetaEvent::Row(key)),
                );
                action.expanded = Some(open);
                actions.push(action);
            }
        };
        let folded =
            !latest && !show_errors && message.error.is_none() && !message.interrupted_by_restart;
        let rows = |line_height| Paragraph {
            inset: if folded {
                ACTIVITY_INSET + ACTIVITY_NEST
            } else {
                ACTIVITY_INSET
            },
            end_inset: TRANSCRIPT_PROSE_INSET,
            line_height,
            ..Paragraph::default()
        };
        let heading = |mut layout: Paragraph, after| {
            if ICONS_DRAWN {
                layout.before = 3;
                layout.after = after;
            }
            layout
        };
        let window = Rgb::from_hex(prose.palette.surface[0]);
        let muted = Rgb::from_hex(prose.palette.text[4]);
        let iconic = |layout: Paragraph, path: &'static str, ink: Rgb, expands: bool| {
            if !ICONS_DRAWN {
                return layout;
            }
            Paragraph {
                inset: layout.inset + ICON_ROOM,
                end_inset: layout.end_inset + if expands { 20 } else { 0 },
                decoration: Some(TextDecoration::Icon {
                    svg: appearance::tinted_icon(path, ink),
                    size: ICON_SIZE,
                    gap: ICON_GAP,
                }),
                ..layout
            }
        };
        let body = |layout: Paragraph, extra: u16| {
            if ICONS_DRAWN {
                Paragraph {
                    inset: layout.inset + extra,
                    ..layout
                }
            } else {
                layout
            }
        };
        if folded {
            let open = self.row_open(RowKey::Fold(index), false);
            let elapsed = duration_ms(
                message.started_at_ms,
                message.completed_at_ms,
                message.duration_ms,
            );
            let label = turn_fold_label(elapsed, message.stopped);
            let chevron = appearance::overlay(
                Rgb::from_hex(prose.palette.surface[0]),
                Rgb::from_hex(prose.palette.text[4]),
                70,
            );
            let drawn = cfg!(any(target_os = "macos", target_os = "ios"));
            let shown = if drawn {
                label.clone()
            } else {
                format!("{label} {}", if open { "⌄" } else { "›" })
            };
            line(
                buffer,
                actions,
                &shown,
                row,
                Paragraph {
                    inset: ACTIVITY_INSET,
                    line_height: ROW_HEIGHT,
                    after: FOLD_AFTER,
                    decoration: drawn.then_some(TextDecoration::Disclosure {
                        color: chevron,
                        gap: 4,
                        size: 12,
                        open,
                    }),
                    ..Paragraph::default()
                },
                Some((toggle(&label, open), RowKey::Fold(index), open)),
            );
            if !open {
                return None;
            }
        }
        if self.visibility != Visibility::Zen && !message.thinking.is_empty() {
            let title = if message.streaming && message.content.trim().is_empty() {
                "Thinking"
            } else {
                "Thought process"
            };
            let open = self.row_open(RowKey::Thinking(index), false);
            line(
                buffer,
                actions,
                title,
                row,
                iconic(
                    heading(rows(ROW_HEIGHT), if open { 3 } else { 7 }),
                    icons::BRAIN,
                    muted,
                    true,
                ),
                Some((toggle(title, open), RowKey::Thinking(index), open)),
            );
            if open {
                line(
                    buffer,
                    actions,
                    &message.thinking,
                    row,
                    body(rows(20), THINKING_BODY),
                    None,
                );
            }
        }
        let answer_range = live_answer.map(|column| {
            if buffer.snapshot().utf16_len() > start {
                buffer.push_styled("\n", prose.body);
            }
            let from = buffer.snapshot().utf16_len();
            self.append_live(buffer, actions, index, &prose, column);
            from..buffer.snapshot().utf16_len()
        });
        let grouped = calls.len() > 1;
        if grouped {
            let kinds: Vec<_> = calls
                .iter()
                .map(|(_, call, _)| tool_kind(&call.tool))
                .collect();
            let summary = work_summary(&kinds);
            let icon = if kinds.iter().all(|kind| *kind == kinds[0]) {
                kind_icon(kinds[0])
            } else {
                icons::HAMMER
            };
            let key = RowKey::Work(index);
            let open = self.row_open(
                key,
                rows::work_open_by_default(message.streaming, calls.len(), show_errors),
            );
            line(
                buffer,
                actions,
                &summary,
                row,
                iconic(
                    heading(rows(ROW_HEIGHT), if open { 5 } else { 11 }),
                    icon,
                    muted,
                    true,
                ),
                Some((toggle(&summary, open), key, open)),
            );
            if !open {
                return answer_range;
            }
        }
        for (at, call, state) in calls {
            let label = tool_label(call, state, self.root.as_deref());
            let title = tool_title(&label, state);
            let tone = TextStyle {
                foreground: Some(match state {
                    ToolState::Error => appearance::danger_text(),
                    ToolState::Interrupted => Rgb::from_hex(prose.palette.text[4]),
                    _ => Rgb::from_hex(prose.palette.text[3]),
                }),
                ..row
            };
            let member = |line_height| {
                let base = rows(line_height);
                Paragraph {
                    inset: base.inset + if grouped { GROUP_NEST } else { 0 },
                    ..base
                }
            };
            let ink = if state == ToolState::Error {
                appearance::overlay(window, appearance::fruit(0xf06b65, 0xa03138), 70)
            } else {
                muted
            };
            let kind = tool_kind(&call.tool);
            let key = RowKey::Tool(index, at);
            let expandable = rows::tool_has_body(kind, call);
            let open = expandable && self.row_open(key, false);
            line(
                buffer,
                actions,
                &title,
                tone,
                iconic(
                    heading(member(ROW_HEIGHT), if grouped || open { 4 } else { 11 }),
                    kind_icon(kind),
                    ink,
                    expandable,
                ),
                expandable.then(|| (toggle(&title, open), key, open)),
            );
            if open {
                let output = desktop_tool_body_text(call);
                if !output.is_empty() {
                    line(
                        buffer,
                        actions,
                        &output,
                        TextStyle {
                            font: prose.code,
                            ..detail
                        },
                        body(member(18), TOOL_BODY),
                        None,
                    );
                }
            }
        }
        answer_range
    }

    pub(crate) fn snapshot(&self, owner: Option<u64>) -> &TextSnapshot {
        self.text.get_or_init(|| {
            self.prune_pictures();
            let mut actions = Vec::new();
            let mut changes = owner
                .filter(|_| self.visibility != Visibility::Zen)
                .map(|_| self.changes())
                .unwrap_or_default()
                .iter()
                .peekable();
            let mut buffer = TextBuffer::for_document(&self.document);
            let theme = appearance::theme();
            let prose = appearance::transcript();
            let note = TextStyle {
                foreground: theme.secondary.foreground,
                size: 12,
                ..prose.body
            };
            let column = Paragraph {
                inset: TRANSCRIPT_PROSE_INSET,
                end_inset: TRANSCRIPT_PROSE_INSET,
                line_height: 21,
                ..Paragraph::default()
            };
            let latest = self
                .messages
                .iter()
                .rposition(|m| Role::parse_lossy(&m.role) == Role::Assistant);
            let mut previous = None;
            let mut reveals = Vec::new();
            let mut starts = Vec::with_capacity(self.messages.len());
            for (index, message) in self.messages.iter().enumerate() {
                let role = Role::parse_lossy(&message.role);
                let activity = role == Role::Assistant && message.has_activity(self.visibility);
                if let Some((before, meta)) = previous {
                    let gap = message_gap(before, role, activity);
                    buffer.push_styled("\n", prose.body);
                    buffer.set_paragraph(Some(Paragraph {
                        line_height: if meta {
                            gap.saturating_sub(meta::META_HEIGHT + meta::META_BEFORE)
                                .max(1)
                        } else {
                            gap
                        },
                        ..Paragraph::default()
                    }));
                    buffer.push_styled("\n", prose.body);
                }
                previous = Some((role, message.has_meta()));
                let turn_start = buffer.snapshot().utf16_len();
                self.tail.set(turn_start);
                let mut body = turn_start..turn_start;
                let mut wrote = true;
                if role == Role::Assistant {
                    buffer.set_paragraph(Some(column));
                    for i in 0..message.files.len() {
                        if i > 0 {
                            buffer.push_styled("\n", note);
                        }
                        self.append_file(&mut buffer, &mut actions, owner, index, i, note);
                    }
                    let mut started = !message.files.is_empty();
                    let answer = message.answer(self.visibility);
                    let has_text = !answer.trim().is_empty();
                    if activity {
                        if started {
                            buffer.push_styled("\n", prose.body);
                        }
                        let live_answer = (message.streaming && has_text).then_some(column);
                        if let Some(range) = self.append_activity(
                            &mut buffer,
                            &mut actions,
                            index,
                            latest == Some(index),
                            live_answer,
                        ) {
                            body = range;
                        }
                        started = true;
                    }
                    if has_text && !(activity && message.streaming) {
                        if started {
                            buffer.push_styled("\n", prose.body);
                        }
                        buffer.set_paragraph(Some(column));
                        let before = buffer.snapshot().utf16_len();
                        if message.streaming || message.rendered.get().is_some() {
                            self.append_live(&mut buffer, &mut actions, index, &prose, column);
                        } else {
                            self.append_answer(
                                &mut buffer,
                                &mut actions,
                                index,
                                &prose,
                                column,
                                note,
                            );
                        }
                        body = before..buffer.snapshot().utf16_len();
                        started = true;
                    } else if !message.streaming
                        && !activity
                        && message.tool_calls.is_empty()
                        && self.visibility != Visibility::Zen
                        && message.error.is_none()
                        && !message.interrupted_by_restart
                    {
                        if started {
                            buffer.push_styled("\n", prose.body);
                        }
                        buffer.set_paragraph(Some(column));
                        buffer.push_styled(
                            "(empty response)",
                            TextStyle {
                                foreground: Some(Rgb::from_hex(prose.palette.text[4])),
                                ..prose.body
                            },
                        );
                        started = true;
                    }
                    if !message.streaming && !message.tool_calls.is_empty() {
                        for artifact in super::export::unquoted_publications(message) {
                            if started {
                                buffer.push_styled("\n", prose.body);
                            }
                            buffer.set_paragraph(Some(column));
                            self.append_artifact(&mut buffer, &mut actions, index, &artifact, note);
                            started = true;
                        }
                    }
                    wrote = started;
                } else {
                    let text = bruhs_models::logic::composer_text::without_uploaded_file_labels(
                        &message.content,
                        &message.files,
                    );
                    let (style, layout) = if role == Role::Tool {
                        tool_panel(&prose)
                    } else {
                        user_bubble(&prose)
                    };
                    buffer.set_paragraph(Some(layout));
                    let before = buffer.snapshot().utf16_len();
                    buffer.push_styled(text, style);
                    body = before..buffer.snapshot().utf16_len();
                    let mut any = !text.is_empty();
                    for i in 0..message.files.len() {
                        if any {
                            buffer.push_styled("\n", style);
                        }
                        any = true;
                        self.append_file(&mut buffer, &mut actions, owner, index, i, note);
                    }
                }
                if let Some(change) = changes.next_if(|c| c.message == index) {
                    change.append_card(
                        self,
                        owner.expect("panel available"),
                        latest == Some(index),
                        &mut buffer,
                        &mut actions,
                    );
                    wrote = true;
                }
                let status = if message.interrupted_by_restart {
                    Some("Interrupted by restart")
                } else if message.stopped {
                    Some("Stopped")
                } else {
                    None
                };
                if let Some(status) = status {
                    if wrote {
                        buffer.push_styled("\n", prose.body);
                    }
                    wrote = true;
                    buffer.set_paragraph(Some(column));
                    buffer.push_styled(
                        status,
                        TextStyle {
                            foreground: Some(Rgb::from_hex(prose.palette.text[3])),
                            ..note
                        },
                    );
                }
                if let Some(error) = message.error.as_deref() {
                    if wrote {
                        buffer.push_styled("\n", prose.body);
                    }
                    let (style, layout) = error_row(note, theme.window);
                    buffer.set_paragraph(Some(layout));
                    buffer.push_styled(error, style);
                }
                if message.has_meta() {
                    if wrote {
                        buffer.push_styled("\n", prose.body);
                    }
                    reveals.push(self.append_meta(&mut buffer, &mut actions, index, turn_start));
                }
                starts.push(super::find::Placed {
                    start: turn_start,
                    end: buffer.snapshot().utf16_len(),
                    body,
                });
            }
            let snapshot = buffer.snapshot();
            if let Some(owner) = owner {
                crate::panel::reply_links(owner, &snapshot, &mut actions);
            }
            if let Some(previous) = self.closing_links.take() {
                changes::retain_review_links(&previous, &mut actions);
            }
            let _ = self.actions.set(actions.into());
            self.reveals.replace(reveals.into());
            self.starts.replace(starts);
            if self.messages.last().is_some_and(|m| m.streaming) {
                let _ = self.stream.set(buffer);
            }
            snapshot
        })
    }
}

impl History {
    pub(crate) fn attachment(&self, message: usize, at: usize) -> Option<&UploadedFile> {
        let message = self.messages.get(message)?;
        if message.local_only || !matches!(message.role.as_str(), "user" | "assistant") {
            return None;
        }
        message.files.get(at)
    }

    fn append_file(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<peel::TextAction<crate::Action>>,
        owner: Option<u64>,
        message: usize,
        at: usize,
        note: TextStyle,
    ) {
        let file = &self.messages[message].files[at];
        let Some(thread) = owner.filter(|_| {
            self.attachment(message, at).is_some()
                && !file.name.is_empty()
                && !file.name.chars().any(char::is_control)
                && bruhs_models::logic::attachments::upload_label(&file.name) == file.name
        }) else {
            buffer.push_styled(&file.name, note);
            return;
        };
        let start = buffer.snapshot().utf16_len();
        buffer.push_styled(
            &file.name,
            TextStyle {
                underline: true,
                ..note
            },
        );
        let link = crate::panel::Attachment::sent(
            thread,
            self.project_path().to_owned(),
            message,
            at,
            file.clone(),
        );
        actions.push(peel::TextAction::new(
            start..buffer.snapshot().utf16_len(),
            format!("Open {}", file.name),
            crate::Action::Panel(crate::panel::Event::Attachment(Arc::new(link))),
        ));
    }
}

const TRANSCRIPT_PROSE_INSET: u16 = appearance::TRANSCRIPT_PROSE_INSET;
const ACTIVITY_INSET: u16 = TRANSCRIPT_PROSE_INSET + 1;
const ACTIVITY_NEST: u16 = 9;
const GROUP_NEST: u16 = 19;
const ICONS_DRAWN: bool = cfg!(target_os = "macos");
const ICON_SIZE: u16 = 14;
const ICON_GAP: u16 = 11;
const ICON_ROOM: u16 = 28;
const THINKING_BODY: u16 = 36;
const TOOL_BODY: u16 = 26;
const ROW_HEIGHT: u16 = 24;
const FOLD_AFTER: u16 = 11;
const BUBBLE_PADDING_X: u16 = 12;
const ERROR_PADDING_X: u16 = 13;
const ERROR_PADDING_Y: u16 = 9;
const ERROR_GAP: u16 = 8;
const USER_SHARE: u8 = 15;

pub(crate) fn user_bubble(prose: &bruhs_ui::text::Prose) -> (TextStyle, Paragraph) {
    (
        TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[0])),
            ..prose.body
        },
        Paragraph {
            right_aligned: true,
            inset: BUBBLE_PADDING_X,
            end_inset: BUBBLE_PADDING_X,
            inset_percent: USER_SHARE,
            line_height: 20,
            decoration: Some(TextDecoration::Background {
                color: appearance::bubble(Rgb::from_hex(prose.palette.surface[2])),
                radius: 14,
                padding_x: BUBBLE_PADDING_X,
                padding_y: 8,
                border: None,
            }),
            ..Paragraph::default()
        },
    )
}

pub(crate) fn error_row(note: TextStyle, window: Rgb) -> (TextStyle, Paragraph) {
    (
        TextStyle {
            font: appearance::small_label().font,
            foreground: Some(appearance::fruit(0xfcc6c4, 0x742426)),
            ..note
        },
        Paragraph {
            inset: ERROR_PADDING_X,
            end_inset: ERROR_PADDING_X,
            line_height: 18,
            before: ERROR_GAP + ERROR_PADDING_Y,
            decoration: Some(TextDecoration::Background {
                color: appearance::overlay(window, appearance::fruit(0xdf3f37, 0xa92e37), 10),
                radius: 8,
                padding_x: ERROR_PADDING_X,
                padding_y: ERROR_PADDING_Y,
                border: Some(appearance::overlay(
                    window,
                    appearance::fruit(0xf06b65, 0xa03138),
                    30,
                )),
            }),
            ..Paragraph::default()
        },
    )
}

fn tool_panel(prose: &bruhs_ui::text::Prose) -> (TextStyle, Paragraph) {
    let window = Rgb::from_hex(prose.palette.surface[0]);
    let (fill, border) = prose
        .layout
        .map_or((window, None), |layout| (window, layout.code.border));
    (
        TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[2])),
            size: 12,
            ..prose.body
        },
        Paragraph {
            inset: BUBBLE_PADDING_X + 1,
            end_inset: BUBBLE_PADDING_X + 1,
            line_height: 18,
            decoration: Some(TextDecoration::Background {
                color: fill,
                radius: 8,
                padding_x: BUBBLE_PADDING_X + 1,
                padding_y: 9,
                border,
            }),
            ..Paragraph::default()
        },
    )
}

fn kind_icon(kind: bruhs_models::logic::tools::ToolKind) -> &'static str {
    use bruhs_models::logic::tools::ToolKind;
    match kind {
        ToolKind::Read => icons::EYE,
        ToolKind::Edit => icons::SQUARE_PEN,
        ToolKind::Write => icons::FILE_PLUS,
        ToolKind::Bash => icons::TERMINAL,
        ToolKind::Search => icons::SEARCH,
        ToolKind::Web => icons::GLOBE,
        ToolKind::Other => icons::WRENCH,
    }
}

fn message_gap(before: Role, after: Role, activity: bool) -> u16 {
    match (before, after) {
        (Role::User, Role::Assistant) if activity => 51,
        (Role::User, _) => 54,
        (_, Role::User) => 60,
        _ => 32,
    }
}
