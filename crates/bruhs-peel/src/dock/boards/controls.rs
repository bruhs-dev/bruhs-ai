use super::*;
use crate::appearance;
use board::{BoardAction, BoardCommand, BoardTool};
use bruhs_ui::icons;
use peel::{
    button, column, drawing, heading, label, list_box, row, spacer, ControlStyle, Rect, View,
};

mod desktop;
#[cfg(test)]
mod tests;

pub(super) const SELECTION_HEIGHT: u16 = 36;
pub(super) const REVIEW_HEIGHT: u16 = 28;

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
    status: u16,
    desktop: bool,
}

impl Layout {
    fn new(bounds: Rect, boards: &Boards) -> Self {
        let seat = boards.seat.as_ref();
        let header = if bounds.width < 540. { 70 } else { 44 };
        let footer = if bounds.height < 340. { 32 } else { 44 };
        if cfg!(target_os = "macos") && bounds.width >= 582. && bounds.height >= 416. {
            let selected = seat.is_some_and(|s| {
                let editor = &s.input.editor;
                if editor.movement.is_some() || editor.selection_box.is_some() {
                    if let Some(pointer) = &s.pointer {
                        return pointer.selected;
                    }
                }
                !editor.selection.is_empty()
            });
            return Self {
                header,
                footer: if bounds.width < 930. { 64 } else { 37 },
                columns: if bounds.width >= 834. { 10 } else { 7 },
                toolbar: if bounds.width >= 1160. { 44 } else { 76 },
                context: if selected { SELECTION_HEIGHT } else { 0 },
                status: 37,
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
        let context = if cfg!(target_os = "macos")
            && bounds.width >= 280.
            && bounds.height >= f64::from(header + footer + toolbar) + 180.
        {
            36
        } else {
            0
        };
        let toolbar = if fits { toolbar } else { 0 };
        let status = if cfg!(target_os = "macos")
            && (boards.fault.is_some() || seat.is_some_and(|s| s.writer.is_none()))
            && bounds.width >= 260.
            && bounds.height >= f64::from(header + footer + toolbar + context + 37) + 144.
        {
            37
        } else {
            0
        };
        Self {
            header,
            footer,
            columns,
            desktop: false,
            status,
            toolbar,
            context,
        }
    }
}

pub(super) fn size(boards: &Boards, bounds: Rect) -> (f64, f64) {
    let layout = Layout::new(bounds, boards);
    #[cfg(target_os = "macos")]
    let review = if layout.desktop && boards.show_review_action() {
        REVIEW_HEIGHT
    } else {
        0
    };
    #[cfg(not(target_os = "macos"))]
    let review = 0;
    (
        bounds.width.max(0.),
        (bounds.height
            - f64::from(
                layout.header
                    + layout.footer
                    + layout.toolbar
                    + layout.context
                    + layout.status
                    + review,
            ))
        .max(0.),
    )
}

fn canvas(boards: &Boards, seat: &Seat, bounds: Rect) -> View<Action> {
    let layout = Layout::new(bounds, boards);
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
        shell::canvas_bar(boards, bounds, title, state, layout.desktop)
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
    #[cfg(target_os = "macos")]
    if layout.desktop && boards.show_review_action() {
        if let Some(review) = boards.review_button() {
            content.push(review.height(REVIEW_HEIGHT));
        }
    }
    let mut canvas_height = seat.size.1;
    let mut footer_height = layout.footer;
    if let Some(files) = boards.file_panel() {
        if layout.footer == 64 && canvas_height < 325. && boards.notice.is_empty() {
            footer_height -= 12;
            canvas_height += 12.;
        }
        let (panel, height) = files.files_panel(bounds.width, canvas_height);
        content.push(panel);
        canvas_height -= f64::from(height);
    }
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
    if layout.desktop || layout.context > 0 {
        let selected = Arc::new(Selection {
            board: doc.id.clone(),
            project: doc.project_path.clone(),
            revision: doc.revision,
            shared: doc.agent_read,
            shapes: editor.selection.clone(),
        });
        if layout.desktop {
            content.push(desktop::tools(
                seat,
                &layout,
                selected.clone(),
                bounds.width,
            ));
        }
        if layout.context > 0 {
            content.push(
                context(seat, bounds, layout.desktop, &selected)
                    .height(layout.context)
                    .background(chrome),
            );
        }
        if layout.desktop {
            content.push(
                desktop::status(boards, seat, Some(status), bounds.width)
                    .height(layout.status)
                    .background(chrome),
            );
        }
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
    let detail = if cfg!(target_os = "macos") && seat.writer.is_none() {
        "Another window owns this board. "
    } else if cfg!(target_os = "macos") && boards.fault.is_some() {
        "Save failed. Retry save or save a private copy. "
    } else {
        ""
    };
    let description = format!("Whiteboard canvas. {}. {status}. {detail}{privacy}. {tool}. {zoom}. {selection}. Tab selects the next shape. {shortcut} opens commands.",doc.title);
    content.push(if boards.file_panel().is_some() && canvas_height < 28. {
        spacer()
    } else {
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
        .drawing_font(theme.body.font)
    });
    if !layout.desktop && layout.status > 0 {
        content.push(
            desktop::status(boards, seat, None, bounds.width)
                .height(layout.status)
                .background(chrome),
        );
    }
    let linked = editor
        .selection
        .iter()
        .any(|id| doc.shapes.get(id).is_some_and(|s| !s.links.is_empty()))
        .then(|| {
            button("board-links", "Links", edit(Command::Links))
                .width(62)
                .enabled(!boards.busy)
        });
    let footer = if layout.desktop && boards.notice.is_empty() {
        desktop::hints(seat, &selection, layout.footer == 64, linked)
    } else {
        let mut footer = vec![if boards.notice.is_empty() {
            let text = if bounds.width >= 580. {
                format!("{tool}     {privacy}     {selection}")
            } else {
                format!("{tool}, {selection}")
            };
            caption("board-selection", &text).fill_height()
        } else {
            let notice =
                if cfg!(target_os = "macos") && layout.status == 0 && boards.fault.is_some() {
                    format!("{} Use Commands to retry or save a copy.", boards.notice)
                } else {
                    boards.notice.clone()
                };
            label("board-notice", notice)
                .fill_height()
                .control_style(ControlStyle {
                    text: theme.body,
                    wrap_label: true,
                    ..Default::default()
                })
        }];
        footer.extend(linked);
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
        row(footer).gap(6).center_items().padding_xy(10, 0)
    };
    let footer = if footer_height < layout.footer {
        footer.padding_xy(8, 2)
    } else {
        footer
    };
    #[cfg(target_os = "macos")]
    let footer = if layout.desktop || !boards.show_review_action() {
        footer
    } else {
        boards.review_button().unwrap_or(footer)
    };
    content.push(footer.height(footer_height).background(chrome));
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
        return if active && !show_key {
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
    if !desktop && editor.selection.is_empty() {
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
        parts.push(
            caption("board-selection-title", "Selection").width(if desktop { 78 } else { 86 }),
        );
    }
    for (key, name, command, width) in [
        (
            "board-edit",
            "Edit text",
            Op::EditText,
            if desktop { 87 } else { 78 },
        ),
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
    parts.push(spacer());
    row(parts)
        .gap(if desktop { 8 } else { 6 })
        .center_items()
        .padding_xy(if desktop { 8 } else { 10 }, 0)
}
