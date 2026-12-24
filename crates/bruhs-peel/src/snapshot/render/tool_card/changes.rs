use super::{field, lines, Frame, Part, ABOVE_RULE, BORDER, HAIRLINE, PADDING, TITLE_RULE};
use crate::appearance;
use bruhs_models::logic::{
    diff::{lcs_diff, stats, DiffLine, LineKind},
    transcript::{ToolCall, TOOL_OUTPUT_MAX_CHARS},
};
use peel::{LineFill, Paragraph, Rgb, TextStyle, Trailing};
use std::borrow::Cow;

const HANG: u16 = 20;
const SIGN: u16 = 5;
const COUNTS_GAP: u16 = 4;
const ROW_PADDING: u8 = 2;
const ROW_EDGE: u8 = ROW_PADDING + HAIRLINE;
pub(super) const BELOW: u16 = ROW_EDGE as u16;
const TINT: u8 = 10;
const HEADER_TINT: u8 = 50;

pub(in crate::snapshot::render) struct Changes {
    lines: Vec<DiffLine>,
}

impl Changes {
    pub(super) fn of(call: &ToolCall) -> Option<Self> {
        let edits = match call.tool.as_str() {
            "Write" => vec![("", field(&call.input, "content")?)],
            "Edit" | "MultiEdit" => match call.input.get("edits").and_then(|v| v.as_array()) {
                Some(edits) => edits.iter().map(sides).collect::<Option<_>>()?,
                None => vec![sides(&call.input)?],
            },
            _ => return None,
        };
        let lines: Vec<_> = edits
            .into_iter()
            .flat_map(|(old, new)| lcs_diff(old, new))
            .collect();
        (!lines.is_empty()).then_some(Self { lines })
    }

    pub(super) fn parts<'a>(&'a self, call: &'a ToolCall, frame: Frame) -> Vec<Part<'a>> {
        let path = field(&call.input, "file_path").filter(|path| !path.is_empty());
        let above = if path.is_some() {
            PADDING.into()
        } else {
            BELOW
        };
        let frame = &frame.hanging(HANG, above, BELOW);
        let ink = |rgb| TextStyle {
            foreground: Some(rgb),
            ..frame.body
        };
        let added = ink(appearance::fruit(0x7fcc6e, 0x245521));
        let removed = ink(appearance::danger_text());
        let context = ink(Rgb::from_hex(frame.palette.text[4]));
        let card = Rgb::from_hex(frame.palette.surface[0]);
        let tint = |rgb| Some(appearance::overlay(card, rgb, TINT));
        let (added_row, removed_row) = (tint(added_mark()), tint(appearance::danger_menu()));
        let header =
            appearance::overlay(card, Rgb::from_hex(frame.palette.surface[1]), HEADER_TINT);
        let mut rows = Vec::new();
        let mut room = TOOL_OUTPUT_MAX_CHARS;
        for (at, line) in self.lines.iter().enumerate() {
            let (sign, style, fill) = match line.kind {
                LineKind::Add => ("+ ", added, added_row),
                LineKind::Remove => ("- ", removed, removed_row),
                LineKind::Context => ("  ", context, None),
            };
            if room == 0 {
                let left = self.lines.len() - at;
                let plural = if left == 1 { "" } else { "s" };
                rows.push((
                    "  ",
                    Cow::Owned(format!("... ({left} more line{plural})")),
                    context,
                    None,
                ));
                break;
            }
            let length = line.text.chars().count();
            let text = if length > room {
                Cow::Owned(line.text.chars().take(room).chain(['…']).collect())
            } else {
                Cow::Borrowed(line.text.as_str())
            };
            room = room.saturating_sub(length + 1);
            rows.push((sign, text, style, fill));
        }
        let row = Paragraph {
            first_line_inset: Some(frame.edge + SIGN),
            before: ROW_PADDING.into(),
            after: ROW_PADDING.into(),
            ..frame.line
        };
        let mut parts = match path {
            Some(path) => {
                let mut parts = lines(
                    path,
                    frame.path,
                    frame.opening(frame.raised()),
                    frame.raised(),
                );
                parts
                    .last_mut()
                    .expect("path")
                    .runs
                    .extend(self.counts(frame));
                for part in &mut parts {
                    part.layout.trailing = Some(Trailing {
                        end: frame.line.end_inset,
                        gap: Some(COUNTS_GAP),
                    });
                    part.layout.fill = Some(LineFill {
                        color: header,
                        above: PADDING,
                        below: ABOVE_RULE,
                    });
                }
                parts.push(Part::new(
                    "",
                    frame.body,
                    frame.divider(TITLE_RULE + BORDER),
                ));
                parts
            }
            None => Vec::new(),
        };
        let titled = !parts.is_empty();
        let last = rows.len().saturating_sub(1);
        let reach = |edge| if edge { ROW_EDGE } else { ROW_PADDING };
        for (at, (sign, text, style, fill)) in rows.into_iter().enumerate() {
            let layout = Paragraph {
                fill: fill.map(|color| LineFill {
                    color,
                    above: reach(at == 0 && !titled),
                    below: reach(at == last),
                }),
                ..row
            };
            parts.push(Part {
                runs: vec![(sign.into(), style), (text, style)],
                layout: if at > 0 || titled {
                    layout
                } else {
                    frame.opening(layout)
                },
            });
        }
        parts
    }

    fn counts(&self, frame: &Frame) -> Vec<(Cow<'static, str>, TextStyle)> {
        let total = stats(&self.lines);
        let count = |sign, count, rgb| {
            (count > 0).then(|| {
                (
                    format!("{sign}{count}"),
                    TextStyle {
                        foreground: Some(rgb),
                        ..frame.body
                    },
                )
            })
        };
        [
            count('+', total.additions, added_mark()),
            count('-', total.deletions, appearance::danger_menu()),
        ]
        .into_iter()
        .flatten()
        .enumerate()
        .flat_map(|(at, (text, style))| {
            let gap = if at == 0 { "\t" } else { " " };
            [(gap.into(), frame.path), (text.into(), style)]
        })
        .collect()
    }
}

fn added_mark() -> Rgb {
    appearance::fruit(bruhs_ui::tokens::PANDAN_400_DARK, 0x286924)
}

fn sides(input: &serde_json::Value) -> Option<(&str, &str)> {
    Some((field(input, "old_string")?, field(input, "new_string")?))
}
