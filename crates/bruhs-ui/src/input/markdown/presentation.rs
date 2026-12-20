mod syntax;
use super::Projection;
use crate::text::Prose;
use peel::edit::{Display, Header, Indent, Layout, Span};
use peel::TextStyle;

/// Build editable runs from the same projection used by the drawn composer.
pub fn editor_spans(source: &str, body: TextStyle, accent: TextStyle, fonts: Prose) -> Layout {
    if !source.contains(['[', '*', '_', '~', '`', '-', '+', '>', '#', '.', ')']) {
        return Layout::default();
    }
    let map = Projection::new(source, None);
    let digit = f32::from(body.size) * 0.62;
    let mut indents: Vec<_> = map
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
    let mut headers = Vec::new();
    if map.fences.is_empty() {
        return Layout {
            spans,
            indents,
            headers,
        };
    }
    let color = |peel::Rgb(r, g, b)| bruhs_models::theme::color::Rgb::from_rgba8([r, g, b, 255]);
    let panel = peel::Rgb::from_hex(fonts.palette.surface[2]);
    let background = body.foreground.map_or(panel, |ink| {
        if color(ink).contrast(color(panel)) >= 4.5 {
            panel
        } else {
            peel::Rgb::from_hex(color(ink).readable_ink().to_hex())
        }
    });
    let inline = map.fences.len() <= super::super::code_fence::MAX_INLINE_HEADERS;
    if let Some(layout) = fonts.layout {
        let mut code = layout.code;
        if inline && background != panel {
            code.syntax = code.syntax.map(|ink| {
                peel::Rgb::from_hex(color(ink).contrasting(color(background), 4.5).to_hex())
            });
        }
        syntax::append(&mut spans, source, &map.fences, body, code);
    }
    if inline {
        for fence in map.fences {
            let tag = &source[fence.tag.clone()];
            let accessible = crate::controls::LanguagePicker::label(tag);
            let label = super::super::language::language(tag).map_or(tag, |lang| lang.label);
            headers.push(Header {
                start: fence.header.start,
                body: fence.body.clone(),
                accessible: format!("Code language: {accessible}"),
                label: label.into(),
                background,
                text: TextStyle {
                    size: body.size.saturating_sub(2).max(12),
                    foreground: body.foreground.map(|ink| {
                        let muted = crate::controls::overlay(background, ink, 76);
                        if background == panel && color(muted).contrast(color(background)) >= 4.5 {
                            muted
                        } else {
                            ink
                        }
                    }),
                    ..body
                },
            });
            for range in [fence.header, fence.closing] {
                let length = source[range.clone()].trim_end_matches(['\r', '\n']).len();
                if length != 0 {
                    spans.push(Span {
                        range: range.start..range.start + length,
                        style: body,
                        display: Display::Hidden,
                    });
                }
            }
            let mut start = fence.body.start;
            for line in source[fence.body].split_inclusive('\n') {
                let inset = f64::from(digit * 2.);
                indents.push(Indent {
                    start,
                    body: start,
                    first_line: inset,
                    continuation: inset,
                });
                start += line.len();
            }
        }
        indents.sort_unstable_by_key(|i| i.start);
    }
    spans.sort_unstable_by_key(|s| s.range.start);
    Layout {
        spans,
        indents,
        headers,
    }
}
