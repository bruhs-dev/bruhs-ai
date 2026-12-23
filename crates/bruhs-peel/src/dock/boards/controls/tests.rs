use super::*;
use peel::{App, Input, Item, Session};

struct Local;

impl BoardSave for Local {
    fn save(&self, _: Arc<BoardDocument>) -> Result<(), String> {
        panic!("unexpected write")
    }
    fn put_asset(&self, _: &board::Asset, _: &board::AssetPayload) -> Result<(), String> {
        panic!("unexpected asset write")
    }
}

impl BoardStorage for Local {
    fn list(&self, _: &str) -> Result<Vec<BoardSummary>, String> {
        panic!("unexpected read")
    }
    fn open(&self, _: &str, _: &str) -> Result<OpenedBoard, String> {
        panic!("unexpected open")
    }
    fn create(&self, _: &str, _: PortableBoard) -> Result<OpenedBoard, String> {
        panic!("unexpected create")
    }
}

#[derive(Default)]
struct Demo {
    boards: Boards,
    last: Option<Command>,
    chat: bool,
}

impl App for Demo {
    type Action = Action;
    fn view(&self) -> View<Action> {
        self.view_for(Rect::default())
    }
    fn view_for(&self, bounds: Rect) -> View<Action> {
        view(&self.boards, bounds)
    }
    fn update(&mut self, event: Action, _: &mut Context<Action>) {
        match event {
            Action::Dock(Event::Boards(Edit(command))) => self.last = Some(command),
            Action::Dock(Event::Chat) => self.chat = true,
            _ => panic!("unexpected command"),
        }
    }
}

fn board(writable: bool) -> Demo {
    let mut editor = board::BoardEditor::new(board::benchmark_scene(4).unwrap()).unwrap();
    editor.selection.insert("node-00000".into());
    let input = board::BoardInput::new(editor);
    let mut app = Demo::default();
    app.boards.seat = Some(Seat {
        pointer: None,
        saved: input.editor.document().revision,
        projection: Default::default(),
        drawing: Some(render::Projection::default().drawing(&input, &BTreeMap::new(), 320., 180.)),
        input,
        writer: writable.then(|| Arc::new(Local) as Arc<dyn BoardSave>),
        saving: false,
        images: BTreeMap::new(),
        payloads: BTreeMap::new(),
        size: (320., 180.),
    });
    app
}

#[test]
fn catalog_guards_project_commands_and_supports_keyboard_open() {
    let mut app = Demo::default();
    app.boards.storage = Some(Arc::new(Local));
    let mut empty = Session::new(app, 320., 480.);
    for key in ["board-new", "board-import", "board-import-mermaid"] {
        assert!(!empty.input(key, Input::Activate));
    }
    assert!(empty.input("board-chat", Input::Activate));
    assert!(empty.model().chat);
    let mut app = Demo::default();
    app.boards.storage = Some(Arc::new(Local));
    app.boards.project = "/synthetic".into();
    app.boards.rows = Rows::new([Item::new(11, "One"), Item::new(42, "Two")]).unwrap();
    let mut ui = Session::new(app, 760., 500.);
    assert!(ui.input("board-import-mermaid", Input::Activate));
    assert!(matches!(
        ui.model().last,
        Some(Command::Run(BoardCommand::Action(
            BoardAction::ImportMermaid
        )))
    ));
    assert!(ui.input("board-list", Input::Select(42)));
    assert!(ui.input("board-list", Input::Activate));
    assert!(matches!(ui.model().last, Some(Command::Open(42))));
}

#[test]
fn surface_size_matches_layout_while_resizing_and_changing_save_state() {
    for (saving, dirty) in [(false, false), (true, false), (false, true)] {
        let mut app = board(true);
        let seat = app.boards.seat.as_mut().unwrap();
        seat.saving = saving;
        if dirty {
            seat.input.editor.connect_next("New".into(), 1).unwrap();
            app.boards.notice = "Could not save.".into();
        }
        let mut ui = Session::new(app, 1200., 800.);
        assert_eq!(ui.input("board-back", Input::Activate), !saving && !dirty);
        assert!(ui.input("board-chat", Input::Activate));
        if dirty {
            assert!(ui.node("board-notice").is_some());
        }
        for (width, height) in [
            (1200., 800.),
            (760.5, 500.),
            (480., 440.),
            (320., 480.),
            (280., 219.),
        ] {
            ui.resize(width, height);
            let surface = ui.node(SURFACE).unwrap().bounds;
            assert_eq!(
                (surface.width, surface.height),
                size(
                    &ui.model().boards,
                    Rect {
                        width,
                        height,
                        ..Default::default()
                    }
                )
            );
            assert!(surface.height >= 100.);
            let commands = ui.node("board-tools").unwrap();
            assert_eq!(commands.control.name(), "Commands");
            if cfg!(target_os = "macos") && (600.0..996.0).contains(&width) {
                assert_eq!(commands.bounds.width, 28.);
                assert!(ui.node("board-new").unwrap().bounds.width >= 106.);
            } else {
                assert!(commands.bounds.width >= 75.);
            }
            assert!(ui.node("board-status").is_some());
            assert!(ui.node("board-title").is_some());
        }
    }
}

#[test]
fn tool_navigation_obeys_access_and_canvas_announces_selection() {
    let mut ui = Session::new(board(true), 1200., 640.);
    assert!(ui.input("board-select", Input::Down));
    assert_eq!(ui.take_focus(), Some("board-hand"));
    assert!(ui.character('r', Some("board-hand")));
    assert!(matches!(
        ui.model().last,
        Some(Command::Run(BoardCommand::Tool(BoardTool::Rectangle)))
    ));
    assert!(ui
        .node(SURFACE)
        .unwrap()
        .control
        .name()
        .contains("1 selected: N0"));
    let mut frozen = Session::new(board(false), 700., 500.);
    assert_eq!(
        frozen.node("board-status").unwrap().control.name(),
        "Read only"
    );
    assert!(frozen.input("board-hand", Input::Activate));
    assert!(!frozen.input("board-rectangle", Input::Activate));
    assert!(!frozen.character('i', Some("board-select")));
    assert!(frozen.input("board-tools", Input::Activate));
    assert!(frozen.input("board-fit", Input::Activate));
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_selection_controls_require_a_writable_shape() {
    for writable in [false, true] {
        let mut ui = Session::new(board(writable), 1200., 800.);
        for width in [1200., 610., 320.] {
            ui.resize(width, 570.);
            for key in ["board-edit", "board-connect", "board-link"] {
                assert!(ui.node(key).unwrap().bounds.width >= 50.);
                assert_eq!(ui.input(key, Input::Activate), writable, "{key}");
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_font_and_sharing_follow_the_current_board() {
    for writable in [false, true] {
        let mut ui = Session::new(board(writable), 1200., 700.);
        let peel::Control::Canvas {
            drawing: Some(layer),
            ..
        } = &ui.node(SURFACE).unwrap().control
        else {
            panic!()
        };
        assert!(layer.font == appearance::theme().body.font);
        for width in [1200., 834., 610., 600.] {
            ui.resize(width, 570.);
            let button = ui.node("board-share").unwrap();
            let natural = bruhs_ui::controls::Controls::small_width(button.control.name(), false);
            assert!(button.bounds.width >= f64::from(natural));
            assert!(button.bounds.x + button.bounds.width <= width);
            assert_eq!(ui.input("board-share", Input::Activate), writable);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn occupied_board_explains_why_the_canvas_is_read_only_and_offers_no_retry() {
    for width in [1200., 610., 392.] {
        let ui = Session::new(board(false), width, 570.);
        assert_eq!(ui.node("board-status").unwrap().control.name(), "Read only");
        assert!(
            ui.node(SURFACE)
                .unwrap()
                .control
                .name()
                .contains("Another window owns this board"),
            "The canvas hides why the board is read only"
        );
        if width >= 582. {
            assert_eq!(
                ui.node("board-revision").unwrap().control.name(),
                "Another window owns this board"
            );
        }
        assert!(ui.node("board-retry-save").is_none());
    }
}
