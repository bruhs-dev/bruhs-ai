use super::*;
use peel::edit::{Command, TextEdit};
use std::ops::Range;

fn command(text: &str, selection: Range<usize>, key: Command) -> Option<TextEdit> {
    let (range, text, after) = match key {
        Command::Tab | Command::ShiftTab => {
            bruhs_ui::stylesheet::indent_edit(text, selection, key == Command::ShiftTab)?
        }
        Command::Enter | Command::ShiftEnter if selection.is_empty() => {
            let line = text.get(..selection.start)?.rsplit('\n').next()?;
            let prefix = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
            let extra = if line.trim_end().ends_with('{') {
                "  "
            } else {
                ""
            };
            (selection, format!("\n{prefix}{extra}"), None)
        }
        _ => return None,
    };
    let end = range.start + text.len();
    Some(TextEdit {
        range,
        text,
        selection: after.unwrap_or(end..end),
    })
}

impl Draft {
    pub(super) fn stylesheet(&self, id: u64, fields: &mut Vec<View<Action>>) {
        let icon = if self.css_open {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        };
        fields.push(
            button("theme-css-toggle", "Custom CSS", send(Event::CssToggle))
                .expanded(self.css_open)
                .control_style(ControlStyle {
                    leading: true,
                    svg: Some(appearance::icon(icon, "").bytes),
                    text: appearance::theme().body,
                    svg_size: Some(13),
                    svg_spacing: 6,
                    text_padding: Some((4, 0)),
                    ..Default::default()
                })
                .height(32),
        );
        if self.css_open {
            fields.push(
                peel::editor("theme-css", "Custom CSS", id, &self.file.css, |s| {
                    send(Event::Css(s, None))
                })
                .control_style(appearance::field_style(
                    true,
                    Some(appearance::theme().window),
                ))
                .on_edit_selection(
                    |_| true,
                    |s, range| send(Event::Css(s, range.map(|r| r.start))),
                )
                .on_cursor(|at| send(Event::CssCursor(at)))
                .on_command(command)
                .height(156),
            );
            let text = &self.file.css;
            let prefix = text.get(..self.css_at).unwrap_or(text);
            let line = prefix.bytes().filter(|b| *b == b'\n').count() + 1;
            let col = prefix
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .encode_utf16()
                .count()
                + 1;
            let mut status = vec![
                label("theme-css-position", format!("Ln {line}, Col {col}"))
                    .height(26)
                    .control_style(ControlStyle {
                        text: appearance::theme().secondary,
                        accessibility_label: Some(format!("Line {line}, column {col}")),
                        ..Default::default()
                    }),
                label("theme-css-hint", "Esc to leave")
                    .height(26)
                    .width(104)
                    .control_style(ControlStyle {
                        text: appearance::theme().secondary,
                        ..Default::default()
                    }),
            ];
            if !text.is_empty() {
                status.push(
                    button("theme-css-clear", "Clear", send(Event::ClearCss))
                        .width(72)
                        .height(28)
                        .control_style(ControlStyle {
                            accessibility_label: Some("Clear CSS".into()),
                            ..Default::default()
                        }),
                );
            }
            fields.push(row(status).gap(6).height(30).center_items());
            fields.push(view::note(
                "theme-css-help",
                if text.is_empty() {
                    "Example  [data-slot=sidebar] { background: #203330; }"
                } else {
                    "Theme colors preview live. Images stay in the CSS."
                },
            ));
        }
    }
}

impl crate::dock::Dock {
    pub(crate) fn theme_css_escape(&self, focus: Key) -> Option<Action> {
        (focus=="theme-css" && matches!(self.overlay,Overlay::Settings(_))
          && matches!(self.settings.palette.as_ref().map(|e|&e.page),Some(Page::Draft(d)) if d.css_open && d.picker.is_none() && d.import.is_none()))
            .then(||send(Event::CssEscape))
    }
}
