use super::*;
use bruhs_ui::controls::ButtonStyle::Outline;

fn badge(key: Key, title: &str) -> View<Action> {
    let palette = appearance::prose().palette;
    let style = peel::TextStyle {
        foreground: Some(peel::Rgb::from_hex(
            palette.text[if key == "board-status" { 2 } else { 3 }],
        )),
        ..appearance::theme().secondary
    };
    label(key, title)
        .control_style(ControlStyle {
            text: style,
            centered: true,
            ..Default::default()
        })
        .background(peel::Rgb::from_hex(palette.surface[2]))
        .corner_radius(4)
        .height(21)
        .width(appearance::small_action_width(title, 12).saturating_add(12))
}

pub(super) fn status(
    boards: &Boards,
    seat: &Seat,
    state: Option<&str>,
    width: f64,
) -> View<Action> {
    let editor = &seat.input.editor;
    let revision = editor.document().revision;
    let mut items = Vec::new();
    if let Some(state) = state {
        items.push(badge("board-status", state));
    }
    if seat.writer.is_none() {
        items.push(caption("board-revision", "Another window owns this board").height(20));
    } else if let Some(fault) = &boards.fault {
        if width >= 330. {
            items.push(caption("board-revision", "Save failed").height(20));
        } else {
            items.push(spacer());
        }
        let action = |key, op: Op| {
            appearance::controls()
                .small_button(
                    key,
                    op.label(),
                    None,
                    edit(Command::Recover {
                        fault: fault.clone(),
                        revision,
                        op,
                    }),
                    Outline,
                    appearance::theme().window,
                )
                .enabled(!boards.busy && !boards.editing() && !seat.saving)
        };
        items.push(action("board-retry-save", Op::Save));
        items.push(
            action("board-save-copy", Op::SaveCopy).accessibility("Save a copy as a private board"),
        );
    } else {
        items.push(caption("board-revision", &format!("Revision {revision}")).height(20));
    }
    if state.is_some() && seat.writer.is_some() && editor.can_redo() {
        items.push(appearance::controls().small_button(
            "board-redo",
            "Redo",
            None,
            run(Op::Redo),
            Outline,
            appearance::theme().window,
        ));
    }
    row(items).center_items().gap(6).padding_xy(8, 0)
}

pub(super) fn hints(
    seat: &Seat,
    selection: &str,
    compact: bool,
    linked: Option<View<Action>>,
) -> View<Action> {
    let mut keys = vec![badge("board-hint-next", "Tab: next shape")];
    if seat.writer.is_some() {
        keys.extend([
            badge("board-hint-move", "Arrows: move"),
            badge("board-hint-connect", "C: connect next"),
            badge("board-hint-edit", "Enter: edit"),
            badge("board-hint-create", "R then Enter: create"),
        ]);
    } else {
        keys.push(badge("board-hint-back", "Shift-Tab: previous shape"));
    }
    let mut rows = Vec::new();
    if compact {
        let remainder = keys.split_off(if seat.writer.is_some() { 4 } else { 2 });
        keys.push(spacer());
        rows.push(row(keys).center_items().height(21).gap(6));
        keys = remainder;
    }
    keys.push(
        label("board-selection", selection)
            .control_style(ControlStyle {
                text: appearance::theme().secondary,
                truncate_tail: true,
                ..Default::default()
            })
            .height(21),
    );
    keys.extend(linked);
    rows.push(row(keys).center_items().height(21).gap(6));
    column(rows).gap(6).padding_xy(8, 8)
}

pub(super) fn tools(
    seat: &Seat,
    layout: &Layout,
    selected: Arc<Selection>,
    width: f64,
) -> View<Action> {
    let theme = appearance::theme();
    let editor = &seat.input.editor;
    let tool = |tool: BoardTool| {
        let len = u16::try_from(tool.label().len()).expect("tool name");
        let width = 32 + 8 * len + if seat.input.tool == tool { 16 } else { 0 };
        tool_button(tool, seat, true).height(28).width(width)
    };
    let mut tools = BoardTool::ALL.map(tool).into_iter().collect::<Vec<_>>();
    let controls = appearance::controls();
    let button = |key, title, action| {
        controls.small_button(key, title, None, run(action), Outline, theme.window)
    };
    let zoom = format!("{:.0}%", editor.camera.zoom * 100.);
    let name = if selected.shared {
        "Stop agent sharing"
    } else {
        "Share with agents"
    };
    tools.extend([
        button("board-fit", "Fit", Op::Fit).width(48),
        button("board-undo", "Undo", Op::Undo)
            .width(58)
            .enabled(seat.writer.is_some() && editor.can_undo()),
        button("board-zoom", &zoom, Op::ResetZoom)
            .width(58)
            .accessibility(format!("Reset zoom from {zoom}")),
        controls
            .small_button(
                "board-share",
                name,
                None,
                edit(Command::Selection(selected, Op::Share)),
                Outline,
                theme.window,
            )
            .enabled(allowed(seat, Op::Share)),
    ]);
    let split = if layout.toolbar == 44 {
        tools.len()
    } else if width >= 992. {
        13
    } else {
        layout.columns
    };
    let second = tools.split_off(split);
    let make = |mut items: Vec<View<Action>>| {
        items.push(spacer());
        row(items)
            .gap(if width < 596. { 2 } else { 4 })
            .height(28)
            .center_items()
    };
    let mut rows = vec![make(tools)];
    if !second.is_empty() {
        rows.push(make(second));
    }
    column(rows)
        .gap(4)
        .height(layout.toolbar)
        .padding_xy(8, 8)
        .background(theme.window)
}
