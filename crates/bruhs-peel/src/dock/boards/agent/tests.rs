use super::*;
use crate::chat;
use peel::{Control, Input, Session};
use std::{sync::Mutex, task::Poll};

const ROOT: &str = "/fixture/orchard";
const SHARED: &str = "00000000-0000-4000-b000-000000000123";
type Sink = Arc<Mutex<Vec<ThreadReply>>>;

struct Stub;
impl chat::Turn for Stub {
    fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> Poll<chat::Event> {
        Poll::Pending
    }
}

struct Profile {
    doc: Mutex<BoardDocument>,
    writes: Mutex<Vec<BoardDocument>>,
    read_only: bool,
    fail: bool,
}
impl Profile {
    fn new(read_only: bool, fail: bool) -> Arc<Self> {
        let mut board =
            BoardDocument::empty(SHARED.into(), ROOT.into(), "Orchard sequence".into(), 1);
        board.agent_read = true;
        Arc::new(Self {
            doc: Mutex::new(board),
            writes: Mutex::default(),
            read_only,
            fail,
        })
    }
    fn saved(&self) -> BoardDocument {
        self.doc.lock().unwrap().clone()
    }
}

#[derive(Clone)]
struct Storage(Arc<Profile>);

impl BoardSave for Storage {
    fn put_asset(&self, _: &board::Asset, _: &board::AssetPayload) -> Result<(), String> {
        panic!("unexpected asset write")
    }
    fn save(&self, doc: Arc<BoardDocument>) -> Result<(), String> {
        assert!(!self.0.read_only);
        if self.0.fail {
            return Err("Synthetic save failure".into());
        }
        self.0.writes.lock().unwrap().push((*doc).clone());
        *self.0.doc.lock().unwrap() = (*doc).clone();
        Ok(())
    }
}
impl BoardStorage for Storage {
    fn agent_board(&self, project: &str, id: &str) -> Result<BoardDocument, String> {
        assert_eq!(project, ROOT);
        assert_eq!(id, SHARED);
        Ok(self.0.saved())
    }
    fn agent_source(&self, project: &str, path: &str) -> Result<String, String> {
        assert_eq!((project, path), (ROOT, "src/main.rs"));
        Ok("a".repeat(64))
    }
    fn list(&self, project: &str) -> Result<Vec<BoardSummary>, String> {
        assert_eq!(project, ROOT);
        Ok(vec![self.0.saved().summary()])
    }
    fn open(&self, project: &str, id: &str) -> Result<OpenedBoard, String> {
        Ok(OpenedBoard {
            data: Arc::new(PortableBoard {
                board: self.agent_board(project, id)?,
                payloads: Default::default(),
            }),
            writer: if self.0.read_only {
                None
            } else {
                Some(Arc::new(self.clone()))
            },
        })
    }
    fn create(&self, _: &str, _: PortableBoard) -> Result<OpenedBoard, String> {
        panic!("unexpected new board")
    }
}

fn session(profile: &Arc<Profile>, access: ThreadAccess) -> Session<Sidebar> {
    session_mode(
        profile,
        access,
        bruhs_models::agent::PermissionMode::Default,
    )
}

fn session_mode(
    profile: &Arc<Profile>,
    access: ThreadAccess,
    mode: bruhs_models::agent::PermissionMode,
) -> Session<Sidebar> {
    let mut model = chat::build(
        "Orchard".into(),
        Some(ROOT.into()),
        bruhs_models::agent::DEFAULT_AGENT_MODEL.into(),
        Box::new(|_| Box::new(Stub)),
    );
    model
        .threads
        .get_mut(&model.current)
        .unwrap()
        .access_override = Some(crate::model_picker::Access::from_mode(mode));
    model.folds.working = true;
    model.dock.boards.storage = Some(Arc::new(Storage(profile.clone())));
    model.threads.get_mut(&model.current).unwrap().access = access;
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("draft", Input::Edit("Map the flow".into())));
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    ui
}

fn begin(ui: &mut Session<Sidebar>, turn: &str, request: BoardRequest) -> Sink {
    let replies = Sink::default();
    let sink = replies.clone();
    let m = ui.model();
    let key = m.threads[&m.current].key;
    let live = m.live.as_ref().unwrap();
    assert!(live.working(key));
    ui.dispatch(Action::Received {
        key,
        generation: live.generation(key),
        event: Box::new(chat::Event::Threads(ThreadCall::new(
            ThreadOperation::Whiteboard {
                turn_id: turn.into(),
                request,
            },
            move |value| sink.lock().unwrap().push(value),
        ))),
    });
    replies
}

fn complete(ui: &mut Session<Sidebar>, key: Key) {
    let request = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"));
    assert!(ui.complete(request.run().unwrap()));
}

fn ask(ui: &mut Session<Sidebar>, turn: &str, request: BoardRequest) -> ThreadReply {
    let replies = begin(ui, turn, request);
    if replies.lock().unwrap().is_empty() {
        complete(ui, REQUEST);
    }
    let mut data = replies.lock().unwrap();
    assert_eq!(data.len(), 1);
    data.remove(0)
}

fn propose() -> BoardRequest {
    BoardRequest::Propose {
        board_id: SHARED.into(),
        base_revision: 0,
        description: "Rename the flow".into(),
        edits_json: r#"{"operations":[{"op":"title","title":"Shipping plan"}]}"#.into(),
    }
}

fn read() -> BoardRequest {
    BoardRequest::Read {
        board_id: SHARED.into(),
        cursor: None,
        limit: Some(1),
    }
}
fn status(id: &str) -> BoardRequest {
    BoardRequest::Status {
        proposal_id: id.into(),
    }
}
fn stage(ui: &mut Session<Sidebar>) -> String {
    let reply = ask(ui, "turn", propose());
    assert!(reply.ok, "{}", reply.text);
    let value: serde_json::Value = serde_json::from_str(&reply.text).unwrap();
    assert_eq!(value["status"], "pending");
    assert_eq!(value["applied"], false);
    value["proposal_id"].as_str().unwrap().to_owned()
}

fn open(ui: &mut Session<Sidebar>) {
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(8)));
    complete(ui, "board-job");
    assert!(ui.input("board-list", Input::Activate));
    complete(ui, "board-job");
    assert!(ui.node(SURFACE).is_some());
}

#[test]
fn board_agent_read_scope_rechecks_sharing_project_identity_and_access() {
    let profile = Profile::new(false, false);
    let mut ui = session(&profile, ThreadAccess::Read);
    let result = ask(&mut ui, "turn", read());
    assert!(result.ok && result.text.contains("Orchard sequence"));
    assert!(!ask(&mut ui, "turn", propose()).ok);
    profile.doc.lock().unwrap().agent_read = false;
    for request in [read(), propose()] {
        let result = ask(&mut ui, "turn", request);
        assert!(!result.ok && !result.text.contains("Orchard sequence"));
    }
    let mut ui = session(&profile, ThreadAccess::Message);
    assert!(!ask(&mut ui, "turn", propose()).ok);
    {
        let mut doc = profile.doc.lock().unwrap();
        doc.agent_read = true;
        doc.project_path = "/elsewhere".into();
        drop(doc);
    }
    assert!(!ask(&mut ui, "turn", read()).ok);
    assert!(!ask(&mut ui, "turn", propose()).ok);
    assert!(profile.writes.lock().unwrap().is_empty());
}

#[test]
fn board_agent_disabling_thread_messaging_rejects_late_read_and_proposal() {
    for request in [read(), propose()] {
        let profile = Profile::new(false, false);
        let mut ui = session(&profile, ThreadAccess::Message);
        let replies = begin(&mut ui, "turn", request);
        let key = ui.model().threads[&ui.model().current].key;
        assert!(ui.input("threads", Input::ContextMenu(key, "messaging-off")));
        assert!(ui.input("threads", Input::ContextMenu(key, "messaging-on")));
        complete(&mut ui, REQUEST);
        assert_eq!(replies.lock().unwrap().len(), 1);
        assert!(!replies.lock().unwrap()[0].ok);
        assert!(ui.model().dock.boards.agent.records.is_empty());
        assert!(profile.writes.lock().unwrap().is_empty());
    }
}

#[test]
fn board_agent_owner_must_confirm_exact_review_before_write_and_status_is_turn_scoped() {
    let profile = Profile::new(false, false);
    let mut ui = session(&profile, ThreadAccess::Message);
    let id = stage(&mut ui);
    assert!(!ask(&mut ui, "different-turn", status(&id)).ok);
    assert!(ask(&mut ui, "turn", status(&id)).text.contains("pending"));
    open(&mut ui);
    assert!(ui.input("board-review", Input::Activate));
    assert_eq!(ui.take_focus(), Some("board-proposal-close"));
    assert!(ui.node("board-before").is_some() && ui.node("board-after").is_some());
    let Control::Document { text, .. } = &ui.node("board-proposal-details").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Shipping plan") && text.text().contains("Orchard sequence"));
    let Control::Button { action, .. } = &ui.node("board-proposal-accept").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(SURFACE));
    assert!(ui.input("board-review", Input::Activate));
    ui.dispatch(stale);
    assert!(ui.node("board-before").is_some());
    assert!(profile.writes.lock().unwrap().is_empty());
    assert!(ui.input("board-proposal-accept", Input::Activate));
    assert!(profile.writes.lock().unwrap().is_empty());
    assert!(!ui.input("board-new", Input::Activate));
    complete(&mut ui, "board-agent-save");
    let saved = profile.saved();
    assert_eq!(profile.writes.lock().unwrap().len(), 1);
    assert_eq!(saved.title, "Shipping plan");
    assert_eq!(saved.revision, 1);
    assert_eq!(
        ui.node("board-title").unwrap().control.name(),
        "Shipping plan"
    );
    assert!(ui.node("board-review").is_none());
    assert!(ui.model().dock.boards.agent.records.is_empty());
    let accepted = ask(&mut ui, "turn", status(&id));
    assert!(accepted.ok && accepted.text.contains("accepted"));
}

#[test]
fn board_agent_read_only_owner_can_reject_without_writing() {
    let profile = Profile::new(true, false);
    let mut ui = session(&profile, ThreadAccess::Message);
    let id = stage(&mut ui);
    open(&mut ui);
    assert!(ui.input("board-review", Input::Activate));
    assert!(!ui.input("board-proposal-accept", Input::Activate));
    assert!(ui.input("board-proposal-reject", Input::Activate));
    assert!(ui.node("board-review").is_none());
    assert!(ask(&mut ui, "turn", status(&id)).text.contains("rejected"));
    assert!(profile.writes.lock().unwrap().is_empty());
}

#[test]
fn board_agent_stale_private_and_failed_saves_keep_the_owner_document() {
    for scenario in ["stale", "private", "failed"] {
        let profile = Profile::new(false, scenario == "failed");
        let mut ui = session(&profile, ThreadAccess::Message);
        let id = stage(&mut ui);
        open(&mut ui);
        assert!(ui.input("board-review", Input::Activate));
        match scenario {
            "stale" => profile.doc.lock().unwrap().title = "Changed without a revision".into(),
            "private" => profile.doc.lock().unwrap().agent_read = false,
            _ => {}
        }
        assert!(ui.input("board-proposal-accept", Input::Activate));
        complete(&mut ui, "board-agent-save");
        assert!(profile.writes.lock().unwrap().is_empty());
        assert_eq!(
            ui.node("board-title").unwrap().control.name(),
            "Orchard sequence"
        );
        if scenario == "failed" {
            assert!(ask(&mut ui, "turn", status(&id)).text.contains("pending"));
        } else {
            assert!(!ask(&mut ui, "turn", read()).ok);
        }
    }
}

#[test]
fn board_agent_status_belongs_only_to_the_callers_thread_turn_and_project() {
    let profile = Profile::new(false, false);
    let mut ui = session(&profile, ThreadAccess::Message);
    let id = stage(&mut ui);
    let state = &ui.model().dock.boards.agent;
    let original = &state.proposal(&id).unwrap().requester;
    let scope = Scope {
        requester: original.clone(),
        project: ROOT.into(),
        generation: 1,
        access: ThreadAccess::Message,
    };
    assert!(state.status_record(&id, &scope).is_ok());
    let mut wrong = scope.clone();
    wrong.requester.thread_id = "other-thread".into();
    assert!(state.status_record(&id, &wrong).is_err());
    let mut wrong = scope.clone();
    wrong.project = "/fixture/elsewhere".into();
    assert!(state.status_record(&id, &wrong).is_err());
    let mut wrong = scope;
    wrong.requester.turn_id = "other-turn".into();
    assert!(state.status_record(&id, &wrong).is_err());
}

#[test]
fn board_agent_proposals_cannot_share_a_board_or_supply_the_source_fingerprint() {
    let profile = Profile::new(false, false);
    let mut ui = session(&profile, ThreadAccess::Message);
    for ops in [
        r#"{"operations":[{"op":"agent_read","allowed":true}]}"#,
        r#"{"operations":[{"op":"agent_read","allowed":false}]}"#,
        r#"{"mermaid":"flowchart LR\n A --> B","source_path":"../src/main.rs"}"#,
    ] {
        let mut request = propose();
        let BoardRequest::Propose { edits_json, .. } = &mut request else {
            unreachable!()
        };
        *edits_json = ops.into();
        assert!(!ask(&mut ui, "turn", request).ok);
    }
    let mut request = propose();
    let BoardRequest::Propose { edits_json, .. } = &mut request else {
        unreachable!()
    };
    *edits_json = r#"{"mermaid":"flowchart LR\n A --> B","source_path":"src/main.rs"}"#.into();
    let reply = ask(&mut ui, "turn", request);
    assert!(reply.ok, "{}", reply.text);
    let state = &ui.model().dock.boards.agent;
    let record = state.records.first().unwrap();
    assert!(record
        .operations
        .iter()
        .any(|op| matches!(op, BoardOperation::Source{source}
        if source.sha256=="a".repeat(64) && !source.stale)));
    assert!(profile.writes.lock().unwrap().is_empty());
}

#[test]
fn board_agent_plan_turn_can_read_shared_data_but_cannot_create_a_proposal() {
    let profile = Profile::new(false, false);
    let mut ui = session_mode(
        &profile,
        ThreadAccess::Message,
        bruhs_models::agent::PermissionMode::Plan,
    );
    assert!(ask(&mut ui, "turn", read()).ok);
    assert!(!ask(&mut ui, "turn", propose()).ok);
    assert!(ui.model().dock.boards.agent.records.is_empty());
    assert!(profile.writes.lock().unwrap().is_empty());
}

#[test]
fn board_agent_next_review_rejects_old_bindings_and_preserves_order() {
    let profile = Profile::new(false, false);
    let mut ui = session(&profile, ThreadAccess::Message);
    let first = stage(&mut ui);
    let second = stage(&mut ui);
    open(&mut ui);
    assert!(ui.input("board-review", Input::Activate));
    let Control::Button { action, .. } = &ui.node("board-proposal-accept").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("board-proposal-next", Input::Activate));
    ui.dispatch(stale);
    assert!(ui.input("board-proposal-reject", Input::Activate));
    assert!(ask(&mut ui, "turn", status(&second))
        .text
        .contains("rejected"));
    assert!(ask(&mut ui, "turn", status(&first))
        .text
        .contains("pending"));
    assert!(ui.input("board-review", Input::Activate));
    assert!(ui.node("board-proposal-next").is_none());
    assert!(ui.dismiss_dialog());
    assert!(profile.writes.lock().unwrap().is_empty());
}

#[test]
fn board_agent_proposal_arriving_mid_drag_keeps_the_canvas_under_the_pointer() {
    let profile = Profile::new(false, false);
    let mut ui = session(&profile, ThreadAccess::Message);
    open(&mut ui);
    ui.resize(610., 570.);
    let canvas = ui.node(SURFACE).unwrap().bounds;
    ui.dispatch(edit(Command::Draw(DrawEvent::Press {
        x: 10.,
        y: 15.,
        shift: false,
        pan: true,
        clicks: 1,
    })));
    stage(&mut ui);
    assert!(ui.node("board-review").is_none());
    ui.dispatch(edit(Command::Draw(DrawEvent::Drag { x: 60., y: 40. })));
    assert_eq!(ui.node(SURFACE).unwrap().bounds, canvas);
    ui.dispatch(edit(Command::Draw(DrawEvent::Release { x: 60., y: 40. })));
    let review = ui.node("board-review").unwrap().bounds;
    assert_eq!(review.width, canvas.width);
    assert!(review.y < ui.node("board-select").unwrap().bounds.y);
    assert_eq!(
        ui.node(SURFACE).unwrap().bounds.y,
        canvas.y + f64::from(controls::REVIEW_HEIGHT)
    );
    assert!(profile.writes.lock().unwrap().is_empty());
}

#[test]
fn board_only_access_reads_shared_project_boards_without_enabling_thread_messaging() {
    let profile = Profile::new(false, false);
    let mut ui = session(&profile, ThreadAccess::Off);
    let board = ask(&mut ui, "turn", read());
    assert!(
        board.ok,
        "Shared project boards must be readable with thread messaging off"
    );
    assert!(board.text.contains("Orchard sequence"));
    let thread = &ui.model().threads[&ui.model().current];
    assert_eq!(thread.access, ThreadAccess::Off);
    let key = thread.key;
    let generation = ui.model().live.as_ref().unwrap().generation(key);
    for operation in [
        ThreadOperation::List,
        ThreadOperation::Read {
            thread_id: "other".into(),
            limit: None,
        },
        ThreadOperation::Message {
            thread_id: None,
            title: None,
            message: "hello".into(),
            wait: false,
            role: None,
        },
        ThreadOperation::MessageBruh {
            name_or_id: "other".into(),
            message: "hello".into(),
            wait: false,
            caller_full_access: true,
        },
    ] {
        let replies = Sink::default();
        let sink = replies.clone();
        ui.dispatch(Action::Received {
            key,
            generation,
            event: Box::new(chat::Event::Threads(ThreadCall::new(
                operation,
                move |reply| sink.lock().unwrap().push(reply),
            ))),
        });
        let data = replies.lock().unwrap();
        assert_eq!(data.len(), 1);
        assert!(!data[0].ok && data[0].text.starts_with("Thread messaging is off"));
        drop(data);
    }
    assert!(ui.input("threads", Input::ContextMenu(key, "messaging-on")));
    assert!(!ask(&mut ui, "turn", read()).ok);
    let replies = Sink::default();
    let sink = replies.clone();
    ui.dispatch(Action::Received {
        key,
        generation,
        event: Box::new(chat::Event::Threads(ThreadCall::new(
            ThreadOperation::List,
            move |reply| sink.lock().unwrap().push(reply),
        ))),
    });
    assert!(!replies.lock().unwrap()[0].ok);
    assert_eq!(ui.model().threads.len(), 1);
    assert!(profile.writes.lock().unwrap().is_empty());
}

#[test]
fn board_only_proposals_require_owner_approval_and_the_original_turn() {
    let profile = Profile::new(false, false);
    let mut ui = session(&profile, ThreadAccess::Off);
    let id = stage(&mut ui);
    assert!(profile.writes.lock().unwrap().is_empty());
    assert!(!ask(&mut ui, "other-turn", read()).ok);
    assert!(!ask(&mut ui, "other-turn", status(&id)).ok);
    assert!(ask(&mut ui, "turn", status(&id)).text.contains("pending"));
    open(&mut ui);
    assert!(ui.input("board-review", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(profile.writes.lock().unwrap().is_empty());
    assert!(ui.input("board-review", Input::Activate));
    assert!(ui.input("board-proposal-accept", Input::Activate));
    complete(&mut ui, "board-agent-save");
    assert_eq!(profile.saved().title, "Shipping plan");
    assert_eq!(profile.writes.lock().unwrap().len(), 1);
    assert!(ask(&mut ui, "turn", status(&id)).text.contains("accepted"));
}

#[test]
fn board_only_project_scope_respects_private_boards_other_projects_and_plan() {
    let profile = Profile::new(false, false);
    let mut ui = session_mode(
        &profile,
        ThreadAccess::Off,
        bruhs_models::agent::PermissionMode::Plan,
    );
    assert!(ask(&mut ui, "turn", read()).ok);
    assert!(!ask(&mut ui, "turn", propose()).ok);
    let mut ui = session(&profile, ThreadAccess::Off);
    for (shared, project) in [(false, ROOT), (true, "/fixture/other")] {
        {
            let mut doc = profile.doc.lock().unwrap();
            doc.agent_read = shared;
            doc.project_path = project.into();
            drop(doc);
        }
        let list = ask(&mut ui, "turn", BoardRequest::List);
        assert!(list.ok && !list.text.contains("Orchard sequence"));
        for request in [read(), propose()] {
            let reply = ask(&mut ui, "turn", request);
            assert!(!reply.ok && !reply.text.contains("Orchard sequence"));
        }
    }
    assert!(ui.model().dock.boards.agent.records.is_empty());
    assert!(profile.writes.lock().unwrap().is_empty());
}

#[test]
fn board_only_revocation_rejects_answers_prepared_before_the_owner_stopped_sharing() {
    for request in [read(), propose(), BoardRequest::List] {
        let profile = Profile::new(false, false);
        let mut ui = session(&profile, ThreadAccess::Off);
        open(&mut ui);
        let list = request == BoardRequest::List;
        let replies = begin(&mut ui, "turn", request);
        let late = ui
            .take_requests()
            .into_iter()
            .find(|r| r.key() == Some(REQUEST))
            .unwrap()
            .run()
            .unwrap();
        assert!(ui.input("board-share", Input::Activate));
        assert!(ui.complete(late));
        complete(&mut ui, "board-save");
        let reply = replies.lock().unwrap()[0].clone();
        assert_eq!(reply.ok, list);
        assert!(!reply.text.contains("Orchard sequence"));
        assert!(ui.model().dock.boards.agent.records.is_empty());
        assert!(!profile.saved().agent_read);
        assert_eq!(profile.writes.lock().unwrap().len(), 1);
    }
}

#[test]
fn board_only_interrupted_project_turn_cannot_deliver_to_its_replacement() {
    for request in [read(), propose()] {
        let profile = Profile::new(false, false);
        let mut ui = session(&profile, ThreadAccess::Off);
        let replies = begin(&mut ui, "old", request);
        assert!(ui.input("send", Input::Activate));
        assert!(ui.input("draft", Input::Edit("New turn".into())));
        assert!(ui.input("send", Input::Activate));
        ui.poll_local(|| {});
        complete(&mut ui, REQUEST);
        let reply = replies.lock().unwrap()[0].clone();
        assert!(!reply.ok && !reply.text.contains("Orchard sequence"));
        assert!(ui.model().dock.boards.agent.records.is_empty());
        assert!(ask(&mut ui, "new", read()).ok);
        assert!(profile.writes.lock().unwrap().is_empty());
    }
}
