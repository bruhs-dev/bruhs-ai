use super::{field, lines, Frame, Part};
use crate::appearance;
use bruhs_models::logic::{
    diff::{lcs_diff, stats, DiffLine, LineKind},
    transcript::{ToolCall, TOOL_OUTPUT_MAX_CHARS},
};
use peel::{Paragraph, Rgb, TextStyle};
use std::borrow::Cow;

pub(super) const HANG: u16 = 20;
const SIGN: u16 = 5;
const ROW_PADDING: u16 = 2;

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

    pub(super) fn parts<'a>(&'a self, call: &'a ToolCall, frame: &Frame) -> Vec<Part<'a>> {
        let ink = |rgb| TextStyle {
            foreground: Some(rgb),
            ..frame.body
        };
        let added = ink(appearance::fruit(0x7fcc6e, 0x245521));
        let removed = ink(appearance::danger_text());
        let context = ink(Rgb::from_hex(frame.palette.text[4]));
        let mut rows = Vec::new();
        let mut room = TOOL_OUTPUT_MAX_CHARS;
        for (at, line) in self.lines.iter().enumerate() {
            let (sign, style) = match line.kind {
                LineKind::Add => ("+ ", added),
                LineKind::Remove => ("- ", removed),
                LineKind::Context => ("  ", context),
            };
            if room == 0 {
                let left = self.lines.len() - at;
                let plural = if left == 1 { "" } else { "s" };
                rows.push((
                    "  ",
                    Cow::Owned(format!("... ({left} more line{plural})")),
                    context,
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
            rows.push((sign, text, style));
        }
        let row = Paragraph {
            first_line_inset: Some(frame.edge + SIGN),
            before: ROW_PADDING,
            after: ROW_PADDING,
            ..frame.line
        };
        let mut parts = match field(&call.input, "file_path").filter(|path| !path.is_empty()) {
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
                parts.push(Part::new("", frame.body, frame.divider()));
                parts
            }
            None => Vec::new(),
        };
        let titled = !parts.is_empty();
        parts.extend(
            rows.into_iter()
                .enumerate()
                .map(|(at, (sign, text, style))| Part {
                    runs: vec![(sign.into(), style), (text, style)],
                    layout: if at > 0 || titled {
                        row
                    } else {
                        frame.opening(row)
                    },
                }),
        );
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
        let green = appearance::fruit(bruhs_ui::tokens::PANDAN_400_DARK, 0x286924);
        [
            count('+', total.additions, green),
            count('-', total.deletions, appearance::danger_menu()),
        ]
        .into_iter()
        .flatten()
        .enumerate()
        .flat_map(|(at, (text, style))| {
            let gap = if at == 0 { "  " } else { " " };
            [(gap.into(), frame.path), (text.into(), style)]
        })
        .collect()
    }
}

fn sides(input: &serde_json::Value) -> Option<(&str, &str)> {
    Some((field(input, "old_string")?, field(input, "new_string")?))
}
