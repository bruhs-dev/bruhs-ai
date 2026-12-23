use super::*;
use peel::{Input, Session};
use std::sync::Mutex;

#[cfg(target_os = "macos")]
mod recovery;

const FIRST: &str = "/fixture/first";
const SECOND: &str = "/fixture/second";

#[derive(Default)]
struct Memory {
    boards: BTreeMap<String, PortableBoard>,
    attempts: Vec<u64>,
    lists: Vec<String>,
    checked: Vec<Vec<board::Source>>,
    source_result: Option<Vec<board::Source>>,
    refuse_save: bool,
    refuse_copy: bool,
}

#[derive(Clone, Default)]
struct Store(Arc<Mutex<Memory>>);

struct Writer {
    store: Store,
    id: String,
}

impl BoardSave for Writer {
    fn put_asset(&self, _: &board::Asset, _: &board::AssetPayload) -> Result<(), String> {
        panic!("unexpected asset write")
    }

    fn save(&self, document: Arc<BoardDocument>) -> Result<(), String> {
        let mut db = self.store.0.lock().unwrap();
        assert_eq!(document.id, self.id);
        assert_eq!(
            document.project_path,
            db.boards[&self.id].board.project_path
        );
        db.attempts.push(document.revision);
        if db.refuse_save {
            return Err("Synthetic save failure".into());
        }
        db.boards
            .get_mut(&self.id)
            .unwrap()
            .board
            .clone_from(&document);
        drop(db);
        Ok(())
    }
}

impl BoardStorage for Store {
    fn check_sources(
        &self,
        project: &str,
        sources: Vec<board::Source>,
    ) -> Result<Vec<board::Source>, String> {
        assert_eq!(project, FIRST);
        let mut db = self.0.lock().unwrap();
        db.checked.push(sources.clone());
        Ok(db.source_result.take().unwrap_or(sources))
    }

    fn list(&self, project: &str) -> Result<Vec<BoardSummary>, String> {
        let mut db = self.0.lock().unwrap();
        db.lists.push(project.to_owned());
        Ok(db
            .boards
            .values()
            .filter(|data| data.board.project_path == project)
            .map(|data| data.board.summary())
            .collect())
    }

    fn open(&self, project: &str, id: &str) -> Result<OpenedBoard, String> {
        let data = self
            .0
            .lock()
            .unwrap()
            .boards
            .get(id)
            .cloned()
            .ok_or("Board removed")?;
        assert_eq!(project, data.board.project_path);
        Ok(OpenedBoard {
            data: Arc::new(data),
            writer: Some(Arc::new(Writer {
                store: self.clone(),
                id: id.to_owned(),
            })),
        })
    }

    fn create(&self, project: &str, board: PortableBoard) -> Result<OpenedBoard, String> {
        assert_eq!(project, board.board.project_path);
        let id = board.board.id.clone();
        {
            let mut db = self.0.lock().unwrap();
            if db.refuse_copy {
                return Err("Synthetic copy failure".into());
            }
            assert!(db.boards.insert(id.clone(), board).is_none());
            drop(db);
        }
        self.open(project, &id)
    }
}

fn finish(ui: &mut Session<Sidebar>) {
    let mut jobs = ui
        .take_requests()
        .into_iter()
        .filter(|j| j.delay().is_none());
    let result = jobs.next().expect("expected board work").run().unwrap();
    assert!(jobs.next().is_none());
    assert!(ui.complete(result));
}

fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

fn launch(ui: &mut Session<Sidebar>) {
    press(ui, "apps");
    assert!(ui.input("apps-list", Input::Open(8)));
}

fn open() -> (Session<Sidebar>, Store) {
    with_sources(Vec::new())
}

fn with_sources(sources: Vec<board::Source>) -> (Session<Sidebar>, Store) {
    let store = Store::default();
    let mut initial = BoardDocument::empty(
        bruhs_models::Uuid::new_v4().to_string(),
        FIRST.into(),
        "Original".into(),
        1,
    );
    initial.agent_read = true;
    for source in sources {
        initial.sources.insert(source.id.clone(), source);
    }
    {
        let mut db = store.0.lock().unwrap();
        db.boards.insert(
            initial.id.clone(),
            PortableBoard {
                board: initial,
                payloads: BTreeMap::new(),
            },
        );
        db.refuse_save = true;
    }
    let mut model = Sidebar::fixture();
    for (thread, path) in [("thread-0", FIRST), ("thread-4", SECOND)] {
        let entry = model.threads.get_mut(thread).unwrap();
        entry.project = Some(model.projects.len());
        entry.reply.set_project_path(Some(path.into()));
        model.projects.push(crate::projects::Project {
            name: thread.into(),
            path: path.into(),
        });
    }
    let first_project = model.threads["thread-0"].project;
    let same_project = model.threads.get_mut("thread-8").unwrap();
    same_project.project = first_project;
    same_project.reply.set_project_path(Some(FIRST.into()));
    model.dock.boards.storage = Some(Arc::new(store.clone()));
    let mut ui = Session::new(model, 1200., 820.);
    launch(&mut ui);
    finish(&mut ui);
    press(&mut ui, "board-list");
    finish(&mut ui);
    assert!(ui.node(SURFACE).is_some());
    (ui, store)
}

fn document(ui: &Session<Sidebar>) -> &BoardDocument {
    let seat = ui.model().dock.boards.seat.as_ref().unwrap();
    seat.input.editor.document()
}

fn draw(ui: &mut Session<Sidebar>, x: f64) {
    press(ui, "board-rectangle");
    for event in [
        DrawEvent::Press {
            x,
            y: 32.,
            shift: false,
            pan: false,
            clicks: 1,
        },
        DrawEvent::Drag { x: x + 40., y: 80. },
        DrawEvent::Release { x: x + 48., y: 88. },
    ] {
        ui.dispatch(edit(Command::Draw(event)));
    }
}

fn command(ui: &mut Session<Sidebar>, op: Op) {
    press(ui, "board-tools");
    assert!(ui.input("board-command-search", Input::Edit(op.label().into())));
    press(ui, "board-command-search");
}

fn failed() -> (Session<Sidebar>, Store) {
    let (mut ui, store) = open();
    draw(&mut ui, 32.);
    assert!(!ui.input("board-back", Input::Activate));
    finish(&mut ui);
    assert!(ui.model().dock.boards.fault.is_some());
    assert_eq!(document(&ui).revision, 1);
    assert_eq!(store.0.lock().unwrap().attempts, [1]);
    assert_eq!(ui.node("board-status").unwrap().control.name(), "Unsaved");
    (ui, store)
}

#[test]
fn whiteboard_retry_requires_explicit_action_and_persists_the_latest_edit() {
    let (mut ui, store) = failed();
    draw(&mut ui, 192.);
    assert_eq!(document(&ui).revision, 2);
    assert!(ui.model().dock.boards.fault.is_some());
    assert!(ui.take_requests().into_iter().all(|j| j.delay().is_some()));
    assert!(!ui.input("board-back", Input::Activate));
    let latest = document(&ui).clone();
    for op in [Op::NewBoard, Op::AllBoards] {
        ui.dispatch(edit(Command::Run(Tool::Action(op))));
        assert!(!ui.model().dock.boards.busy);
        assert_eq!(document(&ui), &latest);
    }
    store.0.lock().unwrap().refuse_save = false;
    command(&mut ui, Op::Save);
    assert!(!ui.input("board-back", Input::Activate));
    finish(&mut ui);
    assert!(ui.model().dock.boards.fault.is_none());
    assert!(ui.model().dock.boards.can_replace());
    assert_eq!(ui.node("board-status").unwrap().control.name(), "Saved");
    let db = store.0.lock().unwrap();
    assert_eq!(db.attempts, [1, 2]);
    assert_eq!(db.boards[&latest.id].board, latest);
}

#[test]
fn whiteboard_failed_save_copy_preserves_the_original_until_a_private_copy_succeeds() {
    let (mut ui, store) = failed();
    let dirty = document(&ui).clone();
    store.0.lock().unwrap().refuse_copy = true;
    command(&mut ui, Op::SaveCopy);
    finish(&mut ui);
    assert!(ui.model().dock.boards.fault.is_some());
    assert!(!ui.model().dock.boards.can_replace());
    assert_eq!(document(&ui), &dirty);
    store.0.lock().unwrap().refuse_copy = false;
    command(&mut ui, Op::SaveCopy);
    finish(&mut ui);
    let recovered = document(&ui);
    assert_ne!(recovered.id, dirty.id);
    assert_eq!(recovered.project_path, FIRST);
    assert_eq!(recovered.shapes, dirty.shapes);
    assert!(!recovered.agent_read);
    assert!(ui.model().dock.boards.fault.is_none());
    assert!(ui.model().dock.boards.can_replace());
    let db = store.0.lock().unwrap();
    assert_eq!(db.attempts, [1]);
    assert_eq!(db.boards.len(), 2);
    assert_eq!(&db.boards[&recovered.id].board, recovered);
    let original = db.boards[&dirty.id].board.clone();
    drop(db);
    assert!(original.shapes.is_empty());
    assert!(original.agent_read);
}

#[test]
fn whiteboard_switching_chat_projects_cannot_replace_an_unsaved_board() {
    let (mut ui, store) = failed();
    let dirty = document(&ui).clone();
    press(&mut ui, "board-chat");
    ui.dispatch(Action::Open(4));
    assert_eq!(ui.model().current, "thread-4");
    launch(&mut ui);
    assert_eq!(ui.model().dock.boards.project, FIRST);
    assert_eq!(document(&ui), &dirty);
    assert!(ui.model().dock.boards.fault.is_some());
    assert_eq!(store.0.lock().unwrap().lists, [FIRST]);
    assert!(ui.node(SURFACE).is_none());
    assert!(ui.node("board-tools").is_none());
    assert_eq!(ui.take_focus(), Some("board-chat"));
    press(&mut ui, "board-chat");
    ui.dispatch(Action::Open(0));
    launch(&mut ui);
    assert!(ui.node(SURFACE).is_some());
    assert_eq!(document(&ui), &dirty);
    store.0.lock().unwrap().refuse_save = false;
    command(&mut ui, Op::Save);
    finish(&mut ui);
    press(&mut ui, "board-chat");
    ui.dispatch(Action::Open(4));
    launch(&mut ui);
    finish(&mut ui);
    assert_eq!(ui.model().dock.boards.project, SECOND);
    assert!(ui.model().dock.boards.seat.is_none());
    let db = store.0.lock().unwrap();
    assert_eq!(db.lists, [FIRST, SECOND]);
    assert_eq!(db.boards[&dirty.id].board, dirty);
}

#[test]
fn clipboard_paste_uses_snapshot_and_retains_drawing_during_save() {
    let (mut ui, store) = open();
    store.0.lock().unwrap().refuse_save = false;
    let text = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let write = text.clone();
    ui.set_clipboard_writer(move |s| {
        *write.borrow_mut() = s.into();
        true
    });
    ui.set_clipboard_reader(move || Some(text.borrow().clone()));
    draw(&mut ui, 32.);
    let retained = ui
        .model()
        .dock
        .boards
        .seat
        .as_ref()
        .unwrap()
        .drawing
        .as_ref()
        .unwrap()
        .items
        .clone();
    finish(&mut ui);
    assert!(Arc::ptr_eq(
        &retained,
        &ui.model()
            .dock
            .boards
            .seat
            .as_ref()
            .unwrap()
            .drawing
            .as_ref()
            .unwrap()
            .items
    ));
    command(&mut ui, Op::SelectAll);
    command(&mut ui, Op::Copy);
    command(&mut ui, Op::Paste);
    finish(&mut ui);
    assert_eq!(document(&ui).shapes.len(), 2);
    press(&mut ui, "board-chat");
    finish(&mut ui);
    assert!(ui.node(SURFACE).is_none());
    assert_eq!(store.0.lock().unwrap().attempts, [1, 2]);
    launch(&mut ui);
    assert_eq!(document(&ui).shapes.len(), 2);
}

#[cfg(target_os = "macos")]
#[test]
fn file_dialog_roundtrip_creates_a_private_copy_only_after_confirmation() {
    let (mut ui, store) = open();
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("copy.bruhs-board.json");
    command(&mut ui, Op::ExportJson);
    let prompt = ui.take_file_prompt().unwrap();
    assert_eq!(
        prompt.suggested_name.as_deref(),
        Some("whiteboard.bruhs-board.json")
    );
    assert!(ui.complete(prompt.finish(Ok(vec![path.clone()])).unwrap()));
    finish(&mut ui);
    assert!(path.is_file());
    let original = document(&ui).clone();
    for accept in [false, true] {
        command(&mut ui, Op::Import);
        let prompt = ui.take_file_prompt().unwrap();
        assert_eq!(prompt.suggested_name, None);
        assert!(ui.complete(prompt.finish(Ok(vec![path.clone()])).unwrap()));
        finish(&mut ui);
        assert_eq!(ui.take_focus(), Some("board-import-cancel"));
        #[cfg(target_os = "macos")]
        assert!(ui.node("board-import-preview").is_some());
        assert_eq!(&original, document(&ui));
        assert_eq!(store.0.lock().unwrap().boards.len(), 1);
        if accept {
            press(&mut ui, "board-import-accept");
            finish(&mut ui);
        } else {
            press(&mut ui, "board-import-cancel");
            assert!(!ui.model().dock.boards.editing());
        }
    }
    assert_ne!(document(&ui).id, original.id);
    assert!(!document(&ui).agent_read);
    assert_eq!(store.0.lock().unwrap().boards.len(), 2);
}

fn thread_link(id: &str) -> board::BoardLink {
    board::BoardLink::Thread { id: id.into() }
}

fn linked() -> (Session<Sidebar>, Store) {
    let (mut ui, store) = open();
    store.0.lock().unwrap().refuse_save = false;
    draw(&mut ui, 32.);
    finish(&mut ui);
    for target in ["thread-4", "thread-8"] {
        command(&mut ui, Op::Link);
        assert_eq!(ui.take_focus(), Some("board-link-types"));
        assert!(ui.input("board-link-types", Input::Down));
        press(&mut ui, "board-link-types");
        assert_eq!(ui.take_focus(), Some("board-dialog-field"));
        assert!(ui.input("board-dialog-field", Input::Edit(target.into())));
        press(&mut ui, "board-dialog-field");
        assert_eq!(ui.take_focus(), Some(SURFACE));
        finish(&mut ui);
    }
    let doc = document(&ui);
    assert_eq!(
        doc.shapes.values().next().unwrap().links,
        [thread_link("thread-4"), thread_link("thread-8")]
    );
    let db = store.0.lock().unwrap();
    assert_eq!(db.attempts, [1, 2, 3]);
    assert_eq!(&db.boards[&doc.id].board, doc);
    drop(db);
    (ui, store)
}

fn list_actions(ui: &Session<Sidebar>, list: Key) -> BTreeMap<u64, Action> {
    let peel::Control::List { rows, activate, .. } = &ui.node(list).unwrap().control else {
        panic!("expected list")
    };
    rows.items()
        .iter()
        .map(|row| (row.id, activate(row.id)))
        .collect()
}

fn target_id(ui: &Session<Sidebar>, thread: &str) -> u64 {
    let peel::Control::List { rows, .. } = &ui.node("board-link-list").unwrap().control else {
        panic!("expected selection links")
    };
    let label = thread_link(thread).label();
    rows.items()
        .iter()
        .find(|item| item.label.as_ref() == label)
        .unwrap()
        .id
}

#[test]
fn whiteboard_link_targets_save_and_open_only_the_chosen_project_thread() {
    let (mut ui, store) = linked();
    press(&mut ui, "board-links");
    assert_eq!(ui.take_focus(), Some("board-link-list"));
    let old = target_id(&ui, "thread-8");
    let delayed = list_actions(&ui, "board-link-list").remove(&old).unwrap();
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert_eq!(ui.model().current, "thread-0");
    press(&mut ui, "board-links");
    assert_ne!(old, target_id(&ui, "thread-8"));
    assert!(!ui.input("board-link-list", Input::Open(old)));
    ui.dispatch(delayed);
    assert!(ui.node("board-link-list").is_some());
    let other = target_id(&ui, "thread-4");
    assert!(ui.input("board-link-list", Input::Open(other)));
    assert_eq!(ui.model().current, "thread-0");
    assert!(ui.node("board-notice").is_some());
    assert_eq!(ui.take_focus(), Some(SURFACE));
    press(&mut ui, "board-links");
    let target = target_id(&ui, "thread-8");
    assert!(ui.input("board-link-list", Input::Open(target)));
    assert_eq!(ui.model().current, "thread-8");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node(SURFACE).is_none());
    assert_eq!(store.0.lock().unwrap().attempts, [1, 2, 3]);
}

#[test]
fn whiteboard_delayed_link_click_cannot_execute_a_command_in_another_dialog() {
    let (mut ui, _) = linked();
    press(&mut ui, "board-links");
    let id = target_id(&ui, "thread-8");
    let delayed = list_actions(&ui, "board-link-list").remove(&id).unwrap();
    press(&mut ui, "board-dialog-cancel");
    press(&mut ui, "board-tools");
    let mut commands = list_actions(&ui, "board-commands");
    ui.dispatch(delayed);
    assert!(
        ui.node("board-commands").is_some(),
        "a cancelled link click ran a board command"
    );
    assert!(ui.dismiss_dialog());
    press(&mut ui, "board-links");
    if let Some(stale_command) = commands.remove(&target_id(&ui, "thread-8")) {
        ui.dispatch(stale_command);
    }
    assert!(ui.node("board-link-list").is_some());
    assert_eq!(ui.model().current, "thread-0");
}

#[test]
fn whiteboard_leaves_unbound_shortcuts_to_the_window() {
    let (mut ui, _) = linked();
    let shortcut = |key: &str| DrawEvent::Key {
        key: key.into(),
        primary: true,
        shift: false,
    };
    assert!(!ui.draw_input(SURFACE, shortcut("f")));
    assert!(ui.draw_input(SURFACE, shortcut("k")));
    assert!(ui.node("board-commands").is_some());
}

#[test]
fn whiteboard_link_activation_rechecks_the_selected_shape() {
    let (mut ui, _) = linked();
    press(&mut ui, "board-select");
    for input in [
        DrawEvent::Press {
            x: 420.,
            y: 180.,
            shift: false,
            pan: false,
            clicks: 1,
        },
        DrawEvent::Release { x: 420., y: 180. },
    ] {
        assert!(ui.draw_input(SURFACE, input));
    }
    assert!(ui.node("board-links").is_none());
    ui.dispatch(edit(Command::Follow(thread_link("thread-8"))));
    assert!(ui.node(SURFACE).is_some());
    assert_eq!(ui.model().current, "thread-0");
}

fn source(id: &str, stale: bool) -> board::Source {
    board::Source {
        id: id.into(),
        path: format!("docs/{id}.mmd"),
        sha256: "ab".repeat(32),
        mermaid: Some("flowchart TB\nA --> B".into()),
        stale,
    }
}

#[test]
fn whiteboard_source_check_saves_only_changed_stale_flags_in_one_revision() {
    let original = [source("first", false), source("second", true)];
    let (mut ui, store) = with_sources(original.to_vec());
    store.0.lock().unwrap().refuse_save = false;
    draw(&mut ui, 32.);
    finish(&mut ui);
    let mut expected = document(&ui).clone();
    command(&mut ui, Op::RefreshSources);
    assert!(ui.model().dock.boards.busy);
    finish(&mut ui);
    assert_eq!(document(&ui), &expected);
    assert!(ui.take_requests().is_empty());
    assert_eq!(store.0.lock().unwrap().attempts, [1]);
    let mut drifted = source("first", true);
    drifted.path = "another.mmd".into();
    drifted.sha256 = "cd".repeat(32);
    drifted.mermaid = None;
    store.0.lock().unwrap().source_result = Some(vec![source("second", false), drifted]);
    command(&mut ui, Op::RefreshSources);
    finish(&mut ui);
    expected.revision += 1;
    expected.updated_at_ms = document(&ui).updated_at_ms;
    expected.sources.get_mut("first").unwrap().stale = true;
    expected.sources.get_mut("second").unwrap().stale = false;
    assert_eq!(document(&ui), &expected);
    finish(&mut ui);
    assert!(ui.model().dock.boards.can_replace());
    let db = store.0.lock().unwrap();
    assert_eq!(db.checked, [original.to_vec(), original.to_vec()]);
    assert_eq!(db.attempts, [1, 2]);
    assert_eq!(db.boards[&expected.id].board, expected);
}

#[test]
fn whiteboard_source_check_rejects_wrong_revision_board_and_unknown_source_without_partial_edits() {
    let (mut ui, store) = with_sources(vec![source("first", false)]);
    store.0.lock().unwrap().refuse_save = false;
    let previous = document(&ui).revision;
    draw(&mut ui, 32.);
    finish(&mut ui);
    let before = document(&ui).clone();
    for (id, revision) in [
        (before.id.clone(), previous),
        (bruhs_models::Uuid::new_v4().to_string(), before.revision),
    ] {
        let result = jobs::ResultData::Sources(id, revision, vec![source("first", true)]);
        ui.dispatch(edit(Command::Finished(Ok(Arc::new(result)))));
        assert_eq!(document(&ui), &before);
        assert!(ui.node("board-notice").is_some());
        assert!(ui.take_requests().is_empty());
    }
    store.0.lock().unwrap().source_result =
        Some(vec![source("first", true), source("missing", true)]);
    command(&mut ui, Op::RefreshSources);
    finish(&mut ui);
    assert_eq!(document(&ui), &before);
    assert!(ui.node("board-notice").is_some());
    assert!(ui.take_requests().is_empty());
    assert_eq!(store.0.lock().unwrap().attempts, [1]);
}

#[test]
fn apple_palette_whiteboards_reopens_the_current_board_without_reloading() {
    let (mut ui, store) = open();
    let lists = store.0.lock().unwrap().lists.clone();
    press(&mut ui, "board-chat");
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Whiteboards".into())));
    assert!(
        ui.input("command-query", Input::Activate),
        "missing palette destination Whiteboards"
    );
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert!(ui.node(SURFACE).is_some());
    assert_eq!(store.0.lock().unwrap().lists, lists);
}

#[test]
fn apple_palette_create_whiteboard_uses_the_active_project_once() {
    let (mut ui, store) = open();
    let first = document(&ui).clone();
    press(&mut ui, "board-chat");
    ui.dispatch(Action::Open(4));
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    let palette = Shortcut::character('k', false, false);
    assert!(ui.shortcut(palette, Some("draft")));
    assert!(ui.input("command-query", Input::Edit("New whiteboard".into())));
    assert!(
        ui.input("command-query", Input::Activate),
        "missing palette action New whiteboard"
    );
    assert!(ui.model().dock.boards.busy);
    assert!(ui.shortcut(palette, Some("board-chat")));
    assert!(ui.input("command-query", Input::Edit("New whiteboard".into())));
    assert!(ui.node("command-empty").is_some());
    assert!(ui.input("command-query", Input::Cancel));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(SURFACE));
    let board = document(&ui);
    assert_eq!(board.title, "Untitled board");
    assert_eq!(board.project_path, SECOND);
    assert!(board.shapes.is_empty());
    assert!(!board.agent_read);
    let db = store.0.lock().unwrap();
    assert_eq!(db.lists, [FIRST]);
    assert_eq!(db.boards.len(), 2);
    assert_eq!(&db.boards[&board.id].board, board);
    assert_eq!(db.boards[&first.id].board, first);
    drop(db);
    press(&mut ui, "board-chat");
    assert_eq!(ui.model().threads["thread-4"].draft, "keep 🍊");
}

#[test]
fn apple_palette_create_whiteboard_requires_a_stable_project_and_saved_edits() {
    let palette = Shortcut::character('k', false, false);
    let query = |ui: &mut Session<Sidebar>| {
        assert!(ui.shortcut(palette, Some("draft")));
        assert!(ui.input("command-query", Input::Edit("New whiteboard".into())));
    };

    let mut model = Sidebar::fixture();
    model.dock.boards.storage = Some(Arc::new(Store::default()));
    model.threads.get_mut(&model.current).unwrap().project = None;
    let mut ui = Session::new(model, 1280., 740.);
    query(&mut ui);
    assert!(ui.node("command-empty").is_some());
    assert!(ui.input("command-query", Input::Edit("Whiteboards".into())));
    assert!(ui.node("command-results").is_some());

    let (mut ui, store) = open();
    press(&mut ui, "board-chat");
    query(&mut ui);
    assert!(ui.node("command-results").is_some());
    ui.dispatch(Action::Open(4));
    assert_eq!(ui.model().current, "thread-4");
    press(&mut ui, "command-query");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(!ui.model().dock.boards.busy);
    assert_eq!(store.0.lock().unwrap().boards.len(), 1);

    let (mut ui, store) = failed();
    let dirty = document(&ui).clone();
    press(&mut ui, "board-chat");
    for key in [0, 4] {
        ui.dispatch(Action::Open(key));
        query(&mut ui);
        assert!(ui.node("command-empty").is_some());
        assert!(!ui.input("command-query", Input::Activate));
        assert!(ui.input("command-query", Input::Cancel));
        assert_eq!(document(&ui), &dirty);
    }
    assert_eq!(store.0.lock().unwrap().boards.len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_whiteboards_project_selection_reopens_the_active_board_and_keeps_the_chat() {
    let (mut ui, store) = open();
    let current = document(&ui).clone();
    assert!(
        ui.input("board-choose-project", Input::Activate),
        "Whiteboards needs a project chooser on the board"
    );
    let chooser = ui.take_file_prompt().unwrap();
    assert!(chooser.folder);
    assert!(ui.complete(chooser.finish(Ok(vec![])).unwrap()));
    assert_eq!(document(&ui), &current);
    assert_eq!(ui.take_focus(), Some(SURFACE));

    let root = bruhs_os::temp::tempdir().unwrap();
    let project = root.path().canonicalize().unwrap();
    press(&mut ui, "board-choose-project");
    let chooser = ui.take_file_prompt().unwrap();
    assert!(ui.complete(chooser.finish(Ok(vec![project.clone()])).unwrap()));
    finish(&mut ui);
    finish(&mut ui);
    assert_eq!(ui.model().dock.boards.project, project.to_str().unwrap());
    assert!(ui.node("board-empty-new").is_some());
    press(&mut ui, "board-empty-new");
    finish(&mut ui);
    let created = document(&ui).clone();
    assert_eq!(created.project_path, project.to_str().unwrap());
    assert_ne!(created.id, current.id);
    assert_eq!(ui.model().threads["thread-0"].reply.project_path(), FIRST);
    press(&mut ui, "board-chat");
    launch(&mut ui);
    assert_eq!(document(&ui), &created);
    press(&mut ui, "board-chat");
    ui.dispatch(Action::Open(8));
    launch(&mut ui);
    finish(&mut ui);
    assert_eq!(document(&ui), &current);
    assert_eq!(store.0.lock().unwrap().boards.len(), 2);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_whiteboards_refuses_a_different_board_returned_by_the_project_store() {
    let (mut ui, store) = open();
    let current = document(&ui).clone();
    press(&mut ui, "board-back");
    finish(&mut ui);
    let different = bruhs_models::Uuid::new_v4().to_string();
    store
        .0
        .lock()
        .unwrap()
        .boards
        .get_mut(&current.id)
        .unwrap()
        .board
        .id = different;
    press(&mut ui, "board-list");
    finish(&mut ui);
    assert!(
        ui.node(SURFACE).is_none(),
        "Whiteboards must verify the selected board ID"
    );
    assert!(ui.node("board-notice").is_some());
    assert_eq!(ui.take_focus(), Some("board-list"));
}

#[cfg(target_os = "macos")]
#[test]
fn apple_whiteboards_empty_chat_offers_local_folder_and_ignores_a_late_selection() {
    let store = Store::default();
    let mut model = Sidebar::fixture();
    model.threads.get_mut(&model.current).unwrap().project = None;
    model.dock.boards.storage = Some(Arc::new(store.clone()));
    let mut ui = Session::new(model, 610., 570.);
    launch(&mut ui);
    assert!(
        ui.node("board-choose-project").is_some(),
        "Whiteboards must offer a folder on an empty chat"
    );
    assert_eq!(ui.take_focus(), Some("board-choose-project"));
    assert!(!ui.input("board-new", Input::Activate));
    press(&mut ui, "board-choose-project");
    let prompt = ui.take_file_prompt().unwrap();
    let temp = bruhs_os::temp::tempdir().unwrap();
    press(&mut ui, "board-chat");
    press(&mut ui, "back");
    launch(&mut ui);
    if let Some(done) = prompt.finish(Ok(vec![temp.path().to_owned()])) {
        ui.complete(done);
    }
    assert!(ui.model().dock.boards.project.is_empty());
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|job| job.delay().is_some()));
    assert!(store.0.lock().unwrap().lists.is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn apple_whiteboards_file_menu_filters_to_portable_actions_and_returns_to_canvas() {
    let (mut ui, _) = open();
    let original = document(&ui).clone();
    ui.resize(610., 570.);
    assert!(
        ui.input("board-file", Input::Activate),
        "Whiteboards needs its board file actions"
    );
    assert_eq!(ui.take_focus(), Some("board-command-search"));
    let peel::Control::List { rows, .. } = &ui.node("board-commands").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), Op::FILE_ACTIONS.len());
    for op in Op::FILE_ACTIONS {
        assert!(
            rows.items().iter().any(|r| r.label.as_ref() == op.label()),
            "{}",
            op.label()
        );
    }
    assert!(ui.input("board-command-search", Input::Edit("Import Mermaid".into())));
    press(&mut ui, "board-command-search");
    assert_eq!(ui.take_focus(), Some("board-dialog-editor"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert_eq!(document(&ui), &original);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_whiteboards_save_failure_and_late_folder_validation_cannot_move_the_board() {
    let (mut ui, store) = failed();
    let unsaved = document(&ui).clone();
    assert!(!ui.input("board-choose-project", Input::Activate));
    assert!(ui.take_file_prompt().is_none());
    assert_eq!(document(&ui), &unsaved);
    assert_eq!(store.0.lock().unwrap().attempts, [1]);
    let (mut ui, store) = open();
    let original = document(&ui).clone();
    press(&mut ui, "board-chat");
    assert!(ui.input("draft", Input::Edit("Private draft".into())));
    launch(&mut ui);
    let root = bruhs_os::temp::tempdir().unwrap();
    let file = root.path().join("not-a-project");
    std::fs::write(&file, b"").unwrap();
    press(&mut ui, "board-choose-project");
    let chooser = ui.take_file_prompt().unwrap();
    assert!(ui.complete(chooser.finish(Ok(vec![file])).unwrap()));
    finish(&mut ui);
    assert_eq!(document(&ui), &original);
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert_eq!(store.0.lock().unwrap().lists, [FIRST]);
    press(&mut ui, "board-choose-project");
    let chooser = ui.take_file_prompt().unwrap();
    assert!(ui.complete(chooser.finish(Ok(vec![root.path().to_owned()])).unwrap()));
    let result = ui
        .take_requests()
        .into_iter()
        .find(|job| job.delay().is_none())
        .unwrap()
        .run()
        .unwrap();
    press(&mut ui, "board-chat");
    assert_eq!(ui.model().threads["thread-0"].draft, "Private draft");
    launch(&mut ui);
    let _ = ui.complete(result);
    assert_eq!(document(&ui), &original);
    assert_eq!(ui.model().threads["thread-0"].draft, "Private draft");
    assert_eq!(ui.model().threads["thread-0"].reply.project_path(), FIRST);
    assert_eq!(store.0.lock().unwrap().lists, [FIRST]);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_whiteboards_return_to_a_removed_board_shows_the_current_catalog() {
    let (mut ui, store) = open();
    let current = document(&ui).clone();
    press(&mut ui, "board-chat");
    ui.dispatch(Action::Open(4));
    launch(&mut ui);
    finish(&mut ui);
    assert_eq!(ui.model().dock.boards.project, SECOND);
    store.0.lock().unwrap().boards.remove(&current.id);
    press(&mut ui, "board-chat");
    ui.dispatch(Action::Open(0));
    launch(&mut ui);
    finish(&mut ui);
    assert_eq!(ui.model().dock.boards.project, FIRST);
    assert!(ui.node(SURFACE).is_none());
    assert!(ui
        .node("board-notice")
        .unwrap()
        .control
        .name()
        .contains("unavailable"));
    assert_eq!(ui.take_focus(), Some("board-new"));
    assert_eq!(store.0.lock().unwrap().lists, [FIRST, SECOND, FIRST]);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_whiteboards_library_restores_each_saved_kind_and_protects_unsaved_editors() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    let note = bruhs_models::KnowledgeDocument::new("Citrus", "Orchard plan", 1);
    let mut clip =
        bruhs_models::SourceClip::new("Weather", "https://forecast.invalid", "Forecast", 2);
    clip.id.clone_from(&note.id);
    let bytes = serde_json::to_vec(
        &serde_json::json!({"threads":[],"knowledge_documents":[note],"source_clips":[clip]}),
    )
    .unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.clone());
    model.dock.library.writable = true;
    model.dock.boards.storage = Some(Arc::new(Store::default()));
    let thread = model.threads.get_mut("thread-0").unwrap();
    thread.project = Some(model.projects.len());
    thread.reply.set_project_path(Some(FIRST.into()));
    model.projects.push(crate::projects::Project {
        name: "Orchard".into(),
        path: FIRST.into(),
    });
    let grove = model.projects.len() as u64;
    model.projects.push(crate::projects::Project {
        name: "Grove".into(),
        path: SECOND.into(),
    });
    let mut ui = Session::new(model, 1280., 900.);
    press(&mut ui, "apps");
    assert!(ui.input("apps-list", Input::Open(5)));
    finish(&mut ui);
    for (name, key) in [("Citrus", "knowledge-title"), ("Weather", "clip-title")] {
        assert!(ui.input("knowledge-search", Input::Edit(name.into())));
        press(&mut ui, "knowledge-list");
        let inline = cfg!(target_os = "macos");
        let focus = if inline { key } else { "knowledge-detail" };
        assert_eq!(ui.take_focus(), Some(focus));
        assert!(
            ui.input("board-index", Input::Activate),
            "Knowledge must link to Whiteboards"
        );
        finish(&mut ui);
        press(&mut ui, "board-library");
        finish(&mut ui);
        assert_eq!(ui.take_focus(), Some(focus));
        if !inline {
            press(&mut ui, "knowledge-edit");
        }
        let read = |ui: &Session<Sidebar>| match &ui.node(key).unwrap().control {
            peel::Control::Field { value, .. } => value.to_string(),
            _ => panic!("missing title"),
        };
        assert_eq!(read(&ui), name);
        assert!(ui.input(key, Input::Edit("Unsaved title".into())));
        assert!(!ui.input("board-index", Input::Activate));
        assert_eq!(read(&ui), "Unsaved title");
        press(
            &mut ui,
            if inline {
                "knowledge-back"
            } else {
                "knowledge-cancel"
            },
        );
        press(&mut ui, "knowledge-discard");
        if !inline {
            press(&mut ui, "knowledge-back");
        }
        assert!(ui.node("knowledge-search").is_some());
    }
    crate::appearance::tests::check_tab_gap(&ui, "board-library", "knowledge-all");
    press(&mut ui, "knowledge-folder");
    assert!(ui.input("projects", Input::Open(grove)));
    assert_eq!(ui.model().new_board_project(), Some(SECOND));
    ui.resize(540., 640.);
    press(&mut ui, "board-index");
    finish(&mut ui);
    assert_eq!(ui.model().dock.boards.project, SECOND);
    assert_eq!(ui.model().new_board_project(), Some(SECOND));
    press(&mut ui, "board-library");
    finish(&mut ui);
    press(&mut ui, "library-chat");
    assert_eq!(ui.model().new_board_project(), Some(FIRST));
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn whiteboards_without_a_chooser_directs_users_back_to_chat() {
    for project in ["", FIRST] {
        let mut model = Sidebar::fixture();
        model.dock.page = Page::Boards;
        model.dock.boards.project = project.into();
        model.dock.boards.storage = None;
        let mut ui = Session::new(model, 1280., 820.);
        ui.dispatch(edit(Command::Refresh));
        assert_eq!(
            ui.take_focus(),
            Some("board-chat"),
            "Unavailable board storage needs an enabled focus target"
        );
        if project.is_empty() {
            assert_eq!(
                ui.model().dock.boards.notice,
                "Open a project chat to use Whiteboard."
            );
        }
        assert!(!ui.input("board-choose-project", Input::Activate));
        assert!(!ui.input("board-new", Input::Activate));
        assert!(ui.take_file_prompt().is_none());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_mermaid_preview_never_creates_before_explicit_confirmation() {
    let (mut ui, store) = open();
    let original = document(&ui).clone();
    let mut stale = None;
    for accept in [false, true] {
        command(&mut ui, Op::ImportMermaid);
        assert!(ui.input("board-dialog-editor", Input::Edit("unsupported".into())));
        press(&mut ui, "board-dialog-apply");
        assert!(ui.node("board-dialog-error").is_some());
        assert_eq!(store.0.lock().unwrap().boards.len(), 1);
        assert!(ui.input(
            "board-dialog-editor",
            Input::Edit("flowchart LR\n  Browser --> API\n  API --> Database".into())
        ));
        press(&mut ui, "board-dialog-apply");
        if ui.node("board-import-preview").is_none() {
            finish(&mut ui);
        }
        assert!(
            ui.node("board-import-preview").is_some(),
            "Pasted Mermaid must show the diagram before saving"
        );
        assert_eq!(&original, document(&ui));
        assert_eq!(store.0.lock().unwrap().boards.len(), 1);
        assert_eq!(ui.take_focus(), Some("board-import-cancel"));
        if accept {
            ui.dispatch(stale.take().unwrap());
            assert!(ui.node("board-import-preview").is_some());
            press(&mut ui, "board-import-accept");
            finish(&mut ui);
        } else {
            let peel::Control::Button { action, .. } =
                &ui.node("board-import-accept").unwrap().control
            else {
                panic!()
            };
            stale = Some(action.clone());
            press(&mut ui, "board-import-cancel");
            assert_eq!(ui.take_focus(), Some(SURFACE));
        }
    }
    assert_eq!(store.0.lock().unwrap().boards.len(), 2);
    let imported = document(&ui);
    assert_eq!(imported.project_path, FIRST);
    assert_eq!(imported.title, "Mermaid board");
    assert!(!imported.agent_read);
    assert_eq!(imported.shapes.len(), 5);
    assert_eq!(store.0.lock().unwrap().boards[&original.id].board, original);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_selection_edits_connects_and_links_without_moving_the_surface() {
    let (mut ui, store) = open();
    store.0.lock().unwrap().refuse_save = false;
    let mut bounds = ui.node(SURFACE).unwrap().bounds;
    draw(&mut ui, 32.);
    finish(&mut ui);
    bounds.y += 36.;
    bounds.height -= 36.;
    assert_eq!(ui.node(SURFACE).unwrap().bounds, bounds);
    assert!(
        ui.input("board-edit", Input::Activate),
        "A selected shape needs an Edit text action"
    );
    assert_eq!(ui.take_focus(), Some("board-dialog-editor"));
    assert!(ui.input("board-dialog-editor", Input::Edit("Collect".into())));
    press(&mut ui, "board-dialog-apply");
    assert_eq!(ui.take_focus(), Some(SURFACE));
    finish(&mut ui);
    let peel::Control::Button { action, .. } = &ui.node("board-edit").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    press(&mut ui, "board-connect");
    assert!(ui.input("board-dialog-field", Input::Edit("Next".into())));
    press(&mut ui, "board-dialog-field");
    finish(&mut ui);
    assert_eq!(document(&ui).shapes.len(), 3);
    ui.dispatch(stale);
    assert!(ui.node("board-dialog-editor").is_none());
    press(&mut ui, "board-link");
    assert_eq!(ui.take_focus(), Some("board-link-types"));
    assert!(ui.input("board-link-types", Input::Down));
    press(&mut ui, "board-link-types");
    assert!(ui.input("board-dialog-field", Input::Edit("thread-4".into())));
    press(&mut ui, "board-dialog-field");
    finish(&mut ui);
    let shapes = &document(&ui).shapes;
    assert!(shapes
        .values()
        .any(|s| s.text == "Collect" && s.links.is_empty()));
    assert!(shapes
        .values()
        .any(|s| s.text == "Next" && s.links == [thread_link("thread-4")]));
    assert_eq!(ui.node(SURFACE).unwrap().bounds, bounds);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_file_preview_preserves_warnings_and_excludes_stale_confirmations() {
    let (mut ui, store) = open();
    let original = document(&ui).clone();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("legacy.excalidraw");
    std::fs::write(&path,r#"{"type":"excalidraw","version":2,"elements":[{"id":"r","type":"rectangle","width":30,"height":40}]}"#).unwrap();
    command(&mut ui, Op::Import);
    let picker = ui.take_file_prompt().unwrap();
    assert!(ui.complete(picker.finish(Ok(vec![path])).unwrap()));
    finish(&mut ui);
    let Some(preview) = ui.node("board-import-preview") else {
        panic!("Imported files must show the converted shapes")
    };
    assert!(preview.control.name().contains("1 editable shape"));
    assert!(ui.node("board-import-warning").unwrap().bounds.height >= 60.);
    for (width, height) in [(610., 570.), (320., 238.), (1280., 900.)] {
        ui.resize(width, height);
        let area = ui.node("board-import-preview").unwrap().bounds;
        assert!(area.width >= 300. && area.height >= 90.);
        assert!(area.y + area.height <= ui.node("board-import-accept").unwrap().bounds.y);
        assert_eq!(document(&ui), &original);
    }
    let peel::Control::Button { action, .. } = &ui.node("board-import-accept").unwrap().control
    else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.dismiss_dialog());
    ui.dispatch(stale);
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert!(ui.take_requests().into_iter().all(|j| j.delay().is_some()));
    assert_eq!(store.0.lock().unwrap().boards.len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_sharing_requires_the_displayed_board_and_permission() {
    fn event(ui: &Session<Sidebar>, label: &str) -> Action {
        let Some(button) = ui.node("board-share") else {
            panic!("Whiteboard needs an explicit agent sharing action")
        };
        assert_eq!(button.control.name(), label);
        let peel::Control::Button { action, .. } = &button.control else {
            panic!()
        };
        action.clone()
    }
    let (mut ui, store) = open();
    store.0.lock().unwrap().refuse_save = false;
    let id = document(&ui).id.clone();
    let revoke = event(&ui, "Stop agent sharing");
    press(&mut ui, "board-share");
    assert_eq!(ui.take_focus(), Some(SURFACE));
    finish(&mut ui);
    assert!(!store.0.lock().unwrap().boards[&id].board.agent_read);
    ui.dispatch(revoke);
    assert!(!document(&ui).agent_read);
    let old = event(&ui, "Share with agents");
    draw(&mut ui, 32.);
    finish(&mut ui);
    ui.dispatch(old);
    assert!(!document(&ui).agent_read);
    ui.resize(610., 570.);
    press(&mut ui, "board-share");
    finish(&mut ui);
    {
        let db = store.0.lock().unwrap();
        let saved = &db.boards[&id].board;
        assert!(board::shared_board(saved, FIRST).is_ok());
        assert!(board::shared_board(saved, SECOND).is_err());
        drop(db);
    }
    press(&mut ui, "board-undo");
    finish(&mut ui);
    assert!(!document(&ui).agent_read);
    let stale = event(&ui, "Share with agents");
    press(&mut ui, "board-new");
    finish(&mut ui);
    assert_ne!(document(&ui).id, id);
    ui.dispatch(stale);
    assert!(!document(&ui).agent_read);
    assert_eq!(store.0.lock().unwrap().attempts, [1, 2, 3, 4]);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_selection_and_status_rows_keep_hints_and_redo_reachable() {
    let (mut ui, store) = open();
    store.0.lock().unwrap().refuse_save = false;
    ui.resize(610., 570.);
    let area = |ui: &Session<Sidebar>, key| ui.node(key).unwrap().bounds;
    let initial = area(&ui, SURFACE);
    let status = area(&ui, "board-status");
    assert!(
        status.y > area(&ui, "board-share").y,
        "Save status belongs below the drawing tools"
    );
    assert!(status.y + status.height <= initial.y);
    assert!(ui.node("board-redo").is_none());
    draw(&mut ui, 32.);
    finish(&mut ui);
    let selected = area(&ui, SURFACE);
    assert_eq!(selected.y, initial.y + 36.);
    assert_eq!(selected.height, initial.height - 36.);
    assert_eq!(area(&ui, "board-status").y, status.y + 36.);
    assert!(area(&ui, "board-edit").y < area(&ui, "board-status").y);
    press(&mut ui, "board-undo");
    finish(&mut ui);
    assert_eq!(area(&ui, SURFACE), initial);
    assert!(area(&ui, "board-redo").y < initial.y);
    press(&mut ui, "board-redo");
    finish(&mut ui);
    assert_eq!(document(&ui).shapes.len(), 1);
    assert!(ui.node("board-redo").is_none());
    for width in [610., 600., 834., 1200.] {
        ui.resize(width, 570.);
        let surface = area(&ui, SURFACE);
        for (key, label) in [
            ("board-hint-next", "Tab: next shape"),
            ("board-hint-move", "Arrows: move"),
            ("board-hint-connect", "C: connect next"),
            ("board-hint-edit", "Enter: edit"),
            ("board-hint-create", "R then Enter: create"),
        ] {
            let hint = ui.node(key).expect("visible keyboard hint");
            assert_eq!(hint.control.name(), label);
            assert!(hint.bounds.y >= surface.y + surface.height);
            assert!(hint.bounds.x + hint.bounds.width <= width);
            assert!(hint.bounds.y + hint.bounds.height <= 570.);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_retains_the_pressed_shape_during_drag_and_double_click() {
    let (mut ui, store) = open();
    store.0.lock().unwrap().refuse_save = false;
    ui.resize(610., 570.);
    let initial = ui.node(SURFACE).unwrap().bounds;
    draw(&mut ui, 32.);
    finish(&mut ui);
    press(&mut ui, "board-select");
    let pointer = |ui: &mut Session<Sidebar>, event| ui.dispatch(edit(Command::Draw(event)));
    let down = |x, y, clicks| DrawEvent::Press {
        x,
        y,
        shift: false,
        pan: false,
        clicks,
    };
    let up = |x, y| DrawEvent::Release { x, y };
    let clear = |ui: &mut Session<Sidebar>| {
        pointer(ui, down(220., 80., 1));
        pointer(ui, up(220., 80.));
        assert_eq!(ui.node(SURFACE).unwrap().bounds, initial);
    };
    clear(&mut ui);
    pointer(&mut ui, down(40., 42., 1));
    assert_eq!(ui.node(SURFACE).unwrap().bounds, initial);
    pointer(&mut ui, DrawEvent::Drag { x: 72., y: 58. });
    assert_eq!(ui.node(SURFACE).unwrap().bounds, initial);
    pointer(&mut ui, up(72., 58.));
    finish(&mut ui);
    let shape = document(&ui).shapes.values().next().unwrap();
    assert_eq!((shape.rect.x, shape.rect.y), (64., 48.));
    assert_eq!(
        ui.node(SURFACE).unwrap().bounds.y,
        initial.y + 36.,
        "Selection controls appear after the drag"
    );
    clear(&mut ui);
    pointer(&mut ui, down(72., 58., 1));
    pointer(&mut ui, up(72., 58.));
    pointer(&mut ui, down(72., 22., 2));
    assert_eq!(ui.take_focus(), Some("board-dialog-editor"));
    assert!(ui.input("board-dialog-editor", Input::Edit("Moved".into())));
    press(&mut ui, "board-dialog-apply");
    finish(&mut ui);
    assert_eq!(document(&ui).shapes.values().next().unwrap().text, "Moved");
    clear(&mut ui);
    pointer(&mut ui, down(150., 120., 1));
    pointer(&mut ui, DrawEvent::Drag { x: 40., y: 24. });
    assert_eq!(ui.node(SURFACE).unwrap().bounds, initial);
    pointer(&mut ui, up(40., 24.));
    assert_eq!(ui.node(SURFACE).unwrap().bounds.y, initial.y + 36.);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_canvas_toolbar_and_commands_cross_the_sidebar_breakpoints() {
    let (mut ui, _) = open();
    for width in [
        320., 480., 540., 581., 582., 595., 596., 639., 640., 700., 829., 830., 834., 843., 844.,
        1081., 1082., 1239., 1240., 1407., 1408.,
    ] {
        ui.resize(width, 570.);
        let surface = ui.node(SURFACE).unwrap().bounds;
        let command = ui.node("board-tools").unwrap().bounds;
        assert!(
            command.width >= 28. && command.x + command.width <= width,
            "Commands at {width}"
        );
        if surface.width >= 582. {
            for key in [
                "board-select",
                "board-hand",
                "board-rectangle",
                "board-ellipse",
                "board-arrow",
                "board-text",
                "board-note",
                "board-frame",
                "board-draw",
                "board-image",
                "board-fit",
                "board-undo",
                "board-zoom",
                "board-share",
            ] {
                let item = ui
                    .node(key)
                    .unwrap_or_else(|| panic!("{key} missing at {width}"));
                let r = item.bounds;
                assert!(
                    r.x >= surface.x && r.x + r.width <= width && r.height >= 28.,
                    "{key} at {width}: {r:?}"
                );
            }
        }
        press(&mut ui, "board-tools");
        let peel::Control::List { rows, .. } = &ui.node("board-commands").unwrap().control else {
            panic!()
        };
        assert!(rows
            .items()
            .iter()
            .map(|i| i.label.as_ref())
            .eq(Tool::all().map(Tool::label)));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some(SURFACE));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn apple_file_panel_reflows_with_filtered_board_actions() {
    let (mut ui, _) = open();
    let surface = ui.node(SURFACE).unwrap().bounds;
    press(&mut ui, "board-file");
    assert!(
        ui.node("board-file").is_some(),
        "Board files must retain the board header"
    );
    assert_eq!(ui.take_focus(), Some("board-command-search"));
    assert!(ui.dialog_bounds().is_none());
    let list = ui.node("board-commands").unwrap().bounds;
    assert_eq!(list.x, surface.x + 12.);
    assert_eq!(list.width, surface.width - 24.);
    assert_eq!(list.height, 196.);
    let expanded = ui.node(SURFACE).unwrap().bounds;
    assert_eq!(expanded.y, surface.y + 325.);
    assert!(ui.input("board-command-search", Input::Edit("export".into())));
    let exports = ui.node("board-commands").unwrap().bounds;
    assert_eq!(exports.height, 112.);
    assert_eq!(ui.node(SURFACE).unwrap().bounds.y, expanded.y - 84.);
    assert!(ui.input("board-commands", Input::Cancel));
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert_eq!(ui.node(SURFACE).unwrap().bounds, surface);
    let (mut ui, store) = open();
    store.0.lock().unwrap().refuse_save = false;
    ui.resize(610., 570.);
    draw(&mut ui, 32.);
    finish(&mut ui);
    let tools = ui.node("board-select").unwrap().bounds;
    press(&mut ui, "board-file");
    assert_eq!(ui.node("board-select").unwrap().bounds.y, tools.y + 325.);
    assert!(ui.node(SURFACE).is_none());
    let state = ui.node("board-status").unwrap().bounds;
    let hint = ui.node("board-hint-next").unwrap().bounds;
    let create = ui.node("board-hint-create").unwrap().bounds;
    assert!(state.y + state.height <= hint.y);
    assert!(hint.y + hint.height <= create.y);
    assert!(create.y + create.height <= 570.);
    press(&mut ui, "board-dialog-cancel");
    assert_eq!(ui.take_focus(), Some(SURFACE));
}

#[cfg(target_os = "macos")]
#[test]
fn apple_file_menus_reject_delayed_copy_from_another_opening() {
    let (mut ui, store) = open();
    let original = document(&ui).clone();
    press(&mut ui, "board-file");
    let peel::Control::List { rows, activate, .. } = &ui.node("board-commands").unwrap().control
    else {
        panic!()
    };
    let row = rows
        .items()
        .iter()
        .find(|r| r.label.as_ref() == Op::SaveCopy.label())
        .unwrap();
    let stale = activate(row.id);
    press(&mut ui, "board-dialog-cancel");
    press(&mut ui, "board-file");
    ui.dispatch(stale);
    assert!(
        ui.node("board-command-search").is_some(),
        "A dismissed File menu must not start another copy"
    );
    assert!(ui.take_requests().into_iter().all(|j| j.delay().is_some()));
    assert!(ui.input(
        "board-command-search",
        Input::Edit(Op::SaveCopy.label().into())
    ));
    press(&mut ui, "board-command-search");
    finish(&mut ui);
    assert_ne!(document(&ui).id, original.id);
    assert!(!document(&ui).agent_read);
    assert_eq!(store.0.lock().unwrap().boards[&original.id].board, original);
}

#[cfg(target_os = "macos")]
#[test]
fn apple_file_menu_keeps_keyboard_access_when_panel_has_no_room() {
    let (mut ui, _) = open();
    let original = document(&ui).clone();
    ui.resize(610., 570.);
    press(&mut ui, "board-file");
    assert!(ui.input("board-command-search", Input::Edit("export".into())));
    ui.dispatch(edit(Command::Folder(folders::Change::Choose)));
    assert!(ui.take_file_prompt().is_none());
    assert!(ui.node("board-command-search").is_some());
    ui.resize(320., 238.);
    assert!(ui.dialog_bounds().is_some());
    assert!(ui.input("board-command-search", Input::Down));
    press(&mut ui, "board-command-search");
    let chooser = ui.take_file_prompt().unwrap();
    assert_eq!(
        chooser.suggested_name.as_deref(),
        Some("whiteboard.bruhs-board.json")
    );
    assert!(ui.complete(chooser.finish(Ok(Vec::new())).unwrap()));
    assert_eq!(ui.take_focus(), Some(SURFACE));
    ui.resize(610., 570.);
    press(&mut ui, "board-file");
    press(&mut ui, "board-file");
    assert_eq!(ui.take_focus(), Some(SURFACE));
    press(&mut ui, "board-file");
    press(&mut ui, "board-tools");
    assert!(ui.dialog_bounds().is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert_eq!(document(&ui), &original);
}

#[cfg(target_os = "macos")]
#[test]
fn save_failure_offers_a_private_copy_without_replacing_the_original() {
    let (mut ui, store) = failed();
    let old = document(&ui).id.clone();
    let copy = ui.input("board-save-copy", Input::Activate);
    assert!(copy, "No visible way to recover the failed board");
    finish(&mut ui);
    assert_ne!(document(&ui).id, old);
    assert!(!document(&ui).agent_read);
    assert_eq!(store.0.lock().unwrap().boards[&old].board.revision, 0);
}
