use super::{OpenFile, Panel};
use crate::{appearance, Action};
use peel::{button, column, document, label, row, ControlStyle, TextStyle, View};

impl Panel {
    pub(in crate::panel) fn file_reader(&self) -> View<Action> {
        use crate::panel::Event;
        let current = self.file.as_ref().expect("open file");
        let name = current.label();
        let title = current.lines().map_or_else(
            || name.rsplit('/').next().unwrap_or(name).to_owned(),
            |(first, last)| format!("{name}:{first}–{last}"),
        );
        let width = self.width.saturating_sub(25);
        let narrow = self.width < 320;
        let ink = appearance::prose().palette;
        let mut body = Vec::new();
        let name_style = TextStyle {
            size: 12,
            foreground: Some(peel::Rgb::from_hex(ink.text[0])),
            ..appearance::small_label()
        };
        let max_width = width.saturating_sub(28);
        let rows = if narrow {
            lines(&title, name_style, max_width, 3)
        } else {
            1
        };
        let path = label("panel-path", &title)
            .control_style(ControlStyle {
                text: name_style,
                wrap_label: rows > 1,
                truncate_tail: rows == 1,
                accessibility_label: Some(if current.lines().is_some() {
                    title.clone()
                } else {
                    name.to_owned()
                }),
                ..Default::default()
            })
            .height(18 * rows + 4);
        let refresh = button("panel-refresh", "Refresh", Action::Panel(Event::Reload))
            .icon(appearance::icon(crate::icons::REFRESH, "").bytes)
            .width(24)
            .height(24)
            .accessibility("Refresh file");
        body.push(
            row([path, refresh])
                .center_items()
                .gap(4)
                .height(18 * rows + 14)
                .padding_xy(12, 0),
        );
        body.push(
            peel::spacer()
                .height(1)
                .background(peel::Rgb::from_hex(ink.surface[2])),
        );
        let muted = TextStyle {
            size: 12,
            ..appearance::small_label()
        };
        let notice_height =
            |value: &str| 18 * lines(value, muted, width.saturating_sub(8), 12) + 20;
        let note = |key, value: &str| {
            let height = notice_height(value);
            column([label(key, value)
                .control_style(ControlStyle {
                    text: muted,
                    wrap_label: true,
                    line_height: Some(18.),
                    ..Default::default()
                })
                .height(height - 16)])
            .height(height)
            .padding_xy(16, 8)
        };
        if self.busy {
            body.push(note("panel-loading", "Opening…"));
        } else if let Some(error) = &self.error {
            body.push(note("panel-error", error));
        } else {
            if let Some(image) = &self.image {
                body.push(image.view(self));
            } else if let Some(text) = &self.document {
                let file_path = self.path_only;
                let name = if file_path {
                    format!("File path for {title}")
                } else {
                    format!("Open file {title}")
                };
                let horizontal =
                    !file_path && appearance::Desktop::current().wrap_code == Some(false);
                let mut content =
                    document("panel-content", name, text.clone()).control_style(ControlStyle {
                        search_match: self.file_match.clone(),
                        horizontal_scroll: horizontal,
                        fill: Some(appearance::theme().window),
                        text_padding: Some((11, 16)),
                        ..Default::default()
                    });
                if !self.note.is_empty() {
                    let notice = note("panel-note", &self.note);
                    if horizontal || current.lines().is_some() {
                        body.push(notice);
                    } else {
                        content = content.scroll_footer(notice, notice_height(&self.note));
                    }
                }
                body.push(content);
            }
        }
        column(body).gap(0)
    }
}

fn lines(text: &str, style: TextStyle, width: u16, limit: u16) -> u16 {
    let available = f64::from(width.saturating_sub(6).max(1));
    let n = style
        .wrapped_lines(text, available, usize::from(limit))
        .unwrap_or_else(|| usize::from(appearance::wrapped_lines(text, available, 8.)));
    u16::try_from(n).unwrap_or(limit).clamp(1, limit)
}

impl Panel {
    pub(in crate::panel) fn file_path(&mut self, path: &str) {
        self.path_only = true;
        self.reading = None;
        let mut text = peel::TextBuffer::default();
        text.set_paragraph(Some(peel::Paragraph {
            line_height: 18,
            ..Default::default()
        }));
        text.push_styled(
            path,
            TextStyle {
                size: 12,
                ..appearance::small_label()
            },
        );
        self.document = Some(text.snapshot().start_at_top(true));
    }

    pub(in crate::panel) fn file_source(&mut self, body: &str, note: &str) {
        note.clone_into(&mut self.note);
        if let Some((first, last)) = self.file.as_ref().and_then(OpenFile::lines) {
            let (range, missing) = super::source_extent(body, first, last);
            self.file_match = range;
            if let Some(missing) = missing {
                self.note = format!("Lines {missing}–{last} are outside this preview. {note}")
                    .trim_end()
                    .into();
            }
        }
        let mut buffer = self.reading.get_or_insert_default().buffer();
        buffer.set_paragraph(Some(peel::Paragraph {
            line_height: 18,
            ..Default::default()
        }));
        buffer.push_styled(body, crate::panel::code_style());
        self.document = Some(buffer.snapshot().start_at_top(true));
    }
}

#[cfg(test)]
mod tests;
