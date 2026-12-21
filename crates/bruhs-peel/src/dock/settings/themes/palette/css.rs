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
                    send(Event::Css(s))
                })
                .control_style(appearance::field_style(
                    true,
                    Some(appearance::theme().window),
                ))
                .on_command(command)
                .height(156),
            );
            fields.push(view::note("theme-css-help",if self.file.css.is_empty(){
                "Example  [data-slot=sidebar] { background: #203330; }"
            }else{
                "Theme colors preview live. Images stay in the CSS. Press Escape to leave the editor."
            }));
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
