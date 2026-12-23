use super::*;
use peel::View;

fn cell(item: &Item, theme: peel::Theme) -> View<()> {
    column([
        label("board-file-action", item.label.as_ref()).control_style(ControlStyle {
            centered: true,
            text: peel::TextStyle {
                foreground: theme.body.foreground,
                ..appearance::small_action()
            },
            ..Default::default()
        }),
    ])
    .padding_xy(10, 5)
}

pub(super) fn actions(rows: Rows) -> Rows {
    let theme = appearance::theme();
    let border = appearance::overlay(
        theme.window,
        theme.body.foreground.unwrap_or(theme.surface),
        16,
    );
    rows.with_cells(28, cell)
        .with_full_width_cells()
        .with_headers(|_| 1)
        .with_cards(peel::CardStyle {
            fill: theme.window,
            ring: border,
            divider: border,
            radius: 8,
            max_width: 0,
            margin: 0,
        })
        .with_selection(peel::SelectionStyle {
            fill: theme.selection,
            radius: 8,
        })
}

impl Prompt {
    pub(in crate::dock::boards) fn is_files(&self) -> bool {
        matches!(
            self.mode,
            Mode::Commands {
                scope: Scope::Files,
                ..
            }
        )
    }

    pub(in crate::dock::boards) fn files_panel(
        &self,
        width: f64,
        available: f64,
    ) -> (View<Action>, u16) {
        let Mode::Commands { rows, .. } = &self.mode else {
            unreachable!()
        };
        let theme = appearance::theme();
        let dense = available < 325.;
        let count = u16::try_from(rows.items().len()).expect("file actions");
        let height = ((if dense { 112 } else { 129 }) + 28 * count.max(1))
            .min(available.to_u16_saturating());
        let title = heading("board-dialog-title", "Board files")
            .height(if dense { 20 } else { 21 })
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    size: 14,
                    font: appearance::medium(),
                    ..theme.body
                },
                ..Default::default()
            });
        let dismiss = change(Change::Cancel);
        let style = appearance::outline(&theme, theme.surface);
        let border = style.border.unwrap_or(theme.surface);
        let mut search = input(SEARCH, "", &self.value, |v| change(Change::Query(v)))
            .control_style(ControlStyle {
                accessibility_label: Some("Search commands".into()),
                border: None,
                fill: Some(theme.surface),
                text_padding: Some((10, 6)),
                radius: 7,
                ..style
            })
            .on_cancel(dismiss.clone())
            .fill_height();
        let results = if count == 0 {
            label("board-command-empty", "No matching commands").fill_height()
        } else {
            search = search.navigates(LIST);
            list_box(LIST, "Board files", rows.clone(), |id| {
                change(Change::Pick(id))
            })
            .without_default_selection()
            .wrap_navigation()
        };
        let search = column([search])
            .padding(1)
            .corner_radius(8)
            .background(border)
            .focus_background(peel::Rgb::from_hex(appearance::prose().palette.accent[4]))
            .height(if dense { 30 } else { 32 });
        let cancel = appearance::controls()
            .small_button(
                "board-dialog-cancel",
                "Cancel",
                None,
                dismiss,
                bruhs_ui::controls::ButtonStyle::Outline,
                theme.window,
            )
            .width((width - 24.).to_u16_saturating());
        let panel = column([title, search, results, cancel])
            .gap(if dense { 6 } else { 8 })
            .padding_xy(12, if dense { 8 } else { 12 })
            .height(height)
            .background(theme.window);
        (panel, height)
    }
}
