use super::*;

impl Board {
    pub(in crate::dock) fn mode_open(&self) -> bool {
        self.mode_menu.is_some()
    }

    pub(super) fn mode_trigger(&self) -> View<Action> {
        let title = self.mode().label();
        button("task-mode-menu", title, edit(Edit::OpenMode))
            .expanded(self.mode_menu.is_some())
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: appearance::theme().heading.foreground,
                    ..appearance::small_action()
                },
                accessory: Some((appearance::icon(icons::CHEVRON_DOWN, "").bytes, 12)),
                text_padding: Some((6, 0)),
                accessibility_label: Some(format!("Task view, {title}")),
                tab_moves_focus: true,
                #[cfg(target_os = "macos")]
                return_activates: true,
                ..Default::default()
            })
            .width(72)
            .height(28)
    }

    pub(super) fn mode_dialog(
        &self,
        revision: u64,
        anchor: Option<Rect>,
        bounds: Rect,
    ) -> Dialog<Action> {
        let modes = [TaskViewMode::List, TaskViewMode::Board];
        let theme = appearance::theme();
        let rows = Rows::new(modes.map(|mode| {
            let item = Item::new(
                2 * revision + u64::from(mode == TaskViewMode::Board),
                mode.label(),
            );
            if mode == self.mode() {
                item.detail("selected")
            } else {
                item
            }
        }))
        .expect("distinct task modes")
        .with_cells(30, mode_cell)
        .with_full_width_cells()
        .with_selection(peel::SelectionStyle {
            fill: theme.selection,
            radius: 6,
        });
        let options = list_box("task-mode-options", "Task view", rows, |id| {
            edit(Edit::ChooseMode(
                id / 2,
                Some(if id.is_multiple_of(2) {
                    TaskViewMode::List
                } else {
                    TaskViewMode::Board
                }),
            ))
        })
        .without_default_selection();
        let mut anchor = anchor.unwrap_or(Rect {
            x: bounds.x + bounds.width / 2. + 80.,
            y: bounds.y + 40.,
            ..Default::default()
        });
        anchor.x += anchor.width - 160.;
        Dialog {
            bounds: anchor.popover_below(bounds, (160., 74.), 4., 8.),
            body: column([column([options])
                .padding(4)
                .background(theme.surface)
                .corner_radius(10)])
            .padding(1)
            .background(appearance::pane_border(theme.surface))
            .corner_radius(11),
            dismiss: edit(Edit::ChooseMode(revision, None)),
        }
    }
}

fn mode_cell(item: &Item, theme: peel::Theme) -> View<()> {
    let selected = item.detail.is_some();
    let text = peel::TextStyle {
        foreground: theme.heading.foreground,
        ..appearance::small_action()
    };
    let caption = label("task-mode-choice", item.label.as_ref()).control_style(ControlStyle {
        text,
        ..Default::default()
    });
    let option = row([
        caption,
        label("task-mode-check", if selected { "✓" } else { "" })
            .width(16)
            .control_style(ControlStyle {
                text,
                ..Default::default()
            }),
    ])
    .padding_xy(10, 6);
    if selected {
        option.background(theme.selection).corner_radius(6)
    } else {
        option
    }
}
