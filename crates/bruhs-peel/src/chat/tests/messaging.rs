use super::*;
use bruhs_models::thread_link::{ThreadAccess, ThreadOperation, ThreadReply};
use std::sync::{Arc, Mutex};

type Replies = Arc<Mutex<Vec<ThreadReply>>>;

fn session() -> (Session<Sidebar>, Log) {
    let (model, log) = test_model(None);
    (Session::new(model, 1280., 740.), log)
}

fn ask(
    ui: &mut Session<Sidebar>,
    producer: &Rc<RefCell<Producer>>,
    operation: ThreadOperation,
) -> Replies {
    let replies = Replies::default();
    let sink = replies.clone();
    producer
        .borrow_mut()
        .send(Event::Threads(ThreadCall::new(operation, move |reply| {
            sink.lock().unwrap().push(reply);
        })));
    ui.poll_local(|| {});
    replies
}

fn finish(ui: &mut Session<Sidebar>, producer: &Rc<RefCell<Producer>>, text: &str) {
    for event in [Event::Text(text.into()), Event::Done] {
        producer.borrow_mut().send(event);
        ui.poll_local(|| {});
    }
}

fn labels(ui: &Session<Sidebar>, key: u64) -> Vec<String> {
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

fn enable(ui: &mut Session<Sidebar>) {
    let key = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("threads", Input::ContextMenu(key, "messaging-on")));
}

fn two_threads(ui: &mut Session<Sidebar>, log: &Log) -> (u64, String) {
    send(ui, "First question");
    finish(ui, &log.borrow()[0].clone(), "First answer");
    let first = ui.model().threads[&ui.model().current].key;
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    send(ui, "Second question");
    enable(ui);
    let second = ui.model().current.clone();
    (first, second)
}

#[test]
fn turns_start_without_thread_tools_until_the_menu_enables_messaging() {
    let (mut ui, log) = session();
    send(&mut ui, "Hello");
    assert_eq!(
        log.borrow()[0].borrow().request.thread_access,
        ThreadAccess::Off
    );
    finish(&mut ui, &log.borrow()[0].clone(), "Hi");
    let key = ui.model().threads[&ui.model().current].key;
    assert!(labels(&ui, key).contains(&"Enable thread messaging".to_owned()));
    assert!(ui.input("threads", Input::ContextMenu(key, "messaging-on")));
    assert!(labels(&ui, key).contains(&"Disable thread messaging".to_owned()));
    assert!(!ui.input("threads", Input::ContextMenu(key, "messaging-on")));
    send(&mut ui, "Again");
    assert_eq!(
        log.borrow()[1].borrow().request.thread_access,
        ThreadAccess::Message
    );
    assert!(ui.input("threads", Input::ContextMenu(key, "messaging-off")));
    assert_eq!(
        ui.model().threads[&ui.model().current].access,
        ThreadAccess::Off
    );
}

#[test]
fn agents_list_and_read_the_windows_threads() {
    let (mut ui, log) = session();
    let (_, second) = two_threads(&mut ui, &log);
    let first = log.borrow()[0].clone();
    let caller = log.borrow()[1].clone();
    let listed = ask(&mut ui, &caller, ThreadOperation::List);
    let text = listed.lock().unwrap()[0].text.clone();
    assert!(text.contains("this thread"), "{text}");
    assert!(text.contains("idle"), "{text}");
    let first_id = first.borrow().request.thread_id.clone();
    assert_ne!(first_id, second);
    let read = ask(
        &mut ui,
        &caller,
        ThreadOperation::Read {
            thread_id: first_id[..8].to_owned(),
            limit: None,
        },
    );
    let text = read.lock().unwrap()[0].text.clone();
    assert!(
        text.contains("First question") && text.contains("First answer"),
        "{text}"
    );
    let missing = ask(
        &mut ui,
        &caller,
        ThreadOperation::Read {
            thread_id: "zzzzzzzz".into(),
            limit: None,
        },
    );
    assert!(!missing.lock().unwrap()[0].ok);
}

#[test]
fn a_message_runs_in_an_idle_thread_and_a_waiting_sender_gets_its_reply() {
    let (mut ui, log) = session();
    let (first, _) = two_threads(&mut ui, &log);
    let first_id = ui.model().id(first).to_owned();
    let caller = log.borrow()[1].clone();
    let sent = ask(
        &mut ui,
        &caller,
        ThreadOperation::Message {
            thread_id: Some(first_id.clone()),
            title: None,
            message: "Check the tests".into(),
            wait: true,
            role: None,
        },
    );
    assert!(sent.lock().unwrap().is_empty(), "the sender waits");
    let recipient = log.borrow()[2].clone();
    assert_eq!(recipient.borrow().request.thread_id, first_id);
    assert!(recipient
        .borrow()
        .request
        .prompt
        .contains("Check the tests"));
    assert!(recipient
        .borrow()
        .request
        .prompt
        .contains("awaiting your reply"));
    finish(&mut ui, &recipient, "All green");
    let reply = sent.lock().unwrap()[0].clone();
    assert!(
        reply.ok && reply.text.contains("All green"),
        "{}",
        reply.text
    );
    let again = ask(
        &mut ui,
        &caller,
        ThreadOperation::Message {
            thread_id: Some(first_id),
            title: None,
            message: "Thanks".into(),
            wait: false,
            role: None,
        },
    );
    let text = again.lock().unwrap()[0].text.clone();
    assert!(text.contains("It is running now."), "{text}");
}

#[test]
fn a_message_to_a_busy_thread_queues_and_a_new_thread_starts_with_messaging() {
    let (mut ui, log) = session();
    let (first, second) = two_threads(&mut ui, &log);
    let first_id = ui.model().id(first).to_owned();
    let caller = log.borrow()[1].clone();
    let busy = log.borrow().len();
    let started = ask(
        &mut ui,
        &caller,
        ThreadOperation::Message {
            thread_id: Some(first_id.clone()),
            title: None,
            message: "First".into(),
            wait: false,
            role: None,
        },
    );
    assert!(started.lock().unwrap()[0].text.contains("running now"));
    let queued = ask(
        &mut ui,
        &caller,
        ThreadOperation::Message {
            thread_id: Some(first_id),
            title: None,
            message: "Second".into(),
            wait: true,
            role: None,
        },
    );
    let text = queued.lock().unwrap()[0].text.clone();
    assert!(text.contains("could not wait"), "{text}");
    assert_eq!(log.borrow().len(), busy + 1);
    let created = ask(
        &mut ui,
        &caller,
        ThreadOperation::Message {
            thread_id: None,
            title: Some("Helper".into()),
            message: "Draft the notes".into(),
            wait: false,
            role: None,
        },
    );
    let text = created.lock().unwrap()[0].text.clone();
    assert!(text.starts_with("Started a new thread"), "{text}");
    let helper = ui
        .model()
        .threads
        .iter()
        .find(|(_, t)| t.title == "Helper")
        .map(|(id, t)| (id.clone(), t.access))
        .unwrap();
    assert_eq!(helper.1, ThreadAccess::Message);
    assert_eq!(ui.model().current, second, "the sender stays open");
    assert_eq!(
        log.borrow().last().unwrap().borrow().request.thread_id,
        helper.0
    );
    assert_eq!(
        log.borrow().last().unwrap().borrow().request.thread_access,
        ThreadAccess::Message
    );
}

#[test]
fn unsupported_thread_requests_are_refused_without_stopping_the_turn() {
    let (mut ui, log) = session();
    send(&mut ui, "Hello");
    enable(&mut ui);
    let caller = log.borrow()[0].clone();
    let role = ask(
        &mut ui,
        &caller,
        ThreadOperation::Message {
            thread_id: None,
            title: None,
            message: "Review".into(),
            wait: false,
            role: Some("Reviewer".into()),
        },
    );
    let reply = role.lock().unwrap()[0].clone();
    assert!(!reply.ok && reply.text.contains("not set up any roles"));
    let bruh = ask(
        &mut ui,
        &caller,
        ThreadOperation::MessageBruh {
            name_or_id: "Scout".into(),
            message: "Hi".into(),
            wait: false,
            caller_full_access: false,
        },
    );
    assert!(!bruh.lock().unwrap()[0].ok);
    assert!(ui
        .model()
        .live
        .as_ref()
        .unwrap()
        .working(ui.model().threads[&ui.model().current].key));
}

#[test]
fn turning_messaging_off_mid_turn_refuses_the_turns_thread_tools() {
    let (mut ui, log) = session();
    send(&mut ui, "Hello");
    enable(&mut ui);
    let caller = log.borrow()[0].clone();
    assert!(ask(&mut ui, &caller, ThreadOperation::List).lock().unwrap()[0].ok);
    let key = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("threads", Input::ContextMenu(key, "messaging-off")));
    let refused = ask(&mut ui, &caller, ThreadOperation::List);
    let reply = refused.lock().unwrap()[0].clone();
    assert!(!reply.ok);
    assert!(
        reply.text.starts_with("Thread messaging is off"),
        "{}",
        reply.text
    );
    assert!(ui.model().live.as_ref().unwrap().working(key));
}

#[cfg(target_os = "macos")]
#[test]
fn apple_board_tool_list_answers_only_with_shared_boards_of_the_calling_project() {
    use bruhs_models::whiteboard::{BoardDocument, BoardRequest, BoardSummary, PortableBoard};
    const PROJECT: &str = "/fixture/orchard";
    struct Catalog;
    impl BoardStorage for Catalog {
        fn list(&self, project: &str) -> Result<Vec<BoardSummary>, String> {
            assert_eq!(project, PROJECT);
            Ok([
                (PROJECT, "Shared", true),
                (PROJECT, "Secret", false),
                ("/fixture/other", "Other", true),
            ]
            .into_iter()
            .map(|(path, title, shared)| {
                let mut board = BoardDocument::empty(
                    bruhs_models::Uuid::new_v4().to_string(),
                    path.into(),
                    title.into(),
                    1,
                );
                board.agent_read = shared;
                board.summary()
            })
            .collect())
        }
        fn open(&self, _: &str, _: &str) -> Result<OpenedBoard, String> {
            panic!("listing must not lease or open a board")
        }
        fn create(&self, _: &str, _: PortableBoard) -> Result<OpenedBoard, String> {
            panic!("listing must not write")
        }
    }

    let (mut model, log) = test_model(None);
    let thread = model.threads.get_mut(&model.current).unwrap();
    thread.reply.set_project_path(Some(PROJECT.into()));
    thread.project = Some(model.projects.len());
    model.projects.push(crate::projects::Project {
        name: "Orchard".into(),
        path: PROJECT.into(),
    });
    model.dock.boards.storage = Some(Arc::new(Catalog));
    let mut ui = Session::new(model, 1280., 740.);
    let list = ThreadOperation::Whiteboard {
        turn_id: "turn-1".into(),
        request: BoardRequest::List,
    };
    send(&mut ui, "First turn");
    let caller = log.borrow()[0].clone();
    let denied = ask(&mut ui, &caller, list.clone());
    assert!(!denied.lock().unwrap()[0].ok);
    finish(&mut ui, &caller, "First response");
    enable(&mut ui);
    send(&mut ui, "List shared boards");
    let caller = log.borrow()[1].clone();
    let replies = ask(&mut ui, &caller, list);
    for request in ui.take_requests() {
        if request.key() == Some("board-agent-request") {
            assert!(ui.complete(request.run().unwrap()));
        }
    }
    let result = replies.lock().unwrap().clone();
    let [reply] = result.as_slice() else {
        panic!("expected one reply");
    };
    assert!(
        reply.ok,
        "An enabled project turn must be able to list shared boards"
    );
    let value: serde_json::Value = serde_json::from_str(&reply.text).unwrap();
    assert_eq!(value["boards"].as_array().unwrap().len(), 1);
    assert_eq!(value["boards"][0]["title"], "Shared");
    assert!(!reply.text.contains("Secret"));
    assert!(!reply.text.contains("Other"));
}
