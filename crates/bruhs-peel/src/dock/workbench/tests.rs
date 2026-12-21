use super::*;
use crate::{chat::WorkbenchHost, snapshot};
use bruhs_models::{
    ids::ThreadId,
    workbench_handoff::{WorkItemHandoff, WorkItemHandoffRequest},
    EpochMs,
};
use peel::{Control, Input, Session, Shortcut};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

const BASE: &str = "http://127.0.0.1:39117/api/workbench/ui";
const PROJECT: &str = "/fixture/Plum & Pear #2";

struct Host {
    url: String,
    failed: AtomicBool,
    tasks: Mutex<Vec<NewTask>>,
}

impl WorkbenchHost for Host {
    fn app_url(&self) -> Option<Url> {
        Url::parse(&self.url).ok()
    }
    fn can_continue(&self) -> bool {
        true
    }
    fn continue_chat(&self, task: NewTask) -> Result<(), String> {
        self.tasks.lock().expect("synthetic task log").push(task);
        if self.failed.load(Ordering::SeqCst) {
            Err("Couldn’t confirm the new task.".into())
        } else {
            Ok(())
        }
    }
    fn prepare(&self, _: &WorkItemHandoffRequest) -> Result<WorkItemHandoff, String> {
        panic!("unexpected board handoff")
    }
    fn open(&self, _: &ThreadId) -> Result<(), String> {
        panic!("unexpected browser launch")
    }
    fn latest_run(&self, _: &str) -> Result<Option<(ThreadId, String)>, String> {
        panic!("unexpected board request")
    }
}

fn fixture(url: &str) -> (Arc<Host>, Sidebar) {
    let host = Arc::new(Host {
        url: url.into(),
        failed: AtomicBool::new(false),
        tasks: Mutex::default(),
    });
    let data = serde_json::json!({
        "threads":[{"id":"orchard","title":"Morning report","project_name":"Orchard","project_path":PROJECT,
            "model_id":"codex/fixture","messages":[
                {"role":"user","content":"Review this harvest"},
                {"role":"assistant","content":"Four crates of plums"}
            ]}]
    });
    let mut app = snapshot::decode(
        &serde_json::to_vec(&data).expect("fixture bytes"),
        EpochMs::now(),
    )
    .expect("synthetic workspace");
    app.dock.board.handoff.host = Some(host.clone());
    (host, app)
}
fn request(ui: &mut Session<Sidebar>, text: &str) -> bool {
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit(text.into())));
    ui.input("command-query", Input::Activate)
}
fn submit(ui: &mut Session<Sidebar>) {
    assert!(ui.input("workbench-start", Input::Activate));
    assert!(!ui.input("workbench-start", Input::Activate));
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    assert!(ui.complete(
        requests
            .pop()
            .expect("pending task")
            .run()
            .expect("task result")
    ));
}

#[test]
fn continue_requires_review_and_sends_only_the_visible_transcript_once() {
    let (host, app) = fixture(BASE);
    let mut ui = Session::new(app, 1280., 780.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("Do not include this draft".into())));
    assert!(request(&mut ui, "Continue in workbench"));
    assert_eq!(ui.take_focus(), Some("workbench-cancel"));
    let Control::Document { text, .. } = &ui.node("workbench-review").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Four crates of plums"));
    assert!(!text.text().contains("Do not include this draft"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(host.tasks.lock().unwrap().is_empty());
    assert!(request(&mut ui, "Continue in workbench"));
    submit(&mut ui);
    assert_eq!(ui.take_focus(), Some("workbench-refresh"));
    let Control::WebView { url, revision, .. } = &ui.node("workbench-page").unwrap().control else {
        panic!()
    };
    assert_eq!(
        url,
        &format!("{BASE}#project=%2Ffixture%2FPlum+%26+Pear+%232")
    );
    assert_eq!(*revision, 1);
    let tasks = host.tasks.lock().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].project_path, PROJECT);
    assert_eq!(tasks[0].title, "Morning report");
    assert!(tasks[0].prompt.contains("Review this harvest"));
    assert!(!tasks[0].prompt.contains("Do not include this draft"));
    drop(tasks);
    assert!(ui.input("workbench-refresh", Input::Activate));
    assert!(matches!(
        &ui.node("workbench-page").unwrap().control,
        Control::WebView { revision: 2, .. }
    ));
    assert!(ui.input("workbench-chat", Input::Activate));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "Do not include this draft"
    );
}

#[test]
fn invalid_origins_missing_projects_and_read_only_imports_do_not_offer_chat_handoff() {
    for url in [
        "https://other.invalid/api/workbench/ui",
        "http://name@127.0.0.1:9001/api/workbench/ui",
        "http://127.0.0.1:9001/api/workbench/ui?access=no",
    ] {
        let (host, app) = fixture(url);
        assert!(!app.workbench_available());
        assert!(!app.can_continue_workbench());
        assert!(host.tasks.lock().unwrap().is_empty());
    }
    let (_, mut app) = fixture(BASE);
    app.dock.library.source = Some("/fixture/read-only.json".into());
    assert!(!app.can_continue_workbench());
    app.dock.library.source = None;
    app.threads
        .get_mut(&app.current)
        .unwrap()
        .reply
        .set_project_path(None);
    assert!(!app.can_continue_workbench());
    let mut ui = Session::new(app, 390., 720.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(12)));
    assert!(ui.node("workbench-page").is_some());
}

#[test]
fn ambiguous_task_response_prevents_resubmission_and_keeps_the_original_chat() {
    let (host, app) = fixture(BASE);
    host.failed.store(true, Ordering::SeqCst);
    let mut ui = Session::new(app, 1280., 780.);
    ui.take_requests();
    assert!(request(&mut ui, "Continue in workbench"));
    submit(&mut ui);
    assert!(ui.node("workbench-error").is_some());
    assert!(!ui.input("workbench-start", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(host.tasks.lock().unwrap().len(), 1);
    assert!(ui.node("workbench-page").is_none());
}

#[test]
fn dispatch_custom_workbench_key_preserves_review_and_cancellation() {
    let (host, mut app) = fixture(BASE);
    let mut rules = bruhs_models::logic::keybindings::default_keybindings();
    rules
        .iter_mut()
        .find(|r| r.command == "thread.continueInWorkbench")
        .unwrap()
        .key = "mod+r".into();
    app.keybindings = crate::dock::keyboard::Shortcuts::custom(rules);
    let mut ui = Session::new(app, 1280., 780.);
    assert!(ui.input("draft", Input::Edit("Unsent".into())));
    assert!(
        ui.shortcut(Shortcut::character('r', false, false), Some("draft")),
        "Workbench shortcut bypassed the existing review route"
    );
    assert_eq!(ui.take_focus(), Some("workbench-cancel"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(host.tasks.lock().unwrap().is_empty());
}
