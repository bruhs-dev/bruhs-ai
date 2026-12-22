use super::{History, Message, MetaEvent};
use crate::Action;
use bruhs_models::logic::rich_response::{choice_blocks, ChoiceBlock, CHOICE_FENCE};
use bruhs_ui::text::{document::parse_markdown, Prose};
use peel::{Paragraph, Rgb, TextAction, TextBuffer, TextDecoration, TextStyle};
use std::cell::{OnceCell, RefMut};

const PANEL_PADDING_X: u16 = 12;
const PANEL_PADDING_Y: u16 = 8;
const PANEL_GAP: u16 = 6;

pub(super) struct Panel {
    selected: usize,
    controls: Vec<TextAction<Action>>,
}

pub(super) struct Choices<'a> {
    panels: RefMut<'a, Vec<Panel>>,
    tail: Option<&'a OnceCell<bruhs_ui::text::MarkdownStream>>,
    message: usize,
    next: usize,
}

impl Message {
    pub(super) fn choices(&self, message: usize) -> Choices<'_> {
        Choices {
            panels: self.choices.borrow_mut(),
            tail: self.streaming.then_some(&self.rendered),
            message,
            next: 0,
        }
    }
}

impl History {
    pub(super) fn select_choice(&mut self, message: usize, block: usize, option: usize) {
        let Some(panel) = self
            .messages
            .get_mut(message)
            .and_then(|item| item.choices.get_mut().get_mut(block))
        else {
            return;
        };
        if option < panel.controls.len() && panel.selected != option {
            panel.selected = option;
            self.invalidate();
        }
    }

    pub(super) fn append_live(
        &self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<TextAction<Action>>,
        index: usize,
        prose: &Prose,
        column: Paragraph,
    ) {
        let message = &self.messages[index];
        let answer = message.answer(self.visibility);
        if answer.contains(CHOICE_FENCE) {
            message
                .choices(index)
                .append(buffer, actions, prose, column, answer);
        } else {
            let rendered = message.rendered.get_or_init(|| prose.stream(answer));
            buffer.push_snapshot(&rendered.snapshot());
        }
    }
}

impl Choices<'_> {
    pub(super) fn append(
        &mut self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<TextAction<Action>>,
        prose: &Prose,
        column: Paragraph,
        text: &str,
    ) {
        let mut cursor = 0;
        for block in choice_blocks(text)
            .into_iter()
            .take(8usize.saturating_sub(self.next))
        {
            let prefix = &text[cursor..block.range.start];
            if !prefix.trim().is_empty() {
                prose.append(buffer, &parse_markdown(prefix));
                buffer.push_styled("\n", prose.body);
            }
            self.panel(buffer, actions, prose, column, &block);
            cursor = block.range.end;
            buffer.push_styled("\n", prose.body);
            buffer.set_paragraph(Some(Paragraph {
                line_height: PANEL_PADDING_Y + PANEL_GAP,
                ..Paragraph::default()
            }));
            if text[cursor..].trim().is_empty() {
                buffer.push_styled(" ", prose.body);
            } else {
                buffer.push_styled("\n", prose.body);
                buffer.set_paragraph(Some(column));
            }
        }
        if cursor == 0 || !text[cursor..].trim().is_empty() {
            let tail = &text[cursor..];
            if let Some(stream) = self.tail {
                let rendered = stream.get_or_init(|| prose.stream(tail));
                buffer.push_snapshot(&rendered.snapshot());
            } else {
                prose.append(buffer, &parse_markdown(tail));
            }
        }
    }

    fn panel(
        &mut self,
        buffer: &mut TextBuffer,
        actions: &mut Vec<TextAction<Action>>,
        prose: &Prose,
        column: Paragraph,
        block: &ChoiceBlock<'_>,
    ) {
        let ordinal = self.next;
        self.next += 1;
        let names = block
            .views
            .iter()
            .map(|(label, _)| format!("{}, {label}", block.title));
        let same = self.panels.get(ordinal).is_some_and(|panel| {
            panel
                .controls
                .iter()
                .map(|control| control.name.as_str())
                .eq(names.clone())
        });
        if !same {
            self.panels.truncate(ordinal);
            self.panels.push(Panel {
                selected: 0,
                controls: names
                    .enumerate()
                    .map(|(i, name)| {
                        TextAction::new(
                            0..0,
                            name,
                            Action::Meta(MetaEvent::Choice(self.message, ordinal, i)),
                        )
                    })
                    .collect(),
            });
        }
        let panel = &self.panels[ordinal];
        let strong = TextStyle {
            font: prose.strong,
            ..prose.body
        };
        buffer.set_paragraph(Some(Paragraph {
            before: 8,
            after: 6,
            ..column
        }));
        buffer.push_styled(block.title, strong);
        buffer.push_styled("\n", strong);
        buffer.set_paragraph(Some(column));
        let surface = Rgb::from_hex(prose.palette.surface[1]);
        for (i, (label, _)) in block.views.iter().enumerate() {
            let selected = i == panel.selected;
            let mut control = panel.controls[i].clone();
            control.selected = Some(selected);
            control.action = Action::Meta(MetaEvent::Choice(self.message, ordinal, i));
            if selected {
                control.name.push_str(", selected");
            }
            if i > 0 {
                buffer.push_styled("   ", prose.body);
            }
            let start = buffer.snapshot().utf16_len();
            let style = TextStyle {
                size: 13,
                font: if selected {
                    prose.strong
                } else {
                    prose.body.font
                },
                background: selected.then_some(surface),
                underline: !selected,
                ..prose.body
            };
            let caption = if selected {
                format!(" ✓ {label} ")
            } else {
                (*label).to_owned()
            };
            buffer.push_styled(&caption.replace(' ', "\u{a0}"), style);
            control.utf16 = start..buffer.snapshot().utf16_len();
            actions.push(control);
        }
        buffer.push_styled("\n", prose.body);
        let body = Paragraph {
            inset: column.inset + PANEL_PADDING_X,
            end_inset: column.end_inset + PANEL_PADDING_X,
            decoration: Some(TextDecoration::Background {
                color: surface,
                radius: 10,
                padding_x: PANEL_PADDING_X,
                padding_y: PANEL_PADDING_Y,
                border: None,
            }),
            ..column
        };
        let content = block.views[panel.selected].1;
        let first = content.find('\n').map_or(content.len(), |end| end + 1);
        buffer.set_paragraph(Some(Paragraph {
            before: PANEL_PADDING_Y + PANEL_GAP,
            ..body
        }));
        buffer.push_styled(&content[..first], prose.body);
        buffer.set_paragraph(Some(body));
        buffer.push_styled(&content[first..], prose.body);
    }
}

#[cfg(test)]
mod tests;
