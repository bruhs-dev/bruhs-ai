use super::*;
use bruhs_models::logic::{
    context_chip::{insert_chip, ChipKind},
    context_meter::{format_tokens, ContextReading},
    transcript::fold_duration_label,
};
use peel::{Context, HoverReveal, TextAction};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MetaEvent {
    Cite(usize),
    Copy(usize),
    Copied(u64, usize),
    Export(usize),
    Fork(usize),
    OpenForkSource,
    Row(super::RowKey),
    Choice(usize, usize, usize),
}

pub(super) const META_HEIGHT: u16 = if super::render::ICONS_DRAWN { 26 } else { 24 };
pub(super) const META_BEFORE: u16 = 8;
const CITE_PADDING: u16 = 6;
const COPIED_VISIBLE: std::time::Duration = std::time::Duration::from_millis(1_500);

impl Message {
    pub(super) fn has_meta(&self) -> bool {
        Role::parse_lossy(&self.role) == Role::Assistant
            && !self.streaming
            && self.error.is_none()
            && !self.interrupted_by_restart
    }
}

fn clock_time(at_ms: i64) -> Option<String> {
    use bruhs_ui::calendar::{local_offset_minutes_east, wall_clock_from_instant};
    let wall = wall_clock_from_instant(at_ms, local_offset_minutes_east)?;
    Some(wall.format(bruhs_ui::clock_format::pattern()).to_string())
}

pub(super) fn meta_details(message: &StoredMessage) -> Vec<String> {
    let duration = duration_ms(
        message.started_at_ms,
        message.completed_at_ms,
        message.duration_ms,
    )
    .map(fold_duration_label);
    let tokens = message.usage.map(|u| {
        format!(
            "{} in, {} out",
            format_tokens(u.input_tokens),
            format_tokens(u.output_tokens)
        )
    });
    let time = message
        .completed_at_ms
        .or(message.started_at_ms)
        .and_then(clock_time);
    message
        .model
        .clone()
        .into_iter()
        .chain(duration)
        .chain(tokens)
        .chain(time)
        .collect()
}

fn reply_action(
    action: TextAction<crate::Action>,
    icon: &'static str,
    style: TextStyle,
) -> TextAction<crate::Action> {
    if !cfg!(target_os = "macos") {
        return action;
    }
    let Some(ink) = style.foreground else {
        return action;
    };
    action.button(peel::InlineButton {
        trailing: false,
        offset: 0,
        width: None,
        style: peel::ControlStyle {
            svg: Some(appearance::tinted_icon(icon, ink)),
            svg_size: Some(14),
            icon_only: true,
            ..Default::default()
        },
    })
}

impl History {
    pub(super) fn append_meta(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<TextAction<crate::Action>>,
        index: usize,
        turn_start: usize,
    ) -> HoverReveal {
        let message = &self.messages[index];
        let prose = appearance::transcript();
        let muted = TextStyle {
            font: appearance::small_label().font,
            size: 12,
            foreground: Some(Rgb::from_hex(prose.palette.text[4])),
            ..prose.body
        };
        let has_text = !message.content.trim().is_empty();
        buffer.set_paragraph(Some(Paragraph {
            inset: appearance::TRANSCRIPT_PROSE_INSET + if has_text { CITE_PADDING } else { 0 },
            end_inset: appearance::TRANSCRIPT_PROSE_INSET,
            line_height: META_HEIGHT,
            line_halves: META_HEIGHT * 2,
            before: META_BEFORE,
            ..Paragraph::default()
        }));
        let start = buffer.snapshot().utf16_len();
        let mut first = true;
        let mut item = |buffer: &mut TextBuffer, text: &str, style: TextStyle, gap: &str| {
            if !first {
                buffer.push_styled(gap, muted);
            }
            first = false;
            let at = buffer.snapshot().utf16_len();
            buffer.push_styled(text, style);
            at..buffer.snapshot().utf16_len()
        };
        if has_text {
            let cite = TextStyle {
                foreground: Some(Rgb::from_hex(prose.palette.accent[3])),
                ..muted
            };
            let range = item(buffer, "Cite in composer", cite, "  ");
            actions.push(TextAction::new(
                range,
                "Cite in composer",
                crate::Action::Meta(MetaEvent::Cite(index)),
            ));
            let copied = self.copied == Some(index);
            let (title, style) = if copied {
                (
                    "Copied",
                    TextStyle {
                        foreground: Some(appearance::fruit(
                            bruhs_ui::tokens::PANDAN_400_DARK,
                            0x286924,
                        )),
                        ..muted
                    },
                )
            } else {
                ("Copy", muted)
            };
            let range = item(buffer, title, style, "  ");
            actions.push(reply_action(
                TextAction::new(
                    range,
                    if copied { "Copied" } else { "Copy response" },
                    crate::Action::Meta(MetaEvent::Copy(index)),
                ),
                if copied {
                    bruhs_ui::icons::CHECK
                } else {
                    bruhs_ui::icons::COPY
                },
                style,
            ));
        }
        if cfg!(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux"
        )) && self.exportable(index)
        {
            let range = item(buffer, "Export", muted, "  ");
            actions.push(reply_action(
                TextAction::new(
                    range,
                    "Export reply",
                    crate::Action::Meta(MetaEvent::Export(index)),
                ),
                bruhs_ui::icons::DOWNLOAD,
                muted,
            ));
        }
        if self.can_fork(index) {
            let range = item(buffer, "Fork", muted, "  ");
            actions.push(reply_action(
                TextAction::new(
                    range,
                    "Fork from this response",
                    crate::Action::Meta(MetaEvent::Fork(index)),
                ),
                bruhs_ui::icons::GIT_BRANCH,
                muted,
            ));
        }
        for (at, detail) in meta_details(message).iter().enumerate() {
            item(buffer, detail, muted, if at == 0 { "  " } else { " " });
        }
        let end = buffer.snapshot().utf16_len();
        HoverReveal {
            hover: turn_start..end,
            shown: start..end,
        }
    }

    pub(super) fn close_turn(&mut self, mut buffer: TextBuffer) {
        let index = self.messages.len() - 1;
        if !self.messages[index].has_meta() {
            return;
        }
        buffer.push_styled("\n", appearance::transcript().body);
        let mut actions: Vec<_> = self
            .actions
            .take()
            .iter()
            .flat_map(|old| old.iter().cloned())
            .collect();
        let reveal = self.append_meta(&mut buffer, &mut actions, index, self.tail.get());
        let mut reveals = self.reveals.borrow().to_vec();
        reveals.push(reveal);
        self.reveals.replace(reveals.into());
        let _ = self.actions.set(actions.into());
        self.text = buffer.snapshot().into();
    }

    pub(crate) fn reveals(&self) -> Rc<[HoverReveal]> {
        self.reveals.borrow().clone()
    }

    pub(crate) fn latest_context_reading(&self) -> Option<ContextReading> {
        self.messages
            .iter()
            .rev()
            .filter(|m| Role::parse_lossy(&m.role) == Role::Assistant)
            .find_map(|m| {
                m.usage.map(|u| {
                    ContextReading::new(
                        bruhs_models::logic::compact::window_tokens(
                            u.context_tokens,
                            u.input_tokens,
                            u.cache_read_input_tokens,
                            u.cache_creation_input_tokens,
                        ),
                        m.model.as_deref().unwrap_or_default(),
                    )
                })
            })
    }

    pub(crate) fn last_activity_ms(&self) -> Option<i64> {
        self.messages
            .iter()
            .rev()
            .find_map(|m| m.completed_at_ms.or(m.started_at_ms))
    }

    fn quotable(&self, index: usize) -> Option<&str> {
        self.messages
            .get(index)
            .filter(|m| m.has_meta() && !m.content.trim().is_empty())
            .map(|m| m.content.as_str())
    }

    fn show_copied(&mut self, index: Option<usize>) {
        if self.copied != index {
            self.copied = index;
            self.invalidate();
        }
    }
}

#[cfg(test)]
pub(crate) fn prose(text: &TextSnapshot, reveals: &[HoverReveal]) -> String {
    let hidden: Vec<_> = reveals
        .iter()
        .map(|r| r.shown.start.saturating_sub(1)..r.shown.end)
        .collect();
    let mut units = 0;
    let mut shown = String::new();
    for ch in text.text().chars() {
        if !hidden.iter().any(|range| range.contains(&units)) {
            shown.push(ch);
        }
        units += ch.len_utf16();
    }
    shown
}

impl Sidebar {
    pub(crate) fn meta_event(&mut self, event: MetaEvent, cx: &mut Context<crate::Action>) {
        match event {
            MetaEvent::Cite(index) => {
                self.close_mentions(cx);
                let thread = self.threads.get_mut(&self.current).expect("current thread");
                let Some(quote) = thread.reply.quotable(index).map(str::to_owned) else {
                    return;
                };
                let (draft, caret, chips) = insert_chip(
                    &thread.draft,
                    &thread.chips,
                    thread.draft.len(),
                    bruhs_models::Uuid::new_v4().to_string(),
                    ChipKind::Citation {
                        message_id: index.to_string(),
                        quote,
                        comment: String::new(),
                    },
                );
                thread.draft = draft;
                thread.chips = chips;
                self.slash_edited();
                cx.focus_at("draft", caret);
            }
            MetaEvent::Copy(index) => {
                let thread = self.threads.get_mut(&self.current).expect("current thread");
                let copied = thread
                    .reply
                    .quotable(index)
                    .is_some_and(|text| cx.copy_text(text));
                if copied {
                    let key = thread.key;
                    for other in self.threads.values_mut() {
                        other.reply.show_copied((other.key == key).then_some(index));
                    }
                    cx.after(
                        "copy-response",
                        COPIED_VISIBLE,
                        crate::Action::Meta(MetaEvent::Copied(key, index)),
                    );
                }
            }
            MetaEvent::Export(index) => {
                self.export_event(crate::chat::export::Event::Open(index), cx);
            }
            MetaEvent::Fork(index) => self.fork_from_reply(index, cx),
            MetaEvent::OpenForkSource => self.open_fork_source(cx),
            MetaEvent::Choice(message, block, option) => {
                if let Some(thread) = self.threads.get_mut(&self.current) {
                    thread.reply.select_choice(message, block, option);
                }
            }
            MetaEvent::Row(key) => {
                if let Some(thread) = self.threads.get_mut(&self.current) {
                    thread.reply.toggle_row(key);
                }
            }
            MetaEvent::Copied(key, index) => {
                if let Some(thread) = self.threads.values_mut().find(|t| t.key == key) {
                    if thread.reply.copied == Some(index) {
                        thread.reply.show_copied(None);
                    }
                }
            }
        }
    }
}
