use super::*;
use bruhs_models::{MessageDirection, MessageSendState};
use peel::{document, DocumentId, Paragraph, Rgb, TextBuffer, TextDecoration, TextSnapshot, Theme};
use std::cell::RefCell;

struct Layout {
    width: u16,
    theme: Theme,
    text: TextSnapshot,
}

#[derive(Default)]
pub(super) struct Transcript {
    identity: DocumentId,
    cached: RefCell<Option<Layout>>,
}

impl Transcript {
    pub(super) fn view(&self, record: &Conversation, width: u16, short: bool) -> View<Action> {
        let theme = appearance::theme();
        let mut cache = self.cached.borrow_mut();
        if !cache
            .as_ref()
            .is_some_and(|entry| entry.width == width && entry.theme == theme)
        {
            *cache = Some(Layout {
                width,
                theme,
                text: self.render(record, width, theme),
            });
        }
        let text = cache.as_ref().expect("rendered conversation").text.clone();
        let lines = if short && text.byte_len() <= 512 {
            text.text()
                .lines()
                .map(|line| {
                    appearance::wrapped_lines(
                        line,
                        (f64::from(width) * 0.88 - 34.).max(1.),
                        f64::from(theme.body.size) * 0.7,
                    )
                })
                .fold(0u16, u16::saturating_add)
        } else {
            u16::MAX
        };
        let doc = document("local-transcript", "Conversation messages", text).control_style(
            ControlStyle {
                text: theme.body,
                fill: Some(theme.window),
                text_padding: Some((0, 14)),
                ..Default::default()
            },
        );
        if short {
            doc.height(match lines {
                0..=3 => 120,
                4 if cfg!(target_os = "macos") => 156,
                5 if cfg!(target_os = "macos") => 168,
                _ => 220,
            })
        } else {
            doc
        }
    }

    fn render(&self, record: &Conversation, width: u16, theme: Theme) -> TextSnapshot {
        let mut text = TextBuffer::for_document(&self.identity);
        let palette = appearance::prose().palette;
        let today = bruhs_ui::calendar::now().date();
        let mut first = true;
        for msg in &record.messages {
            if msg.send_state == MessageSendState::Draft {
                continue;
            }
            let outgoing = msg.direction == MessageDirection::Outgoing;
            let side = width.saturating_mul(12) / 100;
            let (inset, end_inset, fill, border) = if outgoing {
                (12 + side, 12, palette.surface[2], palette.surface[3])
            } else {
                (12, 12 + side, palette.surface[1], palette.surface[2])
            };
            if !first {
                text.set_paragraph(None);
                text.push("\n");
            }
            let layout = Paragraph {
                inset,
                end_inset,
                line_height: 20,
                decoration: Some(TextDecoration::Background {
                    color: Rgb::from_hex(fill),
                    radius: 8,
                    padding_x: 12,
                    padding_y: 10,
                    border: Some(Rgb::from_hex(border)),
                }),
                ..Default::default()
            };
            text.set_paragraph(Some(Paragraph {
                before: if first { 0 } else { 32 },
                line_height: 16,
                trailing_tab: Some(width.saturating_sub(end_inset + 10)),
                ..layout
            }));
            let time = browse::card_date(msg.sent_at_ms, today, true);
            let note = if msg.logged_locally() {
                "Logged here, not sent  "
            } else {
                ""
            };
            let sender = msg.sender_name.replace(['\n', '\r', '\t'], " ");
            text.push_styled(&format!("{sender}\t{note}{time}\n"), theme.secondary);
            text.set_paragraph(Some(Paragraph {
                before: 4,
                ..layout
            }));
            text.push_styled(&msg.body, theme.body);
            first = false;
        }
        if first {
            text.push("Draft only");
        }
        text.snapshot().start_at_top(true)
    }
}
