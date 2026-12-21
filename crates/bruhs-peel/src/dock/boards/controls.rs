use super::*;
use crate::appearance;
use board::{BoardAction, BoardCommand, BoardTool};
use bruhs_ui::icons;
use peel::{
    button, column, drawing, heading, label, list_box, row, spacer, ControlStyle, Rect, View,
};

#[cfg(test)]
mod tests;

const GROUP: Key = "board-tool-group";

pub(super) fn run(action: BoardAction) -> Action {
    edit(Command::Run(BoardCommand::Action(action)))
}

fn chat(boards: &Boards) -> View<Action> {
    let back = button("board-chat", "Chat", action(Event::Chat))
        .control_style(ControlStyle {
            text: appearance::theme().body,
            svg: Some(appearance::icon(icons::ARROW_LEFT, "").bytes),
            svg_size: Some(14),
            svg_spacing: 6,
            ..Default::default()
        })
        .width(72);
    if boards.title_inset == 0 {
        back
    } else {
        row([spacer().width(boards.title_inset), back])
            .width(boards.title_inset + 72)
            .gap(0)
    }
}

pub(super) fn caption(key: Key, text: &str) -> View<Action> {
    label(key, text).control_style(ControlStyle {
        text: appearance::theme().secondary,
        wrap_label: true,
        ..Default::default()
    })
}

pub(super) fn view(boards: &Boards, bounds: Rect) -> View<Action> {
    if boards.blocked {
        return column([chat(boards),caption("board-notice","Return to the previous project and finish saving the board before switching projects.")]).gap(10).padding(12);
    }
    match &boards.seat {
        Some(seat) => canvas(boards, seat, bounds),
        None if cfg!(target_os = "macos") => shell::catalog(boards, bounds),
        None => catalog(boards, bounds),
    }
}

fn catalog(boards: &Boards, bounds: Rect) -> View<Action> {
    let theme = appearance::theme();
    let project = !boards.project.trim().is_empty();
    let ready = !boards.busy && project && boards.storage.is_some();
    let compact = bounds.width < 460.;
    let title = row([
        chat(boards),
        heading("board-title", "Whiteboards"),
        button("board-refresh", "Refresh", edit(Command::Refresh))
            .enabled(ready)
            .width(82),
    ])
    .height(36)
    .gap(6)
    .center_items();
    let new_board = button(
        "board-new",
        BoardAction::NewBoard.label(),
        edit(Command::New),
    )
    .enabled(ready)
    .background(theme.selection)
    .corner_radius(8)
    .control_style(ControlStyle {
        text: theme.body,
        svg: Some(appearance::icon(icons::PLUS, "").bytes),
        svg_size: Some(14),
        svg_spacing: 6,
        ..Default::default()
    });
    let import = button(
        "board-import",
        BoardAction::Import.label(),
        run(BoardAction::Import),
    )
    .enabled(ready);
    let mermaid = button(
        "board-import-mermaid",
        BoardAction::ImportMermaid.label(),
        run(BoardAction::ImportMermaid),
    )
    .enabled(ready);
    let mut content = vec![title];
    if project {
        content.push(caption("board-project", &boards.project).height(24));
    }
    if compact {
        content.push(row([new_board, import]).height(32).gap(6));
        content.push(mermaid);
    } else {
        content.push(row([new_board, import, mermaid]).height(32).gap(8));
    }
    if !boards.notice.is_empty() {
        content.push(
            label("board-notice", &boards.notice)
                .height(44)
                .control_style(ControlStyle {
                    text: theme.body,
                    wrap_label: true,
                    ..Default::default()
                }),
        );
    }
    let empty = if !project {
        Some("Choose a project in Chat to see its boards.")
    } else if boards.storage.is_none() {
        Some("Board storage is unavailable.")
    } else if boards.busy {
        Some("Loading boards…")
    } else if boards.rows.items().is_empty() {
        Some("No boards in this project yet.")
    } else {
        None
    };
    if let Some(message) = empty {
        content.push(
            column([
                spacer(),
                caption("board-status", message).height(48),
                spacer(),
            ])
            .gap(0)
            .center_items()
            .padding_xy(12, 0),
        );
    } else {
        content.push(
            list_box(
                "board-list",
                "Project whiteboards",
                boards.rows.clone(),
                |id| edit(Command::Open(id)),
            )
            .wrap_navigation(),
        );
    }
    column([column(content)
        .gap(if bounds.height < 400. { 4 } else { 10 })
        .padding(if compact { 8 } else { 16 })
        .width(920)])
    .center_items()
    .background(theme.window)
}

struct Layout {
    header: u16,
    footer: u16,
    columns: usize,
    toolbar: u16,
    context: u16,
    desktop: bool,
}

impl Layout {
    fn new(bounds: Rect) -> Self {
        let header = if bounds.width < 540. { 70 } else { 44 };
        let footer = if bounds.height < 340. { 32 } else { 44 };
        if cfg!(target_os = "macos") && bounds.width >= 600. && bounds.height >= 416. {
            return Self {
                header,
                footer: if bounds.width < 930. { 64 } else { 42 },
                columns: if bounds.width >= 834. { 10 } else { 7 },
                toolbar: 76,
                context: 36,
                desktop: true,
            };
        }
        let columns = if bounds.width >= 900. {
            10
        } else if bounds.width >= 460. {
            5
        } else if bounds.width >= 290. {
            3
        } else {
            2
        };
        let rows =
            u16::try_from(BoardTool::ALL.len().div_ceil(columns)).expect("board toolbar rows");
        let toolbar = rows * 34 + 4;
        let fits = bounds.height >= f64::from(header + footer + toolbar) + 144.;
        Self {
            header,
            footer,
            columns,
            desktop: false,
            toolbar: if fits { toolbar } else { 0 },
            context: if cfg!(target_os = "macos")
                && bounds.width >= 280.
                && bounds.height >= f64::from(header + footer + toolbar) + 180.
            {
                36
            } else {
                0
            },
        }
    }
}

pub(super) fn size(_boards: &Boards, bounds: Rect) -> (f64, f64) {
    let layout = Layout::new(bounds);
    (
        bounds.width.max(0.),
        (bounds.height
            - f64::from(layout.header + layout.footer + layout.toolbar + layout.context))
        .max(0.),
    )
}

fn canvas(boards: &Boards, seat: &Seat, bounds: Rect) -> View<Action> {
    let layout = Layout::new(bounds);
    let theme = appearance::theme();
    let editor = &seat.input.editor;
    let doc = editor.document();
    let dirty = seat.saved != doc.revision;
    let status = if seat.writer.is_none() {
        "Read only"
    } else if seat.saving {
        "Saving…"
    } else if dirty {
        "Unsaved"
    } else {
        "Saved"
    };
    let back = button("board-back", "All boards", edit(Command::Back))
        .enabled(!dirty && !seat.saving && !boards.busy);
    let tools = button("board-tools", "Commands", edit(Command::Tools))
        .background(theme.selection)
        .corner_radius(8);
    let title = heading("board-title", &doc.title);
    let state = caption("board-status", status).width(84);
    let header = if cfg!(target_os = "macos") {
        shell::canvas_bar(boards, bounds, title, state)
    } else if bounds.width < 540. {
        column([
            row([chat(boards), back, tools]).gap(4).height(32),
            row([title, state]).center_items().gap(6).height(30),
        ])
        .gap(2)
        .padding_xy(8, 3)
    } else {
        row([
            chat(boards),
            back.width(100),
            title,
            state,
            tools.width(106),
        ])
        .center_items()
        .gap(10)
        .padding_xy(12, 6)
    };
    let chrome = if layout.desktop {
        theme.window
    } else {
        theme.surface
    };
    let mut content = vec![header.height(layout.header).background(chrome)];
    if !layout.desktop && layout.toolbar > 0 {
        let tools = BoardTool::ALL.chunks(layout.columns).map(|tools| {
            row(tools
                .iter()
                .map(|&tool| tool_button(tool, seat, bounds.width >= 1120.))
                .chain((tools.len()..layout.columns).map(|_| spacer())))
            .gap(4)
            .height(30)
        });
        content.push(
            column([column(tools).gap(4).width(1150)])
                .center_items()
                .padding_xy(8, 4)
                .height(layout.toolbar)
                .background(theme.surface),
        );
    }
    if layout.context > 0 {
        let selected = Arc::new(Selection {
            board: doc.id.clone(),
            project: doc.project_path.clone(),
            revision: doc.revision,
            shared: doc.agent_read,
            shapes: editor.selection.clone(),
        });
        if layout.desktop {
            content.push(desktop_tools(seat, &layout, selected.clone()));
        }
        content.push(
            context(seat, bounds, layout.desktop, &selected)
                .height(layout.context)
                .background(chrome),
        );
    }
    let selection = board::selection_caption(editor);
    let privacy = if doc.agent_read {
        "Shared with agents"
    } else {
        "Private"
    };
    let zoom = format!("{:.0}%", editor.camera.zoom * 100.);
    let tool = seat.input.tool.label();
    let shortcut = if cfg!(target_os = "macos") {
        "Command K"
    } else {
        "Control K"
    };
    let description = format!("Whiteboard canvas. {}. {status}. {privacy}. {tool}. {zoom}. {selection}. Tab selects the next shape. {shortcut} opens commands.",doc.title);
    content.push(
        drawing(
            SURFACE,
            description,
            seat.drawing.as_ref().expect("prepared").clone(),
            |event| {
                if let peel::DrawEvent::Key {
                    key,
                    primary: true,
                    shift,
                } = &event
                {
                    commands::shortcut(key, *shift)?;
                }
                Some(edit(Command::Draw(event)))
            },
        )
        .drawing_font(theme.body.font),
    );
    let mut footer = vec![if boards.notice.is_empty() {
        let text = if layout.desktop {
            let hint = if seat.writer.is_none() {
                "Tab for next shape · Shift-Tab for previous shape"
            } else if bounds.width < 930. {
                "Tab for next shape · Arrows to move · C to connect next\nEnter to edit · R then Enter to create"
            } else {
                "Tab for next shape · Arrows to move · C to connect next · Enter to edit · R then Enter to create"
            };
            format!("{hint}     {selection}")
        } else if bounds.width >= 580. {
            format!("{tool}     {privacy}     {selection}")
        } else {
            format!("{tool}, {selection}")
        };
        caption("board-selection", &text).fill_height()
    } else {
        label("board-notice", &boards.notice)
            .fill_height()
            .control_style(ControlStyle {
                text: theme.body,
                wrap_label: true,
                ..Default::default()
            })
    }];
    let linked = editor
        .selection
        .iter()
        .any(|id| doc.shapes.get(id).is_some_and(|s| !s.links.is_empty()));
    if linked {
        footer.push(
            button("board-links", "Links", edit(Command::Links))
                .width(62)
                .enabled(!boards.busy),
        );
    }
    if layout.desktop && layout.columns == 7 {
        footer.push(
            appearance::controls()
                .small_button(
                    "board-redo",
                    "Redo",
                    None,
                    run(Op::Redo),
                    bruhs_ui::controls::ButtonStyle::Outline,
                    chrome,
                )
                .enabled(seat.writer.is_some() && editor.can_redo()),
        );
    }
    if !layout.desktop {
        if bounds.width >= 680. {
            for (key, cmd, available) in [
                ("board-undo", BoardAction::Undo, editor.can_undo()),
                ("board-redo", BoardAction::Redo, editor.can_redo()),
            ] {
                footer.push(
                    button(key, cmd.label(), run(cmd))
                        .width(64)
                        .enabled(seat.writer.is_some() && available),
                );
            }
        }
        if bounds.width >= 380. {
            footer.push(button("board-fit", "Fit", run(BoardAction::Fit)).width(56));
        }
        footer.push(
            button("board-zoom", zoom, run(BoardAction::ResetZoom))
                .width(68)
                .control_style(ControlStyle {
                    text: theme.body,
                    accessibility_label: Some(format!(
                        "Reset zoom from {:.0}%",
                        editor.camera.zoom * 100.
                    )),
                    ..Default::default()
                }),
        );
    }
    content.push(
        row(footer)
            .gap(6)
            .center_items()
            .padding_xy(10, 0)
            .height(layout.footer)
            .background(chrome),
    );
    column(content).gap(0).background(theme.window)
}

fn tool_button(tool: BoardTool, seat: &Seat, show_key: bool) -> View<Action> {
    let key = match tool {
        BoardTool::Select => "board-select",
        BoardTool::Hand => "board-hand",
        BoardTool::Rectangle => "board-rectangle",
        BoardTool::Ellipse => "board-ellipse",
        BoardTool::Arrow => "board-arrow",
        BoardTool::Text => "board-text",
        BoardTool::Note => "board-note",
        BoardTool::Frame => "board-frame",
        BoardTool::Freehand => "board-draw",
        BoardTool::Image => "board-image",
    };
    let active = seat.input.tool == tool;
    let name = tool.label();
    let shortcut = tool.key();
    let title = if show_key {
        format!("{name}  {shortcut}")
    } else {
        name.to_owned()
    };
    let theme = appearance::theme();
    if cfg!(target_os = "macos") {
        let title = if show_key && active {
            format!("{name} {shortcut} ✓")
        } else if show_key {
            format!("{name} {shortcut}")
        } else {
            title
        };
        let control = appearance::controls()
            .small_button(
                key,
                &title,
                None,
                edit(Command::Run(BoardCommand::Tool(tool))),
                bruhs_ui::controls::ButtonStyle::Outline,
                theme.window,
            )
            .height(30)
            .focus_group(GROUP)
            .access_key(GROUP, shortcut.chars().next().expect("tool shortcut"))
            .enabled(seat.writer.is_some() || matches!(tool, BoardTool::Select | BoardTool::Hand))
            .accessibility(format!(
                "{name}, {shortcut}{}",
                if active { ", selected" } else { "" }
            ));
        return if active {
            control.background(theme.selection).corner_radius(8)
        } else {
            control
        };
    }
    let button = button(key, title, edit(Command::Run(BoardCommand::Tool(tool))))
        .height(30)
        .focus_group(GROUP)
        .access_key(GROUP, shortcut.chars().next().expect("tool shortcut"))
        .enabled(seat.writer.is_some() || matches!(tool, BoardTool::Select | BoardTool::Hand))
        .control_style(ControlStyle {
            text: if active {
                theme.body
            } else {
                appearance::small_action()
            },
            centered: true,
            accessibility_label: Some(format!(
                "{name}, {shortcut}{}",
                if active { ", selected" } else { "" }
            )),
            ..Default::default()
        });
    if active {
        button.background(theme.selection).corner_radius(7)
    } else {
        button
    }
}

pub(super) struct Selection {
    board: String,
    project: String,
    revision: u64,
    shared: bool,
    shapes: std::collections::BTreeSet<String>,
}

impl Selection {
    pub(super) fn current(&self, seat: &Seat, command: Op) -> bool {
        let editor = &seat.input.editor;
        let doc = editor.document();
        doc.id == self.board
            && doc.project_path == self.project
            && doc.revision == self.revision
            && doc.agent_read == self.shared
            && (command == Op::Share || editor.selection == self.shapes)
            && allowed(seat, command)
    }
}

fn allowed(seat: &Seat, command: Op) -> bool {
    let editor = &seat.input.editor;
    let selection = &editor.selection;
    seat.writer.is_some()
        && match command {
            Op::Share => true,
            Op::EditText => selection.len() == 1,
            Op::ConnectNext => {
                selection.len() == 1
                    && selection
                        .first()
                        .and_then(|id| editor.document().shapes.get(id))
                        .is_some_and(board::Shape::bindable)
            }
            Op::Link => !selection.is_empty(),
            _ => false,
        }
}

fn context(seat: &Seat, bounds: Rect, desktop: bool, selected: &Arc<Selection>) -> View<Action> {
    let editor = &seat.input.editor;
    let theme = appearance::theme();
    let surface = if desktop { theme.window } else { theme.surface };
    let doc = editor.document();
    let revision = || {
        let access = if doc.agent_read {
            "Shared with agents"
        } else {
            "Private"
        };
        caption(
            "board-revision",
            &format!("Revision {} · {access}", doc.revision),
        )
    };
    if desktop && editor.selection.is_empty() {
        return row([revision()]).center_items().padding_xy(10, 0);
    }
    if editor.selection.is_empty() {
        let hint = if seat.writer.is_none() {
            "Tab selects the next shape · Shift-Tab selects the previous shape"
        } else if bounds.width >= 724. {
            "Tab for next shape     Arrows to move     C to connect next     Enter to edit     R then Enter to create"
        } else if bounds.width >= 480. {
            "Tab for next shape     C to connect next     Enter to edit"
        } else {
            "Tab for next shape     Enter to edit"
        };
        return row([caption("board-shortcuts", hint)])
            .center_items()
            .padding_xy(12, 0);
    }
    let mut parts = Vec::new();
    if bounds.width >= 400. {
        parts.push(caption("board-selection-title", "Selection").width(86));
    }
    for (key, name, command, width) in [
        ("board-edit", "Edit text", Op::EditText, 78),
        ("board-connect", "Connect next", Op::ConnectNext, 110),
        ("board-link", "Link", Op::Link, 54),
    ] {
        let action = edit(Command::Selection(selected.clone(), command));
        parts.push(
            appearance::controls()
                .small_button(
                    key,
                    name,
                    None,
                    action,
                    bruhs_ui::controls::ButtonStyle::Outline,
                    surface,
                )
                .width(width)
                .enabled(allowed(seat, command)),
        );
    }
    if desktop {
        parts.push(revision());
    } else {
        parts.push(spacer());
    }
    row(parts).gap(6).center_items().padding_xy(10, 0)
}

fn desktop_tools(seat: &Seat, layout: &Layout, selected: Arc<Selection>) -> View<Action> {
    let theme = appearance::theme();
    let editor = &seat.input.editor;
    let tools = BoardTool::ALL;
    let tool = |tool: BoardTool| {
        let len = u16::try_from(tool.label().len()).expect("tool name");
        let width = 32 + 8 * len + if seat.input.tool == tool { 16 } else { 0 };
        tool_button(tool, seat, true).width(width)
    };
    let (top, bottom) = tools.split_at(layout.columns);
    let mut second = bottom.iter().copied().map(tool).collect::<Vec<_>>();
    let controls = appearance::controls();
    let button = |key, title, action| {
        controls
            .small_button(
                key,
                title,
                None,
                run(action),
                bruhs_ui::controls::ButtonStyle::Outline,
                theme.window,
            )
            .height(30)
    };
    second.push(button("board-fit", "Fit", Op::Fit).width(48));
    for (key, action, available) in [
        ("board-undo", Op::Undo, editor.can_undo()),
        ("board-redo", Op::Redo, editor.can_redo()),
    ] {
        if action == Op::Redo && layout.columns == 7 {
            continue;
        }
        second.push(
            button(key, action.label(), action)
                .width(58)
                .enabled(seat.writer.is_some() && available),
        );
    }
    let zoom = format!("{:.0}%", editor.camera.zoom * 100.);
    second.push(
        button("board-zoom", &zoom, Op::ResetZoom)
            .width(58)
            .accessibility(format!("Reset zoom from {zoom}")),
    );
    let name = if selected.shared {
        "Stop agent sharing"
    } else {
        "Share with agents"
    };
    second.push(
        controls
            .small_button(
                "board-share",
                name,
                None,
                edit(Command::Selection(selected, Op::Share)),
                bruhs_ui::controls::ButtonStyle::Outline,
                theme.window,
            )
            .enabled(allowed(seat, Op::Share))
            .height(30),
    );
    second.push(spacer());
    column([
        row(top.iter().copied().map(tool).chain([spacer()]))
            .gap(4)
            .height(30),
        row(second).gap(4).height(30),
    ])
    .gap(4)
    .height(layout.toolbar)
    .padding_xy(8, 6)
    .background(theme.window)
}
