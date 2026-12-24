use super::{rows::RowKey, *};

mod tool_card;

impl History {
    pub(crate) fn live_tail(&self) -> u16 {
        let Some(message) = self
            .messages
            .last()
            .filter(|message| ICONS_DRAWN && message.streaming)
        else {
            return 0;
        };
        let worked = message
            .tool_calls
            .iter()
            .any(|call| self.visibility.shows(tool_state(call, true)));
        if worked {
            ROW_PADDING + SECTION_AFTER
        } else if !message.answer(self.visibility).trim().is_empty() {
            let panel = self.text.get().map_or(0, |text| {
                code_padding(text, text.utf16_len(), &appearance::transcript())
            });
            SECTION_AFTER + panel
        } else if message.has_activity(self.visibility) {
            ROW_PADDING + BODY_BEFORE
        } else {
            0
        }
    }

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
        answer_follows: bool,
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
        let running = TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[4])),
            ..row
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
        let window = Rgb::from_hex(prose.palette.surface[0]);
        let muted = Rgb::from_hex(prose.palette.text[4]);
        let arrow = appearance::overlay(window, muted, 70);
        let guide_ink = appearance::overlay(window, Rgb::from_hex(prose.palette.surface[2]), 70);
        let start = buffer.snapshot().utf16_len();
        let line = |buffer: &mut TextBuffer,
                    actions: &mut Vec<peel::TextAction<crate::Action>>,
                    text: &str,
                    style,
                    layout: Paragraph,
                    toggle: Option<(String, RowKey, bool)>,
                    last_after: u16| {
            if buffer.snapshot().utf16_len() > start {
                buffer.push_styled("\n", style);
            }
            let start = buffer.snapshot().utf16_len();
            let last = Paragraph {
                after: layout.after + last_after,
                ..layout
            };
            match text.rsplit_once('\n').filter(|_| last_after > 0) {
                Some((head, tail)) => {
                    buffer.set_paragraph(Some(layout));
                    buffer.push_styled(head, style);
                    buffer.push_styled("\n", style);
                    buffer.set_paragraph(Some(last));
                    buffer.push_styled(tail, style);
                }
                None => {
                    buffer.set_paragraph(Some(last));
                    buffer.push_styled(text, style);
                }
            }
            if let Some((name, key, open)) = toggle {
                let mut action = peel::TextAction::new(
                    start..buffer.snapshot().utf16_len(),
                    name,
                    crate::Action::Meta(MetaEvent::Row(key)),
                );
                action.expanded = Some(open);
                action.arrow = Some(arrow);
                actions.push(action);
            }
        };
        let folded =
            !latest && !show_errors && message.error.is_none() && !message.interrupted_by_restart;
        let guide = |inset, above, below| {
            Some(Guide {
                color: guide_ink,
                inset,
                above,
                below,
            })
        };
        let rows = |line_halves: u16| Paragraph {
            inset: if folded {
                ACTIVITY_INSET + ACTIVITY_NEST
            } else {
                ACTIVITY_INSET
            },
            end_inset: if ICONS_DRAWN {
                HEADING_END_INSET
            } else {
                TRANSCRIPT_PROSE_INSET
            },
            line_height: line_halves.div_ceil(2),
            line_halves,
            lift_halves: u16::from(line_halves == ROW_HEIGHT * 2),
            ..Paragraph::default()
        };
        let folded_rule = |mut layout: Paragraph, above, below| {
            if folded {
                layout.guides[1] = guide(0, above, below);
            }
            layout
        };
        let section = if folded && ICONS_DRAWN {
            SECTION_AFTER
        } else {
            0
        };
        let answer = answer_follows && live_answer.is_none() && ICONS_DRAWN;
        let after_last = section + if answer { PROSE_BEFORE } else { 0 };
        let heading = |mut layout: Paragraph, after| {
            if ICONS_DRAWN {
                layout.before = ROW_PADDING;
                layout.after = after;
            }
            layout
        };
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
                    line_halves: ROW_HEIGHT * 2,
                    lift_halves: 1,
                    before: if ICONS_DRAWN { ROW_PADDING } else { 0 },
                    after: if ICONS_DRAWN && open {
                        ROW_PADDING + BODY_BEFORE
                    } else {
                        FOLD_AFTER
                    },
                    decoration: drawn.then_some(TextDecoration::Disclosure {
                        color: chevron,
                        gap: 4,
                        size: 12,
                        open,
                    }),
                    ..Paragraph::default()
                },
                Some((toggle(&label, open), RowKey::Fold(index), open)),
                if ICONS_DRAWN && !open && answer_follows {
                    PROSE_BEFORE
                } else {
                    0
                },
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
            let live = message.streaming && message.content.trim().is_empty();
            let last = if !ICONS_DRAWN {
                0
            } else if live_answer.is_some() {
                PROSE_BEFORE
            } else if calls.is_empty() {
                after_last
            } else {
                0
            };
            line(
                buffer,
                actions,
                title,
                if live && ICONS_DRAWN { running } else { row },
                iconic(
                    folded_rule(
                        heading(rows(ROW_HEIGHT * 2), ROW_PADDING + BODY_BEFORE),
                        ROW_PADDING,
                        ROW_PADDING + BODY_BEFORE,
                    ),
                    icons::BRAIN,
                    muted,
                    true,
                ),
                Some((toggle(title, open), RowKey::Thinking(index), open)),
                if open { 0 } else { last },
            );
            if open {
                let mut layout = body(rows(THINKING_LINE), THINKING_BODY);
                layout.guides[0] = guide(rows(0).inset + THINKING_GUIDE, 0, 0);
                line(
                    buffer,
                    actions,
                    &message.thinking,
                    row,
                    folded_rule(layout, 0, BODY_BEFORE),
                    None,
                    if ICONS_DRAWN { BODY_BEFORE + last } else { 0 },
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
        let lead = match &answer_range {
            Some(answer) if ICONS_DRAWN && !answer.is_empty() => {
                SECTION_AFTER + code_padding(&buffer.snapshot(), answer.end, &prose)
            }
            _ => 0,
        };
        let work = |layout, after, first| {
            let mut layout = heading(layout, after);
            layout.before += if first { lead } else { 0 };
            layout
        };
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
                if ICONS_DRAWN && calls.iter().any(|(_, _, s)| *s == ToolState::Running) {
                    running
                } else {
                    row
                },
                iconic(
                    folded_rule(
                        work(
                            rows(ROW_HEIGHT * 2),
                            ROW_PADDING + if open { 2 } else { SECTION_AFTER },
                            true,
                        ),
                        ROW_PADDING,
                        ROW_PADDING + if open { 2 } else { SECTION_AFTER },
                    ),
                    icon,
                    muted,
                    true,
                ),
                Some((toggle(&summary, open), key, open)),
                if open { 0 } else { after_last },
            );
            if !open {
                return answer_range;
            }
        }
        let last_row = calls.len().saturating_sub(1);
        for (shown, (at, call, state)) in calls.into_iter().enumerate() {
            let last = shown == last_row;
            let label = tool_label(call, state, self.root.as_deref());
            let title = tool_title(&label, state);
            let tone = TextStyle {
                foreground: Some(match state {
                    ToolState::Error => appearance::danger_text(),
                    ToolState::Interrupted => muted,
                    ToolState::Running if ICONS_DRAWN => muted,
                    _ => Rgb::from_hex(prose.palette.text[3]),
                }),
                ..row
            };
            let member = |line_halves, above, below| {
                let base = rows(line_halves);
                let mut layout = Paragraph {
                    inset: base.inset + if grouped { GROUP_NEST } else { 0 },
                    end_inset: if ICONS_DRAWN && grouped {
                        MEMBER_END_INSET
                    } else {
                        base.end_inset
                    },
                    ..base
                };
                if grouped {
                    layout.guides[0] = guide(base.inset + GROUP_GUIDE, above, below);
                }
                let below = below + if last { SECTION_AFTER } else { 0 };
                folded_rule(layout, above, below)
            };
            let row_after = match (ICONS_DRAWN, last) {
                (false, _) => 0,
                (true, false) => 1,
                (true, true) => SECTION_AFTER,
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
            let output = open.then(|| tool_card::Body::of(call));
            let output = output.filter(|body| !body.is_empty());
            let below = if output.is_some() {
                BODY_BEFORE
            } else {
                ROW_PADDING + row_after
            };
            let reach = if last && output.is_none() {
                ROW_PADDING
            } else {
                below
            };
            let end = if last { after_last } else { 0 };
            line(
                buffer,
                actions,
                &title,
                tone,
                iconic(
                    work(member(ROW_HEIGHT * 2, ROW_PADDING, reach), below, !grouped),
                    kind_icon(kind),
                    ink,
                    expandable,
                ),
                expandable.then(|| (toggle(&title, open), key, open)),
                if output.is_some() { 0 } else { end },
            );
            if let Some(output) = output {
                let after = ROW_PADDING + row_after;
                let reach = if last { ROW_PADDING } else { after };
                if ICONS_DRAWN {
                    let row = member(TOOL_LINE, 0, output.after() + reach);
                    let parts = tool_card::parts(call, &output, &prose, body(row, TOOL_BODY));
                    let count = parts.len();
                    for (at, part) in parts.into_iter().enumerate() {
                        let after = if at + 1 == count {
                            output.after() + after + end
                        } else {
                            0
                        };
                        let mut runs = part.runs.iter();
                        if let Some((text, style)) = runs.next() {
                            line(buffer, actions, text, *style, part.layout, None, after);
                        }
                        for (text, style) in runs {
                            buffer.push_styled(text, *style);
                        }
                    }
                    continue;
                }
                let tool_card::Body::Text(output) = &output else {
                    continue;
                };
                line(
                    buffer,
                    actions,
                    output,
                    TextStyle {
                        font: prose.code,
                        ..detail
                    },
                    body(member(TOOL_LINE, 0, reach), TOOL_BODY),
                    None,
                    0,
                );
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
            let mut buffer = TextBuffer::for_document(&self.document.0);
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
                line_halves: 40,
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
                    let pending = message.streaming && message.answer(self.visibility).is_empty();
                    let gap = message_gap(before, role, activity || pending);
                    buffer.push_styled("\n", prose.body);
                    let gap = if meta {
                        gap.saturating_sub(2 * (meta::META_HEIGHT + meta::META_BEFORE))
                            .max(2)
                    } else {
                        gap
                    };
                    buffer.set_paragraph(Some(Paragraph {
                        line_height: gap.div_ceil(2),
                        line_halves: gap,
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
                            has_text,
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
pub(super) const ICONS_DRAWN: bool = cfg!(target_os = "macos");
const ICON_SIZE: u16 = 14;
const ICON_GAP: u16 = 11;
const ICON_ROOM: u16 = 28;
const THINKING_BODY: u16 = 36;
const THINKING_GUIDE: u16 = 23;
const THINKING_LINE: u16 = 39;
const TOOL_LINE: u16 = 36;
const GROUP_GUIDE: u16 = 7;
const ROW_PADDING: u16 = 3;
const BODY_BEFORE: u16 = 4;
const SECTION_AFTER: u16 = 8;
const PROSE_BEFORE: u16 = 2;
const HEADING_END_INSET: u16 = TRANSCRIPT_PROSE_INSET - 1;
const MEMBER_END_INSET: u16 = TRANSCRIPT_PROSE_INSET + 1;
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
            line_halves: 39,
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
                color: window,
                radius: 8,
                padding_x: BUBBLE_PADDING_X + 1,
                padding_y: 9,
                border: Some(appearance::surface_ring(window, 5)),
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

fn code_padding(text: &TextSnapshot, end: usize, prose: &bruhs_ui::text::Prose) -> u16 {
    let panel = prose.layout.map(|layout| layout.code);
    panel
        .filter(|_| end > 0 && text.snippet_at(end - 1).is_some())
        .map_or(0, |panel| {
            panel.padding_y + u16::from(panel.border.is_some())
        })
}

fn message_gap(before: Role, after: Role, activity: bool) -> u16 {
    match (before, after) {
        (Role::User, Role::Assistant) if ICONS_DRAWN => 104 + if activity { 0 } else { 4 },
        (Role::User, Role::Assistant) if activity => 102,
        (Role::User, _) => 108,
        (_, Role::User) => 120,
        _ => 64,
    }
}
