use super::*;
use bruhs_models::logic::transcript::{desktop_tool_pick_str as field, TERMINAL_COMMAND_PREFIX};
use peel::{CardPadding, Separator};
use std::borrow::Cow;

mod changes;
mod question;
use changes::Changes;
use question::Question;

const LINE: u16 = 18;
const PADDING: u8 = 9;
const PADDING_Y: u16 = PADDING as u16;
const TITLE_LIFT: u16 = 2;
const ABOVE_RULE: u8 = 4;
const TITLE_RULE: u16 = ABOVE_RULE as u16;
const TITLE_GAP: u16 = TITLE_RULE + PADDING_Y;
const MARGIN: u16 = 12;
const HAIRLINE: u8 = 1;
const BORDER: u16 = HAIRLINE as u16;
const PADDING_X: u16 = BORDER + 12;
const EDGE: u16 = MARGIN + PADDING_X;
const AFTER: u16 = PADDING_Y + MARGIN;

pub(super) struct Part<'a> {
    pub(super) runs: Vec<(Cow<'a, str>, TextStyle)>,
    pub(super) layout: Paragraph,
}

impl<'a> Part<'a> {
    fn new(text: &'a str, style: TextStyle, layout: Paragraph) -> Self {
        Self {
            runs: vec![(text.into(), style)],
            layout,
        }
    }
}

pub(super) enum Body {
    Changes(Changes),
    Question(Question),
    Text(String),
}

impl Body {
    pub(super) fn of(call: &ToolCall) -> Self {
        let text = || Self::Text(desktop_tool_body_text(call));
        if !ICONS_DRAWN {
            return text();
        }
        Changes::of(call)
            .map(Self::Changes)
            .or_else(|| Question::of(call).map(Self::Question))
            .unwrap_or_else(text)
    }

    pub(super) fn is_empty(&self) -> bool {
        matches!(self, Self::Text(text) if text.is_empty())
    }

    pub(super) fn after(&self) -> u16 {
        match self {
            Self::Question(question) if !question.answered() => MARGIN,
            Self::Changes(_) => changes::BELOW + MARGIN,
            _ => AFTER,
        }
    }
}

fn title(call: &ToolCall) -> Option<String> {
    let input = |key| field(&call.input, key).filter(|text| !text.is_empty());
    match call.tool.as_str() {
        "Bash" => input("command").map(|command| format!("{TERMINAL_COMMAND_PREFIX}{command}")),
        "Read" | "Edit" | "Write" => input("file_path").map(str::to_owned),
        _ => None,
    }
}

fn split<'a>(call: &ToolCall, text: &'a str) -> (Option<&'a str>, Option<&'a str>) {
    let whole = text.trim_end_matches('\n');
    let Some(title) = title(call).filter(|title| text.starts_with(title.as_str())) else {
        return (None, Some(whole));
    };
    if whole.len() <= title.len() {
        return (Some(whole), None);
    }
    match whole[title.len()..].strip_prefix("\n\n") {
        Some(body) => (Some(&whole[..title.len()]), Some(body)),
        None => (None, Some(whole)),
    }
}

fn guides(row: Paragraph, above: u16, below: u16) -> [Option<Guide>; 2] {
    row.guides.map(|guide| {
        guide.map(|guide| Guide {
            above,
            below: below.min(guide.below),
            ..guide
        })
    })
}

struct Frame {
    row: Paragraph,
    line: Paragraph,
    edge: u16,
    rule: Rgb,
    body: TextStyle,
    path: TextStyle,
    title: TextStyle,
    prose: TextStyle,
    palette: bruhs_ui::tokens::Palette,
}

impl Frame {
    fn new(prose: &bruhs_ui::text::Prose, row: Paragraph) -> Self {
        let window = Rgb::from_hex(prose.palette.surface[0]);
        let (panel, card) = tool_panel(prose);
        let body = TextStyle {
            font: prose.code,
            ..panel
        };
        let path = TextStyle {
            foreground: Some(Rgb::from_hex(prose.palette.text[3])),
            ..body
        };
        let edge = row.inset + EDGE;
        Self {
            row,
            line: Paragraph {
                inset: edge,
                end_inset: HEADING_END_INSET + EDGE,
                line_height: LINE,
                line_halves: LINE * 2,
                lift_halves: 0,
                decoration: card.decoration,
                ..row
            },
            edge,
            rule: appearance::overlay(window, Rgb::from_hex(prose.palette.surface[2]), 50),
            body,
            path,
            title: TextStyle {
                font: if prose.code == prose.body.font {
                    prose.strong
                } else {
                    prose.code
                },
                ..path
            },
            prose: prose.body,
            palette: prose.palette,
        }
    }

    fn hanging(self, hang: u16, top: u16, bottom: u16) -> Self {
        let line = Paragraph {
            inset: self.edge + hang,
            first_line_inset: Some(self.edge),
            card_padding: Some(CardPadding {
                left: PADDING_X + hang,
                top,
                right: PADDING_X,
                bottom,
            }),
            ..self.line
        };
        Self { line, ..self }
    }

    fn ruled(&self, layout: Paragraph) -> Paragraph {
        Paragraph {
            separator: Some(Separator {
                color: self.rule,
                inset: self.row.inset,
                end_inset: HEADING_END_INSET,
                offset: -layout.before.cast_signed(),
            }),
            ..layout
        }
    }

    fn opening(&self, layout: Paragraph) -> Paragraph {
        self.ruled(Paragraph {
            before: BORDER + MARGIN + layout.card_padding.map_or(PADDING_Y, |sides| sides.top),
            ..layout
        })
    }

    fn raised(&self) -> Paragraph {
        Paragraph {
            lift_halves: TITLE_LIFT * 2,
            ..self.line
        }
    }

    fn divider(&self, height: u16) -> Paragraph {
        Paragraph {
            line_height: height,
            line_halves: height * 2,
            separator: Some(Separator {
                color: self.rule,
                inset: self.row.inset + MARGIN + BORDER,
                end_inset: HEADING_END_INSET + MARGIN + BORDER,
                offset: TITLE_RULE.cast_signed(),
            }),
            ..self.line
        }
    }
}

fn lines(text: &str, style: TextStyle, first: Paragraph, rest: Paragraph) -> Vec<Part<'_>> {
    let (head, tail) = text
        .split_once('\n')
        .map_or((text, None), |(head, tail)| (head, Some(tail)));
    let mut parts = vec![Part::new(head, style, first)];
    parts.extend(tail.map(|text| Part::new(text, style, rest)));
    parts
}

fn output<'a>(call: &ToolCall, text: &'a str, frame: &Frame) -> Vec<Part<'a>> {
    let line = frame.line;
    let (title, body) = split(call, text);
    let Some(title) = title else {
        let body = body.unwrap_or_default();
        return lines(body, frame.body, frame.opening(line), line);
    };
    let Some(body) = body else {
        return lines(title, frame.title, frame.opening(line), line);
    };
    let raised = frame.raised();
    let mut parts = lines(title, frame.title, frame.opening(raised), raised);
    parts.push(Part::new("", frame.body, frame.divider(TITLE_GAP)));
    parts.extend(lines(body, frame.body, line, line));
    parts
}

pub(super) fn parts<'a>(
    call: &'a ToolCall,
    body: &'a Body,
    prose: &bruhs_ui::text::Prose,
    row: Paragraph,
) -> Vec<Part<'a>> {
    let mut parts = match body {
        Body::Changes(changes) => changes.parts(call, Frame::new(prose, row)),
        Body::Question(question) => question.parts(&Frame::new(prose, row)),
        Body::Text(text) => output(call, text, &Frame::new(prose, row)),
    };
    let last = parts.len().saturating_sub(1);
    for (at, Part { layout, .. }) in parts.iter_mut().enumerate() {
        let below = if at == last {
            layout.after = 0;
            u16::MAX
        } else {
            layout.after
        };
        layout.guides = guides(row, layout.before, below);
    }
    parts
}

#[cfg(test)]
mod tests;
