use super::*;

const HEADER: &[Key] = &[
    "toggle",
    "back",
    "title",
    "role-chip",
    "details-toggle",
    "terminal-toggle",
    "panel-toggle",
    "previous",
    "next",
];
const RENAME_LABEL: &str = "Rename thread";
const PEN: u16 = 24;
const PEN_ICON: u16 = 16;
const FIELD_HEIGHT: u16 = 24;

impl Sidebar {
    pub(crate) fn header_crumbs(&self, current: &Thread, pane_width: f64) -> [View<Action>; 3] {
        [
            self.project_crumb(current, pane_width),
            label("crumb-slash", "/")
                .width(8)
                .height(16)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[5])),
                        ..appearance::theme().body
                    },
                    ..ControlStyle::default()
                }),
            self.header_title(current),
        ]
    }

    pub(crate) fn header_title(&self, current: &Thread) -> View<Action> {
        if let Some((_, value)) = self.rename.as_ref().filter(|_| self.rename_in_header) {
            return title_field(value);
        }
        let title = label("title", &current.title).height(15);
        let title = if cfg!(target_os = "macos") {
            title
                .control_style(ControlStyle {
                    text: appearance::theme().body,
                    truncate_tail: true,
                    ..ControlStyle::default()
                })
                .accessibility(format!("{}\nDouble click to rename", current.title))
        } else {
            title
        };
        let pen = button("rename-title", RENAME_LABEL, Action::RenameTitle)
            .width(if cfg!(target_os = "macos") { PEN } else { 112 })
            .height(PEN)
            .no_shrink()
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(Rgb::from_hex(appearance::prose().palette.text[4])),
                    ..appearance::theme().body
                },
                svg_size: Some(PEN_ICON),
                reveal_with: Some(HEADER),
                ..ControlStyle::default()
            })
            .icon(appearance::icon(icons::PEN_LINE, "").bytes);
        self.with_role_chip(current, title, pen)
    }

    pub(crate) fn start_title_rename(&mut self, cx: &mut Context<Action>) {
        if self.rename.is_some() || self.dock.page.away() {
            return;
        }
        let thread = &self.threads[&self.current];
        self.rename = Some((thread.key, thread.title.clone()));
        self.rename_in_header = true;
        cx.focus("title-rename");
    }

    pub(crate) fn title_double_clicked(&self, key: Key) -> Option<Action> {
        (key == "title" && self.rename.is_none()).then_some(Action::RenameTitle)
    }
}

fn title_field(value: &str) -> View<Action> {
    let colors = appearance::prose().palette;
    let window = appearance::theme().window;
    input("title-rename", "Thread title", value, Action::EditTitle)
        .on_cancel(Action::CancelRename)
        .on_submit(Action::CommitTitle {
            restore_focus: true,
        })
        .on_blur(Action::CommitTitle {
            restore_focus: false,
        })
        .height(FIELD_HEIGHT)
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(Rgb::from_hex(colors.text[0])),
                ..appearance::theme().body
            },
            fill: Some(window),
            border: Some(appearance::overlay(
                window,
                Rgb::from_hex(colors.accent[3]),
                40,
            )),
            radius: 4,
            text_padding: Some((3, 12)),
            ..ControlStyle::default()
        })
}
