use super::*;
use bruhs_models::logic::transcript::{desktop_tool_pick_str, TERMINAL_COMMAND_PREFIX};
use peel::Separator;

const LINE: u16 = 18;
const PADDING_Y: u16 = 9;
const TITLE_LIFT: u16 = 2;
const TITLE_RULE: u16 = 4;
const TITLE_GAP: u16 = TITLE_RULE + PADDING_Y;
const MARGIN: u16 = 12;
const BORDER: u16 = 1;
const EDGE: u16 = MARGIN + BORDER + 12;
const BEFORE: u16 = 1 + MARGIN + PADDING_Y;
pub(super) const AFTER: u16 = PADDING_Y + MARGIN;

pub(super) struct Part<'a> {
    pub(super) text: &'a str,
    pub(super) style: TextStyle,
    pub(super) layout: Paragraph,
}

fn title(call: &ToolCall) -> Option<String> {
    let input = |key| desktop_tool_pick_str(&call.input, key).filter(|text| !text.is_empty());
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

pub(super) fn parts<'a>(
    call: &ToolCall,
    text: &'a str,
    prose: &bruhs_ui::text::Prose,
    row: Paragraph,
) -> Vec<Part<'a>> {
    let window = Rgb::from_hex(prose.palette.surface[0]);
    let rule = appearance::overlay(window, Rgb::from_hex(prose.palette.surface[2]), 50);
    let (panel, card) = tool_panel(prose);
    let body_style = TextStyle {
        font: prose.code,
        ..panel
    };
    let title_style = TextStyle {
        font: if prose.code == prose.body.font {
            prose.strong
        } else {
            prose.code
        },
        foreground: Some(Rgb::from_hex(prose.palette.text[3])),
        ..panel
    };
    let line = Paragraph {
        inset: row.inset + EDGE,
        end_inset: HEADING_END_INSET + EDGE,
        line_height: LINE,
        line_halves: LINE * 2,
        lift_halves: 0,
        decoration: card.decoration,
        guides: guides(row, 0, 0),
        ..row
    };
    let opening = |layout: Paragraph| Paragraph {
        before: BEFORE,
        guides: guides(row, BEFORE, 0),
        separator: Some(Separator {
            color: rule,
            inset: row.inset,
            end_inset: HEADING_END_INSET,
            offset: -BEFORE.cast_signed(),
        }),
        ..layout
    };
    let mut parts = Vec::new();
    let mut lines = |text: &'a str, style, first, rest| {
        let (head, tail) = text
            .split_once('\n')
            .map_or((text, None), |(head, tail)| (head, Some(tail)));
        parts.push(Part {
            text: head,
            style,
            layout: first,
        });
        parts.extend(tail.map(|text| Part {
            text,
            style,
            layout: rest,
        }));
    };
    match split(call, text) {
        (Some(title), Some(body)) => {
            let raised = Paragraph {
                lift_halves: TITLE_LIFT * 2,
                ..line
            };
            lines(title, title_style, opening(raised), raised);
            let gap = Paragraph {
                line_height: TITLE_GAP,
                line_halves: TITLE_GAP * 2,
                separator: Some(Separator {
                    color: rule,
                    inset: row.inset + MARGIN + BORDER,
                    end_inset: HEADING_END_INSET + MARGIN + BORDER,
                    offset: TITLE_RULE.cast_signed(),
                }),
                ..line
            };
            lines("", body_style, gap, gap);
            lines(body, body_style, line, line);
        }
        (Some(title), None) => lines(title, title_style, opening(line), line),
        (None, body) => lines(body.unwrap_or_default(), body_style, opening(line), line),
    }
    if let Some(end) = parts.last_mut() {
        let above = end.layout.before;
        end.layout.guides = guides(row, above, u16::MAX);
    }
    parts
}

#[cfg(test)]
mod tests;
