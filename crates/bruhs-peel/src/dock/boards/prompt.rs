use super::{board, edit, links::Kind, Action, Command, Context, Key};
use crate::appearance;
use board::{BoardAction, BoardCommand, BoardTool};
use bruhs_models::num::ToIntSaturating;
use peel::{
    button, column, document, editor, heading, input, label, list_box, row, spacer, ButtonBinding,
    ControlStyle, Dialog, Item, Rect, Rows, TextBuffer, TextSnapshot,
};
use std::sync::atomic::{AtomicU64, Ordering};

mod file_panel;
#[cfg(test)]
mod tests;

const SEARCH: Key = "board-command-search";
const LIST: Key = "board-commands";
const TYPES: Key = "board-link-types";
const FIELD: Key = "board-dialog-field";
const EDITOR: Key = "board-dialog-editor";
const CANCEL_IMPORT: Key = "board-import-cancel";

#[derive(Clone)]
pub(super) enum Change {
    Query(String),
    Pick(u64),
    Follow(u64),
    LinkType(u64),
    Value(String),
    Submit,
    Confirm(ButtonBinding),
    Cancel,
}

fn change(event: Change) -> Action {
    edit(Command::Prompt(event))
}

pub(super) enum ResultKind {
    Stay,
    Cancel,
    Confirm,
    Run(BoardCommand),
    Apply(BoardAction, String),
    Link(board::BoardLink),
    Follow(board::BoardLink),
}

#[derive(Clone, Copy)]
enum Scope {
    All,
    Files,
    Catalog,
}
impl Scope {
    fn contains(self, command: BoardCommand) -> bool {
        match self {
            Self::All => true,
            Self::Files => {
                matches!(command,BoardCommand::Action(action) if BoardAction::FILE_ACTIONS.contains(&action))
            }
            Self::Catalog => matches!(
                command,
                BoardCommand::Action(
                    BoardAction::NewBoard | BoardAction::Import | BoardAction::ImportMermaid
                )
            ),
        }
    }
}

enum Mode {
    Commands {
        scope: Scope,
        first: u64,
        read_only: bool,
        rows: Rows,
    },
    Form(BoardAction, u64),
    Link {
        kind: Kind,
        rows: Rows,
    },
    Confirm(TextSnapshot),
    Targets {
        rows: Rows,
        links: Vec<board::BoardLink>,
    },
}

pub(super) struct Prompt {
    mode: Mode,
    value: String,
    binding: ButtonBinding,
    error: Option<TextSnapshot>,
    pub(super) preview: Option<Box<super::preview::Preview>>,
}

fn entries(first: u64) -> impl Iterator<Item = (u64, BoardCommand)> {
    (first..).zip(BoardCommand::all())
}

pub(super) fn available(command: BoardCommand, read_only: bool) -> bool {
    use BoardAction::*;
    match command {
        BoardCommand::Tool(tool) => {
            !read_only || matches!(tool, BoardTool::Select | BoardTool::Hand)
        }
        BoardCommand::Action(
            SelectAll | Fit | ResetZoom | Copy | AllBoards | NewBoard | SaveCopy | Import
            | ImportMermaid | ExportJson | ExportSvg | ExportPng | ExportMermaid,
        ) => true,
        BoardCommand::Action(_) => !read_only,
    }
}

fn choices(query: &str, first: u64, read_only: bool, scope: Scope) -> Rows {
    let query = query.trim().to_lowercase();
    let rows = Rows::new(
        entries(first)
            .filter(|(_, command)| {
                scope.contains(*command)
                    && available(*command, read_only)
                    && (query.is_empty() || command.label().to_lowercase().contains(&query))
            })
            .map(|(id, command)| {
                let item = Item::new(id, command.label());
                if let BoardCommand::Tool(tool) = command {
                    item.trailing(tool.key().to_ascii_uppercase())
                } else {
                    item
                }
            }),
    )
    .expect("unique board commands");
    if cfg!(target_os = "macos") && matches!(scope, Scope::Files) {
        file_panel::actions(rows)
    } else {
        rows
    }
}

fn snapshot(message: &str) -> TextSnapshot {
    let mut text = TextBuffer::default();
    text.push(message);
    text.snapshot().start_at_top(true)
}

impl Prompt {
    fn new(mode: Mode, value: String) -> Self {
        Self {
            mode,
            value,
            binding: ButtonBinding::default(),
            error: None,
            preview: None,
        }
    }

    pub(super) fn commands(read_only: bool) -> Self {
        Self::menu(read_only, Scope::All)
    }
    pub(super) fn files(read_only: bool) -> Self {
        Self::menu(read_only, Scope::Files)
    }
    pub(super) fn catalog() -> Self {
        Self::menu(false, Scope::Catalog)
    }
    fn menu(read_only: bool, scope: Scope) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let count = u64::try_from(BoardCommand::all().count()).expect("board command count");
        let first = NEXT.fetch_add(count, Ordering::Relaxed);
        Self::new(
            Mode::Commands {
                read_only,
                scope,
                first,
                rows: choices("", first, read_only, scope),
            },
            String::new(),
        )
    }

    pub(super) fn form(kind: BoardAction, value: String) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if kind == BoardAction::Link {
            let kind = Kind::File;
            return Self::new(
                Mode::Link {
                    kind,
                    rows: kind.rows(),
                },
                value,
            );
        }
        Self::new(
            Mode::Form(kind, NEXT.fetch_add(1, Ordering::Relaxed)),
            value,
        )
    }

    pub(super) fn targets(links: Vec<board::BoardLink>, next: &mut u64) -> Self {
        let rows = Rows::new(links.iter().map(|link| {
            *next += 1;
            Item::new(*next, link.label())
        }))
        .expect("unique board link positions");
        Self::new(Mode::Targets { rows, links }, String::new())
    }
    pub(super) fn confirm(message: String) -> Self {
        Self::new(Mode::Confirm(snapshot(&message)), String::new())
    }

    pub(super) fn error(&mut self, message: String) {
        self.error = Some(snapshot(&message));
    }

    pub(super) fn focus(&self) -> Key {
        match self.mode {
            Mode::Commands { .. } => SEARCH,
            Mode::Form(BoardAction::EditText | BoardAction::ImportMermaid, _) => EDITOR,
            Mode::Form(..) => FIELD,
            Mode::Link { .. } => TYPES,
            Mode::Targets { .. } => "board-link-list",
            Mode::Confirm(_) => CANCEL_IMPORT,
        }
    }

    pub(super) fn update(&mut self, event: Change, cx: &mut Context<Action>) -> ResultKind {
        match (&mut self.mode, event) {
            (_, Change::Cancel) => return ResultKind::Cancel,
            (Mode::Targets { rows, links }, Change::Follow(id)) => {
                if let Some(i) = rows.position(id) {
                    return ResultKind::Follow(links[i].clone());
                }
            }
            (
                Mode::Commands {
                    read_only,
                    rows,
                    scope,
                    first,
                },
                Change::Query(value),
            ) => {
                *rows = choices(&value, *first, *read_only, *scope);
                self.value = value;
                self.error = None;
                if let Some(first) = rows.items().first() {
                    cx.select(LIST, first.id);
                }
            }
            (Mode::Commands { rows, first, .. }, event @ (Change::Pick(_) | Change::Submit)) => {
                let id = if let Change::Pick(id) = event {
                    id
                } else if let Some(first) = rows.items().first() {
                    first.id
                } else {
                    return ResultKind::Stay;
                };
                if rows.position(id).is_none() {
                    return ResultKind::Stay;
                }
                if let Some((_, command)) = entries(*first).find(|(key, _)| *key == id) {
                    return ResultKind::Run(command);
                }
            }
            (Mode::Link { kind, rows }, Change::LinkType(id)) => {
                if let Some(selected) = Kind::from_id(id) {
                    if *kind != selected {
                        *kind = selected;
                        *rows = selected.rows();
                        self.error = None;
                    }
                    cx.focus(FIELD);
                }
            }
            (Mode::Link { kind, .. }, Change::Submit) => match kind.parse(&self.value) {
                Ok(link) => return ResultKind::Link(link),
                Err(error) => {
                    self.error = Some(snapshot(&error.to_string()));
                    cx.focus(FIELD);
                }
            },
            (Mode::Form(..) | Mode::Link { .. }, Change::Value(value)) => {
                self.value = value;
                self.error = None;
            }
            (Mode::Form(kind, _), Change::Submit) => {
                return ResultKind::Apply(*kind, self.value.clone())
            }
            (Mode::Confirm(_), Change::Confirm(binding)) if self.binding == binding => {
                return ResultKind::Confirm
            }
            _ => {}
        }
        ResultKind::Stay
    }

    pub(super) fn in_panel(&self) -> bool {
        cfg!(target_os = "macos")
            && (self.preview.is_some()
                || matches!(
                    self.mode,
                    Mode::Commands {
                        scope: Scope::Files,
                        ..
                    } | Mode::Form(BoardAction::ImportMermaid, _)
                ))
    }

    pub(super) fn view(&self, bounds: Rect) -> Dialog<Action> {
        let theme = appearance::theme();
        let dismiss = change(Change::Cancel);
        if let (Mode::Confirm(details), Some(preview)) = (&self.mode, &self.preview) {
            return preview.dialog(
                bounds,
                details.clone(),
                change(Change::Confirm(self.binding.clone())),
                dismiss,
                &self.binding,
            );
        }
        let (title, max_height) = match self.mode {
            Mode::Commands {
                scope: Scope::Files,
                ..
            } => ("Board files", 400.),
            Mode::Commands { .. } => ("Whiteboard commands", 400.),
            Mode::Link { .. } => ("Link selection", 382.),
            Mode::Targets { .. } => ("Selection links", 344.),
            Mode::Form(BoardAction::EditText, _) => ("Shape text", 274.),
            Mode::Form(BoardAction::Rename, _) => ("Board title", 152.),
            Mode::Form(BoardAction::ConnectNext, _) => ("Next node text", 152.),
            Mode::Form(BoardAction::ImportMermaid, _) => {
                ("Mermaid flowchart or sequence diagram", 380.)
            }
            Mode::Form(kind, _) => (kind.label(), 152.),
            Mode::Confirm(_) => ("Import preview", 324.),
        };
        let panel = self.in_panel();
        let width = if panel {
            bounds.width
        } else {
            (bounds.width - 24.).clamp(0., 540.)
        };
        let height = if panel {
            bounds.height.min(354.)
        } else {
            (bounds.height - 24.)
                .clamp(0., max_height + if self.error.is_some() { 60. } else { 0. })
        };
        let compact = height < 250. || width < 360.;
        let mut parts = vec![heading("board-dialog-title", title)
            .height(if width < 390. && title.len() > 24 {
                46
            } else {
                28
            })
            .control_style(ControlStyle {
                text: theme.heading,
                wrap_label: true,
                ..Default::default()
            })];
        let mut footer = vec![];
        match &self.mode {
            Mode::Targets { rows, .. } => {
                parts.push(
                    list_box("board-link-list", "Selection links", rows.clone(), |id| {
                        change(Change::Follow(id))
                    })
                    .wrap_navigation()
                    .flex_basis(46),
                );
                footer.push(spacer());
                footer.push(button("board-dialog-cancel", "Cancel", dismiss.clone()).width(100));
            }
            Mode::Commands { rows, .. } => {
                let mut search = input(SEARCH, "Search commands", &self.value, |v| {
                    change(Change::Query(v))
                })
                .on_cancel(dismiss.clone())
                .height(34);
                let empty = rows.items().is_empty();
                if !empty {
                    search = search.navigates(LIST);
                }
                parts.push(search);
                if empty {
                    parts.push(label("board-command-empty", "No matching commands"));
                    parts.push(spacer());
                } else {
                    parts.push(
                        list_box(LIST, title, rows.clone(), |id| change(Change::Pick(id)))
                            .wrap_navigation()
                            .flex_basis(46),
                    );
                }
                if panel {
                    footer.push(
                        appearance::controls()
                            .small_button(
                                "board-dialog-cancel",
                                "Cancel",
                                None,
                                dismiss.clone(),
                                bruhs_ui::controls::ButtonStyle::Outline,
                                theme.window,
                            )
                            .width((width - if compact { 20. } else { 32. }).to_u16_saturating()),
                    );
                } else {
                    footer.push(spacer());
                    footer
                        .push(button("board-dialog-cancel", "Cancel", dismiss.clone()).width(100));
                }
            }
            Mode::Link { kind, rows } => {
                let submit = change(Change::Submit);
                parts.push(
                    list_box(TYPES, "Link type", rows.clone(), |id| {
                        change(Change::LinkType(id))
                    })
                    .on_check(|id, _| change(Change::LinkType(id)))
                    .active_row(*kind as u64)
                    .wrap_navigation()
                    .flex_basis(36),
                );
                parts.push(
                    input(FIELD, kind.labels().1, &self.value, |v| {
                        change(Change::Value(v))
                    })
                    .select_on_focus()
                    .on_cancel(dismiss.clone())
                    .on_submit(submit.clone())
                    .control_style(appearance::outline(&theme, theme.surface))
                    .height(34),
                );
                footer.push(button("board-dialog-cancel", "Cancel", dismiss.clone()));
                footer.push(
                    button("board-dialog-apply", "Add link", submit).button_binding(&self.binding),
                );
            }
            Mode::Form(kind, id) => {
                let submit = change(Change::Submit);
                let field = if self.focus() == EDITOR {
                    editor(EDITOR, title, *id, &self.value, |v| {
                        change(Change::Value(v))
                    })
                    .flex_basis(56)
                } else {
                    input(FIELD, title, &self.value, |v| change(Change::Value(v)))
                        .select_on_focus()
                        .on_cancel(dismiss.clone())
                        .on_submit(submit.clone())
                        .height(34)
                };
                parts.push(field.control_style(appearance::outline(&theme, theme.surface)));
                footer.push(button("board-dialog-cancel", "Cancel", dismiss.clone()));
                let label = if *kind == BoardAction::ImportMermaid {
                    "Preview import"
                } else {
                    "Apply"
                };
                footer.push(
                    button("board-dialog-apply", label, submit).button_binding(&self.binding),
                );
            }
            Mode::Confirm(text) => {
                parts.push(
                    document(
                        "board-import-warning",
                        "Import details and warnings",
                        text.clone(),
                    )
                    .flex_basis(54),
                );
                let cancel = if width < 340. {
                    button(CANCEL_IMPORT, "Cancel", dismiss.clone()).width(86)
                } else {
                    button(CANCEL_IMPORT, "Cancel import", dismiss.clone())
                };
                footer.push(cancel);
                footer.push(
                    button(
                        "board-import-accept",
                        "Save private copy",
                        change(Change::Confirm(self.binding.clone())),
                    )
                    .button_binding(&self.binding),
                );
            }
        }
        if let Some(error) = &self.error {
            parts.push(
                document("board-dialog-error", "Whiteboard error", error.clone())
                    .height(if compact { 38 } else { 52 }),
            );
        }
        parts.push(row(footer).gap(8).height(34));
        Dialog {
            bounds: Rect {
                x: bounds.x + (bounds.width - width) / 2.,
                y: if panel {
                    bounds.y
                } else {
                    bounds.y + (bounds.height - height) / 2.
                },
                width,
                height,
            },
            body: column(parts)
                .padding(if compact { 10 } else { 16 })
                .gap(if compact { 6 } else { 8 })
                .background(theme.window)
                .corner_radius(if panel { 0 } else { 12 }),
            dismiss,
        }
    }
}
