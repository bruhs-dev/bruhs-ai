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
    pub(crate) fn sidebar_toggle(&self) -> View<Action> {
        let name = if self.visible {
            "Hide sidebar"
        } else {
            "Show sidebar"
        };
        let toggle = button("toggle", name, Action::ToggleSidebar)
            .width(122)
            .icon(appearance::icon(icons::PANEL_LEFT, "").bytes);
        if !cfg!(target_os = "macos") {
            return toggle;
        }
        toggle.control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(Rgb::from_hex(appearance::prose().palette.text[3])),
                ..appearance::theme().body
            },
            ..ControlStyle::default()
        })
    }

    pub(crate) fn header_crumbs(&self, current: &Thread, pane_width: f64) -> Vec<View<Action>> {
        let project = self.project_crumb(current, pane_width);
        let slash = label("crumb-slash", "/")
            .width(match Self::project_icon_only(pane_width) {
                true => 10,
                false if cfg!(target_os = "macos") => 12,
                false => 8,
            })
            .height(16)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(Rgb::from_hex(appearance::prose().palette.text[5])),
                    ..appearance::theme().body
                },
                ..ControlStyle::default()
            });
        let title = self.header_title(current);
        if !cfg!(target_os = "macos") {
            return vec![project, slash, title];
        }
        let (before, after) = if Self::project_icon_only(pane_width) {
            (0, 5)
        } else {
            (5, 5)
        };
        let crumbs = [
            project,
            spacer().width(before),
            slash,
            spacer().width(after),
            title,
        ];
        vec![row(crumbs).gap(0).center_items()]
    }

    pub(crate) fn header_title(&self, current: &Thread) -> View<Action> {
        if let Some((_, value)) = self.rename.as_ref().filter(|_| self.rename_in_header) {
            return title_field(value);
        }
        let title = label("title", &current.title).height(15);
        let title = if cfg!(target_os = "macos") {
            title
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[0])),
                        ..appearance::theme().body
                    },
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
