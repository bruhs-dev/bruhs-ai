use super::super::Event;
use super::*;
use peel::View;
use peel::{App, Control, Input, Session};

struct Probe {
    prompt: Prompt,
    result: ResultKind,
}

impl App for Probe {
    type Action = Action;
    fn view(&self) -> View<Action> {
        peel::spacer()
    }
    fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        Some(self.prompt.view(bounds))
    }
    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let Action::Dock(Event::Boards(edit)) = action else {
            panic!("unexpected action")
        };
        let Command::Prompt(change) = edit.0 else {
            panic!("unexpected board command")
        };
        self.result = self.prompt.update(change, cx);
    }
}

fn open(prompt: Prompt) -> Session<Probe> {
    Session::new(
        Probe {
            prompt,
            result: ResultKind::Stay,
        },
        320.,
        238.,
    )
}

#[test]
fn command_search_tracks_keyboard_selection_and_ignores_stale_filtered_rows() {
    let mut ui = open(Prompt::commands(false));
    assert_eq!(ui.model().prompt.focus(), SEARCH);
    assert!(ui.input(SEARCH, Input::Edit("  ExPORT ".into())));
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!("missing commands")
    };
    assert_eq!(rows.items().len(), 4);
    let first = rows.items()[0].id;
    assert!(ui.input(SEARCH, Input::Down));
    assert!(ui.input(SEARCH, Input::Activate));
    assert!(matches!(
        ui.model().result,
        ResultKind::Run(BoardCommand::Action(BoardAction::ExportJson))
    ));
    assert!(ui.input(SEARCH, Input::Edit("unavailable".into())));
    assert!(ui.node("board-command-empty").is_some());
    ui.dispatch(change(Change::Pick(first)));
    assert!(matches!(ui.model().result, ResultKind::Stay));
    assert!(ui.input(SEARCH, Input::Edit("toggle snapping".into())));
    assert!(ui.input(SEARCH, Input::Activate));
    assert!(matches!(
        ui.model().result,
        ResultKind::Run(BoardCommand::Action(BoardAction::ToggleSnap))
    ));
}

#[test]
fn read_only_palette_keeps_navigation_and_exports_and_never_runs_a_mutating_command() {
    let app = open(Prompt::commands(false));
    let Control::List { rows, .. } = &app.node(LIST).unwrap().control else {
        panic!("missing commands")
    };
    let delete = rows
        .items()
        .iter()
        .find(|row| row.label.as_ref() == BoardAction::Delete.label())
        .unwrap()
        .id;
    for action in [
        BoardAction::Link,
        BoardAction::RefreshSources,
        BoardAction::ExportPng,
    ] {
        assert!(rows
            .items()
            .iter()
            .any(|r| r.label.as_ref() == action.label()));
    }
    for tool in BoardTool::ALL {
        assert!(rows
            .items()
            .iter()
            .any(|r| r.label.as_ref() == tool.label()));
    }
    let mut ui = open(Prompt::commands(true));
    for action in [BoardAction::Link, BoardAction::RefreshSources] {
        let id = rows
            .items()
            .iter()
            .find(|row| row.label.as_ref() == action.label())
            .unwrap()
            .id;
        ui.dispatch(change(Change::Pick(id)));
        assert!(matches!(ui.model().result, ResultKind::Stay));
        assert!(ui.input(SEARCH, Input::Edit(action.label().into())));
        assert!(ui.node(LIST).is_none());
        assert!(ui.input(SEARCH, Input::Edit(String::new())));
    }
    ui.dispatch(change(Change::Pick(delete)));
    assert!(matches!(ui.model().result, ResultKind::Stay));
    for text in [
        "delete",
        "toggle agent sharing",
        "paste",
        "rename",
        "rectangle",
    ] {
        assert!(ui.input(SEARCH, Input::Edit(text.into())));
        assert!(ui.node(LIST).is_none());
    }
    assert!(ui.input(SEARCH, Input::Edit("Export PNG".into())));
    assert!(ui.input(SEARCH, Input::Activate));
    assert!(matches!(
        ui.model().result,
        ResultKind::Run(BoardCommand::Action(BoardAction::ExportPng))
    ));
    assert!(ui.input(SEARCH, Input::Edit("Save a copy".into())));
    assert!(ui.input(SEARCH, Input::Activate));
    assert!(matches!(
        ui.model().result,
        ResultKind::Run(BoardCommand::Action(BoardAction::SaveCopy))
    ));
}

#[test]
fn board_forms_return_unmodified_input_keep_multiline_enter_and_preserve_errors() {
    for kind in [
        BoardAction::Rename,
        BoardAction::ConnectNext,
        BoardAction::EditText,
        BoardAction::ImportMermaid,
    ] {
        let mut prompt = Prompt::form(kind, "Existing".into());
        prompt.error("Check this value.".into());
        let mut ui = open(prompt);
        let focus = ui.model().prompt.focus();
        assert!(ui.node("board-dialog-error").is_some());
        assert!(
            matches!(&ui.node(focus).unwrap().control,Control::Field{value,..}|Control::Editor{value,..} if value=="Existing")
        );
        let value = if focus == EDITOR {
            "first\nsecond 🍊"
        } else {
            "New text"
        };
        assert!(ui.input(focus, Input::Edit(value.into())));
        assert!(ui.node("board-dialog-error").is_none());
        if focus == EDITOR {
            assert!(!ui.input(focus, Input::Activate));
            ui.dispatch(change(Change::Submit));
        } else {
            assert!(ui.input(focus, Input::Activate));
        }
        assert!(matches!(&ui.model().result,ResultKind::Apply(k,v) if *k==kind && v==value));
        assert!(ui.dismiss_dialog());
        assert!(matches!(ui.model().result, ResultKind::Cancel));
    }
}

#[test]
fn import_confirmation_requires_explicit_current_button_and_defaults_to_cancel() {
    let other = Prompt::confirm("Previous warning".into());
    let prompt = Prompt::confirm("Check the imported board.\n".repeat(100));
    assert_eq!(prompt.focus(), CANCEL_IMPORT);
    let mut ui = open(prompt);
    assert!(ui.node("board-import-warning").unwrap().bounds.height > 60.);
    ui.dispatch(change(Change::Submit));
    assert!(matches!(ui.model().result, ResultKind::Stay));
    ui.dispatch(change(Change::Confirm(other.binding)));
    assert!(matches!(ui.model().result, ResultKind::Stay));
    assert!(ui.input("board-import-accept", Input::Activate));
    assert!(matches!(ui.model().result, ResultKind::Confirm));
    assert!(ui.input(CANCEL_IMPORT, Input::Activate));
    assert!(matches!(ui.model().result, ResultKind::Cancel));
}

#[test]
fn link_type_accepts_keyboard_choice_and_focuses_the_target_before_submitting() {
    use board::BoardLink::*;
    let mut ui = open(Prompt::form(BoardAction::Link, String::new()));
    assert_eq!(ui.model().prompt.focus(), TYPES);
    assert_eq!(ui.node(TYPES).unwrap().selected, Some(1));
    assert!(ui.input(TYPES, Input::Down));
    assert!(ui.input(TYPES, Input::Activate));
    assert_eq!(ui.take_focus(), Some(FIELD));
    assert!(ui.input(FIELD, Input::Edit("  thread-1 ".into())));
    assert!(ui.input(FIELD, Input::Activate));
    assert!(matches!(&ui.model().result, ResultKind::Link(Thread{id}) if id=="thread-1"));
    for (ty, value, expected) in [
        (
            1,
            "src/main.rs:10-12",
            File {
                path: "src/main.rs".into(),
                start_line: 10,
                end_line: 12,
            },
        ),
        (3, "todo", Task { id: "todo".into() }),
        (
            4,
            "https://example.org/pull/12",
            PullRequest {
                url: "https://example.org/pull/12".into(),
            },
        ),
        (5, "sync", Meeting { id: "sync".into() }),
        (
            6,
            "person",
            Person {
                id: "person".into(),
            },
        ),
        (7, "spec", Document { id: "spec".into() }),
    ] {
        assert!(ui.input(TYPES, Input::Open(ty)));
        assert_eq!(ui.take_focus(), Some(FIELD));
        assert!(ui.input(FIELD, Input::Edit(value.into())));
        assert!(ui.input("board-dialog-apply", Input::Activate));
        assert!(matches!(&ui.model().result, ResultKind::Link(link) if link==&expected));
    }
}

#[test]
fn link_errors_keep_the_edited_target_and_allow_correction_or_cancel() {
    let mut ui = open(Prompt::form(BoardAction::Link, String::new()));
    for (ty, bad) in [
        (2, "bad id"),
        (1, "../escape:1"),
        (4, "http://example.org/pull/1"),
    ] {
        assert!(ui.input(TYPES, Input::Check(ty, true)));
        assert!(ui.input(FIELD, Input::Edit(bad.into())));
        assert!(ui.input(FIELD, Input::Activate));
        assert!(matches!(ui.model().result, ResultKind::Stay));
        assert_eq!(ui.take_focus(), Some(FIELD));
        assert!(ui.node("board-dialog-error").unwrap().bounds.height > 0.);
        assert!(
            matches!(&ui.node(FIELD).unwrap().control, Control::Field { value, .. } if value == bad)
        );
        assert!(ui.input(FIELD, Input::Edit(String::new())));
        assert!(ui.node("board-dialog-error").is_none());
    }
    assert!(ui.dismiss_dialog());
    assert!(matches!(ui.model().result, ResultKind::Cancel));
}
