use super::Projection;
use crate::text::Prose;
use peel::edit::{Display, Indent, Layout, Span};
use peel::TextStyle;

/// Build editable runs from the same projection used by the drawn composer.
/// The source host keeps literal fences until it can mount per-block headers.
pub fn editor_spans(source: &str, body: TextStyle, accent: TextStyle, fonts: Prose) -> Layout {
    if !source.contains(['[', '*', '_', '~', '`', '-', '+', '>', '#', '.', ')']) {
        return Layout::default();
    }
    let map = Projection::new(source, None);
    let digit = f32::from(body.size) * 0.62;
    let indents = map
        .list_lines
        .iter()
        .map(|line| {
            let shown = &map.text[map.to_display(line.start)..map.to_display(line.body)];
            let width = line.width(16., digit);
            let columns = u16::try_from(shown.chars().count()).unwrap_or(u16::MAX);
            Indent {
                start: line.start,
                body: line.body,
                first_line: f64::from((width - digit * f32::from(columns)).max(0.)),
                continuation: f64::from(width),
            }
        })
        .collect();
    let mut delimiters: Vec<_> = map
        .marks
        .iter()
        .flat_map(|mark| {
            [
                (mark.outer.start..mark.inner.start, &mark.outer),
                (mark.inner.end..mark.outer.end, &mark.outer),
            ]
        })
        .collect();
    delimiters.sort_unstable_by_key(|(r, _)| r.start);
    let mut spans = Vec::new();
    for part in map.parts {
        let range = part.source;
        let face = part.face;
        if range.is_empty() || face.block {
            continue;
        }
        let mut style = TextStyle {
            font: match (face.bold, face.italic) {
                (true, true) => fonts.strong_emphasis,
                (true, false) => fonts.strong,
                (false, true) => fonts.emphasis,
                _ if face.code => fonts.code,
                _ => body.font,
            },
            foreground: if face.muted {
                accent.foreground
            } else {
                body.foreground
            },
            background: if face.code {
                accent.background
            } else {
                body.background
            },
            strikethrough: face.strike,
            ..body
        };
        let drawn = &map.text[part.drawn];
        let display = if drawn.is_empty() {
            let i = delimiters.partition_point(|(r, _)| r.start <= range.start);
            if let Some((_, outer)) = i
                .checked_sub(1)
                .and_then(|i| delimiters.get(i))
                .filter(|(r, _)| r.end >= range.end)
            {
                style.foreground = accent.foreground;
                Display::Delimiter((*outer).clone())
            } else if map
                .tasks
                .binary_search_by_key(&range.end, |task| task.start)
                .is_ok()
            {
                Display::Hidden
            } else {
                continue;
            }
        } else if part.replaced && matches!(drawn, "☐" | "☑") && range.len() == 3 {
            let start = range.start;
            spans.push(Span {
                range: start..start + 1,
                style,
                display: Display::Hidden,
            });
            spans.push(Span {
                range: start + 1..start + 2,
                style,
                display: Display::Symbol(if drawn == "☐" { '☐' } else { '☑' }),
            });
            spans.push(Span {
                range: start + 2..range.end,
                style,
                display: Display::Hidden,
            });
            continue;
        } else if part.replaced && range.len() == 1 && drawn.chars().count() == 1 {
            Display::Symbol(drawn.chars().next().expect("single marker"))
        } else if style != body {
            Display::Text
        } else {
            continue;
        };
        spans.push(Span {
            range,
            style,
            display,
        });
    }
    Layout { spans, indents }
}
