use super::*;
use crate::appearance;
use bruhs_ui::{
    controls::ButtonStyle::{Ghost, Outline, Primary},
    icons,
};
use peel::{column, heading, label, list_box, row, spacer, ControlStyle};

fn icon(key: Key, name: &str, svg: &'static str, action: Action) -> View<Action> {
    appearance::controls().small_icon(
        key,
        name,
        appearance::icon(svg, "").bytes,
        action,
        Ghost,
        appearance::theme().window,
    )
}

pub(super) fn card(item: &Item, theme: peel::Theme) -> View<()> {
    let title = label("board-name", item.label.as_ref()).control_style(ControlStyle {
        centered: true,
        text: peel::TextStyle {
            foreground: theme.body.foreground,
            ..appearance::small_action()
        },
        ..Default::default()
    });
    let line = appearance::overlay(
        theme.window,
        theme.body.foreground.unwrap_or(theme.surface),
        16,
    );
    let fill = column([title])
        .padding_xy(10, 5)
        .background(theme.window)
        .corner_radius(7);
    column([
        spacer().height(3),
        column([fill]).padding(1).background(line).corner_radius(8),
        spacer().height(3),
    ])
    .padding_xy(2, 0)
    .gap(0)
}

fn project_name(boards: &Boards) -> &str {
    std::path::Path::new(&boards.project)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&boards.project)
}

pub(super) fn folder(boards: &Boards, compact: bool) -> View<Action> {
    let label = project_name(boards);
    let choose = edit(Command::Folder(folders::Change::Choose));
    let control = if compact {
        icon(
            folders::CHOOSE,
            &format!("Choose project folder · {label}"),
            icons::FOLDER,
            choose,
        )
        .width(28)
    } else {
        appearance::controls().small_button(
            folders::CHOOSE,
            label,
            Some(appearance::icon(icons::FOLDER, "").bytes),
            choose,
            Ghost,
            appearance::theme().window,
        )
    };
    control.enabled(boards.can_choose())
}

pub(super) fn files(compact: bool) -> View<Action> {
    if compact {
        icon("board-file", "File", icons::FILE, edit(Command::Files)).width(28)
    } else {
        appearance::controls()
            .small_button(
                "board-file",
                "File",
                Some(appearance::icon(icons::FILE, "").bytes),
                edit(Command::Files),
                Outline,
                appearance::theme().window,
            )
            .width(66)
    }
}

fn actions(compact: bool, canvas: bool) -> [View<Action>; 3] {
    let controls = appearance::controls();
    let surface = appearance::theme().window;
    let commands = if compact && canvas {
        controls
            .small_button(
                "board-tools",
                "Commands",
                None,
                edit(Command::Tools),
                Outline,
                surface,
            )
            .width(80)
    } else if compact {
        icon(
            "board-tools",
            "Commands",
            icons::COMMAND,
            edit(Command::Tools),
        )
        .width(28)
    } else {
        controls
            .small_button(
                "board-tools",
                "Commands",
                Some(appearance::icon(icons::COMMAND, "").bytes),
                edit(Command::Tools),
                Outline,
                surface,
            )
            .width(109)
    };
    let import = if compact {
        icon(
            "board-import",
            "Import",
            icons::DOWNLOAD,
            controls::run(Op::Import),
        )
        .width(28)
    } else {
        controls
            .small_button(
                "board-import",
                "Import",
                Some(appearance::icon(icons::DOWNLOAD, "").bytes),
                controls::run(Op::Import),
                Outline,
                surface,
            )
            .width(82)
    };
    let new = if compact && canvas {
        icon("board-new", "New board", icons::PLUS, edit(Command::New)).width(28)
    } else {
        controls
            .small_button(
                "board-new",
                "New board",
                Some(appearance::icon(icons::PLUS, "").bytes),
                edit(Command::New),
                Primary,
                surface,
            )
            .width(106)
    };
    [commands, import, new]
}

pub(super) fn canvas_bar(
    boards: &Boards,
    bounds: Rect,
    title: View<Action>,
    state: View<Action>,
    desktop: bool,
) -> View<Action> {
    let inset = boards.title_inset;
    let usable = bounds.width - f64::from(inset);
    let compact = usable < if desktop { 996. } else { 910. };
    let ready = !boards.busy && boards.can_replace();
    let back = if compact {
        icon(
            "board-back",
            "All boards",
            icons::ARROW_LEFT,
            edit(Command::Back),
        )
        .width(28)
    } else {
        appearance::controls()
            .small_button(
                "board-back",
                "All boards",
                Some(appearance::icon(icons::ARROW_LEFT, "").bytes),
                edit(Command::Back),
                Outline,
                appearance::theme().window,
            )
            .width(112)
    }
    .enabled(ready);
    let [tools, import, new] = actions(compact, !desktop);
    let projects = folder(boards, compact);
    let file = files(compact).enabled(!boards.busy);
    let tools = tools.enabled(!boards.busy);
    let import = import.enabled(ready);
    let new = new.enabled(ready);
    let chat = icon(
        "board-chat",
        "Chat",
        icons::MESSAGE_SQUARE,
        action(Event::Chat),
    )
    .width(26);
    let offset = spacer().width(inset);
    let state = state.height(18);
    let title = title.height(20).control_style(ControlStyle {
        text: peel::TextStyle {
            size: if compact && !desktop { 14 } else { 16 },
            ..appearance::theme().heading
        },
        truncate_tail: true,
        ..Default::default()
    });
    if desktop {
        let mut bar = vec![];
        if inset > 0 {
            bar.push(offset);
        }
        if boards.show_toggle && usable >= 720. {
            bar.push(
                icon(
                    "board-toggle",
                    "Toggle sidebar",
                    icons::PANEL_LEFT,
                    Action::ToggleSidebar,
                )
                .width(26),
            );
        }
        bar.push(chat);
        if !compact {
            let width = appearance::small_action_width(
                boards
                    .seat
                    .as_ref()
                    .map_or("", |seat| seat.input.editor.document().title.as_str()),
                16,
            )
            .clamp(96, 260);
            bar.push(title.width(width));
            bar.push(projects.width(120));
            bar.push(spacer());
        } else {
            bar.push(title);
            bar.push(projects);
        }
        bar.extend([back, file, tools, import, new]);
        return row(bar).gap(6).center_items().padding_xy(8, 8);
    }
    if bounds.width < 540. {
        let tools = tools.width(88);
        if usable < 270. {
            column([
                row([offset, chat, back, tools, file])
                    .gap(3)
                    .center_items()
                    .height(32),
                row([title, state, projects, import, new])
                    .center_items()
                    .gap(3)
                    .height(30),
            ])
            .gap(2)
            .padding_xy(6, 3)
        } else {
            column([
                row([offset, chat, back, file, tools, import, new])
                    .gap(4)
                    .center_items()
                    .height(32),
                row([title, state, projects])
                    .center_items()
                    .gap(4)
                    .height(30),
            ])
            .gap(2)
            .padding_xy(8, 3)
        }
    } else {
        row([
            offset,
            chat,
            title,
            if compact {
                projects
            } else {
                projects.width(120)
            },
            state,
            back,
            file,
            tools,
            import,
            new,
        ])
        .gap(if compact { 3 } else { 6 })
        .center_items()
        .padding_xy(10, 6)
    }
}

fn catalog_bar(boards: &Boards, width: f64) -> View<Action> {
    let project = !boards.project.is_empty();
    let inset = boards.title_inset;
    let usable = width - f64::from(inset);
    let small = usable < 480.;
    let compact = usable < 810.;
    let enabled = !boards.busy && boards.storage.is_some();
    let mut bar = vec![];
    if inset > 0 {
        bar.push(spacer().width(inset));
    }
    if boards.show_toggle {
        bar.push(
            icon(
                "board-toggle",
                "Toggle sidebar",
                icons::PANEL_LEFT,
                Action::ToggleSidebar,
            )
            .width(26),
        );
    }
    if cfg!(target_os = "macos") && !boards.show_rail && boards.library.is_some() {
        bar.push(
            icon(
                "board-library",
                "Library",
                icons::ARROW_LEFT,
                edit(Command::Library),
            )
            .width(26)
            .enabled(!boards.busy),
        );
    } else {
        bar.push(icon("board-chat", "Chat", icons::ARROW_LEFT, action(Event::Chat)).width(26));
    }
    bar.push(
        heading("board-title", "Whiteboards")
            .control_style(ControlStyle {
                text: appearance::theme().heading,
                ..Default::default()
            })
            .height(20)
            .width(110),
    );
    if project {
        if small {
            bar.push(spacer());
        }
        bar.push(folder(boards, small));
        bar.push(
            icon(
                "board-refresh",
                "Refresh",
                icons::REFRESH,
                edit(Command::Refresh),
            )
            .width(28)
            .enabled(enabled),
        );
    } else {
        bar.push(spacer());
    }
    let title = row(bar).height(32).gap(5).center_items();
    let actions = if project {
        let mermaid = icon(
            "board-import-mermaid",
            "Import Mermaid",
            icons::GIT_BRANCH,
            controls::run(Op::ImportMermaid),
        )
        .width(28);
        let [commands, import, new] = actions(compact, false);
        let actions = row([
            mermaid.enabled(enabled),
            commands.enabled(enabled),
            import.enabled(enabled),
            new.enabled(enabled),
        ])
        .gap(8)
        .height(32)
        .center_items();
        if small {
            column([title, actions]).gap(4).height(68)
        } else {
            row([title, actions.width(if compact { 214 } else { 349 })])
                .gap(8)
                .height(32)
        }
    } else {
        title
    };
    actions
        .padding_xy(12, 6)
        .height(if small && project { 80 } else { 44 })
}

pub(super) fn catalog(boards: &Boards, bounds: Rect) -> View<Action> {
    let theme = appearance::theme();
    let mut body = vec![catalog_bar(boards, bounds.width)];
    if !boards.notice.is_empty() {
        body.push(controls::caption("board-notice", &boards.notice).height(46));
    }
    let empty = if boards.storage.is_none() {
        Some(("Board storage is unavailable.", "", None))
    } else if boards.busy {
        Some(("Loading boards…", "", None))
    } else if boards.project.is_empty() {
        let pick = appearance::controls()
            .small_button(
                folders::CHOOSE,
                "Choose project folder",
                None,
                edit(Command::Folder(folders::Change::Choose)),
                Primary,
                theme.window,
            )
            .width(186)
            .enabled(boards.can_choose());
        Some((
            "No project folder",
            "Boards live in a project folder. Choose one to create and reopen its boards.",
            Some(pick),
        ))
    } else if boards.rows.items().is_empty() {
        let new = appearance::controls()
            .small_button(
                "board-empty-new",
                "New board",
                None,
                edit(Command::New),
                Primary,
                theme.window,
            )
            .width(90);
        Some(("No boards yet","Create one, or import a Mermaid diagram, a portable board, or a .tldr or .excalidraw file.",Some(new)))
    } else {
        None
    };
    if let Some((title, detail, cta)) = empty {
        let mut content = vec![
            spacer().height(if bounds.height > 390. { 72 } else { 12 }),
            label("board-status", title)
                .control_style(ControlStyle {
                    text: peel::TextStyle {
                        font: appearance::medium(),
                        size: 13,
                        ..theme.body
                    },
                    centered: true,
                    ..Default::default()
                })
                .height(22),
        ];
        if !detail.is_empty() {
            content.push(
                label("board-help", detail)
                    .control_style(ControlStyle {
                        text: peel::TextStyle {
                            size: 13,
                            ..theme.secondary
                        },
                        line_height: Some(19.),
                        centered: true,
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(if bounds.width < 350. { 90 } else { 60 }),
            );
        }
        content.extend(cta);
        content.push(spacer());
        body.push(
            column([column(content).width(362).center_items().gap(8)])
                .center_items()
                .padding_xy(12, 0),
        );
    } else {
        body.push(
            column([list_box(
                "board-list",
                "Project whiteboards",
                boards.rows.clone(),
                |id| edit(Command::Open(id)),
            )
            .wrap_navigation()])
            .padding_xy(14, 13),
        );
    }
    column(body).gap(0).background(theme.window)
}

impl Sidebar {
    pub(in crate::dock) fn board_sections(&self) -> View<Action> {
        let boards = self.dock.page == Page::Boards;
        let library = if self.dock.library.available() {
            ("board-library", "Library", edit(Command::Library), !boards)
        } else {
            ("board-side-chat", "Chat", action(Event::Chat), false)
        };
        let open = if boards && self.dock.boards.seat.is_some() {
            Command::Back
        } else {
            Command::Index
        };
        appearance::controls().segmented(
            "board-sections",
            appearance::sidebar(),
            [library, ("board-index", "Whiteboards", edit(open), boards)],
        )
    }
    fn boards_sidebar(&self) -> View<Action> {
        self.sidebar_with_controls(false, Some(column([self.board_sections(), spacer()])))
    }
    pub(crate) fn board_shell(&self, compact: bool, bounds: Rect) -> View<Action> {
        let wide = cfg!(target_os = "macos") && self.visible && !compact;
        if !wide {
            return self.dock.boards.view(bounds);
        }
        row([
            self.boards_sidebar(),
            self.dock.boards.view(board_bounds(bounds, wide)),
        ])
        .gap(0)
    }
    pub(crate) fn prepare_boards(&mut self, bounds: Rect) {
        let compact = bounds.width < bruhs_models::logic::layout::SM_BREAKPOINT;
        let wide = cfg!(target_os = "macos") && self.visible && !compact;
        self.dock.boards.show_toggle = !compact;
        self.dock.boards.show_rail = wide;
        self.dock.boards.title_inset = if wide { 0 } else { self.title_inset };
        self.dock.boards.prepare(board_bounds(bounds, wide));
    }
}
fn board_bounds(mut bounds: Rect, wide: bool) -> Rect {
    if wide {
        bounds.width = (bounds.width - f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)).max(0.);
    }
    bounds
}

pub(super) fn panel_bounds(bounds: Rect, wide: bool) -> Rect {
    let mut area = board_bounds(bounds, wide);
    area.x += bounds.width - area.width;
    let inset = if area.width < 540. { 70. } else { 44. };
    if area.height > inset + 220. {
        area.y += inset;
        area.height -= inset;
    }
    area
}
