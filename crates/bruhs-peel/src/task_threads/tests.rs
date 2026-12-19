use super::{detail, TaskThreadHost};
use crate::Sidebar;
use peel::{Control, Input, Session};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

type Calls = Arc<Mutex<Vec<(String, BTreeSet<String>)>>>;

struct Host {
    reply: Result<(), String>,
    calls: Calls,
}

impl TaskThreadHost for Host {
    fn delete(&self, thread_id: &str, tasks: &BTreeSet<String>) -> Result<(), String> {
        self.calls
            .lock()
            .unwrap()
            .push((thread_id.to_owned(), tasks.clone()));
        self.reply.clone()
    }
}

fn session(host: Option<Result<(), String>>, tasks: &[(&str, &str)]) -> (Session<Sidebar>, Calls) {
    let calls = Calls::default();
    let mut sidebar = Sidebar::fixture();
    sidebar.task_linked.insert("thread-1".into());
    sidebar.task_linked.insert("thread-5".into());
    sidebar.task_threads.names.insert(
        "thread-1".into(),
        tasks
            .iter()
            .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
            .collect(),
    );
    sidebar.task_threads.host = host.map(|reply| {
        Arc::new(Host {
            reply,
            calls: calls.clone(),
        }) as Arc<dyn TaskThreadHost>
    });
    sidebar.refresh();
    (Session::new(sidebar, 1280., 640.), calls)
}

fn menu(ui: &Session<Sidebar>, key: u64) -> Vec<String> {
    let Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
        panic!("thread list");
    };
    let row = &rows.items()[rows.position(key).unwrap()];
    row.commands
        .as_ref()
        .unwrap()
        .iter()
        .map(|c| c.label.to_string())
        .collect()
}

fn settle(ui: &mut Session<Sidebar>) {
    for request in ui.take_requests() {
        if request.delay().is_none() {
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
}

fn shown(ui: &Session<Sidebar>, key: &str) -> Option<String> {
    Some(ui.node(key)?.control.name().to_owned())
}

#[test]
fn the_detail_names_linked_tasks_like_the_desktop() {
    assert_eq!(
        detail(None),
        "This deletes the thread and its chat history."
    );
    let one = BTreeMap::from([("a".to_owned(), "Standup notes".to_owned())]);
    assert_eq!(
        detail(Some(&one)),
        "This deletes the chat history and the linked scheduled task \u{201c}Standup notes\u{201d}."
    );
    let two = BTreeMap::from([
        ("a".to_owned(), "Standup notes".to_owned()),
        ("b".to_owned(), "Weekly report".to_owned()),
    ]);
    assert_eq!(
        detail(Some(&two)),
        "This deletes the chat history and 2 linked scheduled tasks.\n\nStandup notes\nWeekly report"
    );
}

#[test]
fn names_read_leniently_from_the_desktop_links() {
    let links = std::collections::HashMap::from([
        (
            "t".to_owned(),
            serde_json::json!({"task": "Daily digest", "odd": 3}),
        ),
        ("u".to_owned(), serde_json::json!("not a map")),
    ]);
    let names = super::names(&links);
    assert_eq!(
        names["t"],
        BTreeMap::from([("task".to_owned(), "Daily digest".to_owned())])
    );
    assert!(names["u"].is_empty());
}

#[test]
fn without_a_host_a_task_thread_keeps_delete_out_of_reach() {
    let (mut ui, _) = session(None, &[("a", "Standup notes")]);
    let key = ui.model().threads["thread-1"].key;
    assert!(!menu(&ui, key).contains(&"Delete thread".to_owned()));
    assert!(!ui.input("threads", Input::ContextMenu(key, "delete-thread")));
    assert!(ui.node("thread-delete-question").is_none());
}

#[test]
fn deleting_a_task_thread_asks_about_its_task_then_deletes_both() {
    let (mut ui, calls) = session(Some(Ok(())), &[("a", "Standup notes")]);
    let key = ui.model().threads["thread-1"].key;
    assert!(menu(&ui, key).contains(&"Delete thread".to_owned()));
    assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
    assert_eq!(
        shown(&ui, "thread-delete-detail").as_deref(),
        Some("This deletes the chat history and the linked scheduled task \u{201c}Standup notes\u{201d}.")
    );
    assert!(ui.input("thread-delete-confirm", Input::Activate));
    assert!(
        ui.model().threads.contains_key("thread-1"),
        "the thread stays until the tasks are gone"
    );
    settle(&mut ui);
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        [("thread-1".to_owned(), BTreeSet::from(["a".to_owned()]))]
    );
    assert!(!ui.model().threads.contains_key("thread-1"));
    assert!(!ui.model().task_linked.contains("thread-1"));
}

#[test]
fn a_failed_task_thread_delete_keeps_the_thread_and_says_why() {
    let (mut ui, _) = session(Some(Err("The server is offline.".into())), &[]);
    let key = ui.model().threads["thread-1"].key;
    assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
    assert_eq!(
        shown(&ui, "thread-delete-detail").as_deref(),
        Some("This deletes the thread and its chat history.")
    );
    assert!(ui.input("thread-delete-confirm", Input::Activate));
    settle(&mut ui);
    assert!(ui.model().threads.contains_key("thread-1"));
    assert_eq!(
        shown(&ui, "task-thread-failed-reason").as_deref(),
        Some("The server is offline.")
    );
    assert!(ui.input("task-thread-failed-ok", Input::Activate));
    assert!(ui.node("task-thread-failed").is_none());
    assert_eq!(ui.take_focus(), Some("threads"));
}

#[test]
fn several_linked_tasks_grow_the_question() {
    let (mut ui, _) = session(Some(Ok(())), &[("a", "One"), ("b", "Two")]);
    let key = ui.model().threads["thread-1"].key;
    assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
    let detail = ui.node("thread-delete-detail").unwrap();
    assert!(
        detail.bounds.height > 54.,
        "four lines: {}",
        detail.bounds.height
    );
}

#[test]
fn a_refused_second_delete_puts_focus_on_its_message() {
    let (mut ui, calls) = session(Some(Ok(())), &[("a", "Standup notes")]);
    let other = ui.model().threads["thread-5"].key;
    let key = ui.model().threads["thread-1"].key;
    assert!(ui.input("threads", Input::ContextMenu(key, "delete-thread")));
    assert!(ui.input("thread-delete-confirm", Input::Activate));
    assert!(ui.take_focus().is_some());
    assert!(ui.input("threads", Input::ContextMenu(other, "delete-thread")));
    assert!(ui.input("thread-delete-confirm", Input::Activate));
    assert_eq!(
        shown(&ui, "task-thread-failed-reason").as_deref(),
        Some("Another deletion is still running.")
    );
    assert_eq!(ui.take_focus(), Some("task-thread-failed-ok"));
    settle(&mut ui);
    assert_eq!(calls.lock().unwrap().len(), 1);
    assert!(ui.model().threads.contains_key("thread-5"));
}
