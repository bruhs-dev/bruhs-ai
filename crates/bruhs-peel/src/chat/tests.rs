mod alerts;
mod composer;
mod dictation;
mod languages;
mod mentions;
mod messaging;
mod turns;
use super::*;
use peel::{edit, Control, Input, Session, TextSnapshot};
use std::{collections::VecDeque, task::Waker};

struct Producer {
    request: Request,
    events: VecDeque<Event>,
    waker: Option<Waker>,
    dropped: bool,
}
impl Producer {
    fn send(&mut self, event: Event) {
        self.events.push_back(event);
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

struct Stream(Rc<RefCell<Producer>>);
impl Drop for Stream {
    fn drop(&mut self) {
        self.0.borrow_mut().dropped = true;
    }
}
impl Turn for Stream {
    fn poll_event(&mut self, cx: &mut task::Context<'_>) -> Poll<Event> {
        let mut producer = self.0.borrow_mut();
        if let Some(event) = producer.events.pop_front() {
            return Poll::Ready(event);
        }
        producer.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

type Log = Rc<RefCell<Vec<Rc<RefCell<Producer>>>>>;
fn window() -> (Session<impl App>, Log) {
    window_with_store(None)
}

fn window_with_store(store: Option<FileStore>) -> (Session<impl App>, Log) {
    let (model, log) = test_model(store);
    (Session::new(model, 1280., 740.), log)
}

fn test_model(store: Option<FileStore>) -> (Sidebar, Log) {
    let log = Log::default();
    let calls = log.clone();
    let mut model = build(
        "Example".into(),
        None,
        "codex/test".into(),
        Box::new(move |request| {
            let producer = Rc::new(RefCell::new(Producer {
                request,
                events: VecDeque::new(),
                waker: None,
                dropped: false,
            }));
            calls.borrow_mut().push(producer.clone());
            Box::new(Stream(producer))
        }),
    );
    model.live.as_mut().unwrap().store = store;
    model.folds.working = true;
    (model, log)
}

mod turn_diff;

fn send(ui: &mut Session<impl App>, text: &str) {
    assert!(ui.input("draft", Input::Edit(text.into())));
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
}

fn reply(ui: &Session<impl App>) -> TextSnapshot {
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!()
    };
    text.clone()
}

#[test]
fn side_chat_freezes_parent_at_creation_without_sharing_drafts_sessions_or_later_output() {
    let (mut ui, log) = window();
    send(&mut ui, "Parent question");
    let parent = log.borrow()[0].clone();
    for event in [
        Event::Session(Some("parent-session".into())),
        Event::Text("Earlier 🍊".into()),
    ] {
        parent.borrow_mut().send(event);
        ui.poll_local(|| {});
    }
    assert!(reply(&ui).text().contains("Earlier 🍊"));
    assert!(ui.input("draft", Input::Edit("private draft".into())));
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-new-side-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("reply").is_none());
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value.is_empty())
    );
    assert_eq!(log.borrow().len(), 1);
    for event in [Event::Text("later parent output".into()), Event::Done] {
        parent.borrow_mut().send(event);
        ui.poll_local(|| {});
    }
    send(&mut ui, "Child question");
    let child = log.borrow()[1].clone();
    {
        let child = child.borrow();
        let req = &child.request;
        assert_ne!(req.thread_id, parent.borrow().request.thread_id);
        assert!(req.session.is_none() && req.retry_prompt.is_none());
        assert!(req.prompt.contains("Parent question") && req.prompt.contains("Earlier 🍊"));
        assert!(req.prompt.ends_with("Child question"));
        assert!(
            !req.prompt.contains("private draft") && !req.prompt.contains("later parent output")
        );
    }
    assert!(!reply(&ui).text().contains("Parent question"));
    for event in [
        Event::Session(Some("child-session".into())),
        Event::Text("Independent answer".into()),
        Event::Done,
    ] {
        child.borrow_mut().send(event);
        ui.poll_local(|| {});
    }
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-parent", Input::Activate));
    assert!(reply(&ui).text().contains("later parent output"));
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="private draft")
    );
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-children", Input::Open(1)));
    assert!(reply(&ui).text().contains("Independent answer"));
    send(&mut ui, "Continue");
    let calls = log.borrow();
    let follow = calls[2].borrow();
    assert_eq!(follow.request.prompt, "Continue");
    assert_eq!(follow.request.session.as_deref(), Some("child-session"));
}

#[test]
fn sidebar_pin_while_streaming_follows_the_thread_through_completion() {
    let (mut ui, log) = window();
    assert!(ui.input("new", Input::Activate));
    send(&mut ui, "second");
    let stream = log.borrow()[0].clone();
    let order = |ui: &Session<_>| {
        let Control::List { rows, .. } = &ui.node("threads").unwrap().control else {
            panic!("threads")
        };
        rows.items()
            .iter()
            .filter(|row| !row.is_disclosure())
            .map(|row| row.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(order(&ui), [0, 1]);
    let pin = peel::Shortcut::character('p', true, false);
    assert!(ui.shortcut(pin, Some("draft")));
    assert_eq!(order(&ui), [1, 0]);
    stream.borrow_mut().send(Event::Text("**done**".into()));
    ui.poll_local(|| {});
    let partial = reply(&ui);
    assert!(ui.shortcut(pin, Some("draft")));
    assert_eq!(order(&ui), [0, 1]);
    assert!(partial.same_document(&reply(&ui)));
    assert!(ui.input("draft", Input::Edit("next 🍊".into())));
    stream.borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert_eq!(order(&ui), [1, 0]);
    assert_eq!(ui.node("threads").unwrap().selected, Some(1));
    assert!(reply(&ui).text().ends_with("done"));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor { value, .. } if value == "next 🍊")
    );
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn sidebar_streams_background_threads_independently_and_drops_interrupted_turns() {
    let (mut ui, log) = window();
    send(&mut ui, "one");
    let first = log.borrow()[0].clone();
    first
        .borrow_mut()
        .send(Event::Session(Some("session-a".into())));
    ui.poll_local(|| {});
    assert!(ui.input("new", Input::Activate));
    send(&mut ui, "two");
    let second = log.borrow()[1].clone();
    assert_ne!(
        first.borrow().request.thread_id,
        second.borrow().request.thread_id
    );
    assert!(second.borrow().request.session.is_none());
    first.borrow_mut().send(Event::Text("first".into()));
    second.borrow_mut().send(Event::Text("**🍊".into()));
    ui.poll_local(|| {});
    let partial = reply(&ui);
    assert!(partial.text().ends_with("**🍊") && !partial.text().contains("first"));
    second.borrow_mut().send(Event::Text("**".into()));
    ui.poll_local(|| {});
    assert!(reply(&ui).same_document(&partial));
    assert!(reply(&ui).text().ends_with("🍊"));
    assert!(partial.text().ends_with("**🍊"));
    assert!(ui.input("threads", Input::Open(0)));
    assert!(reply(&ui).text().ends_with("first"));
    send(&mut ui, "queued");
    assert_eq!(log.borrow().len(), 2);
    assert!(ui.input("send", Input::Activate));
    assert!(first.borrow().dropped && !second.borrow().dropped);
    first.borrow_mut().send(Event::Text("stale".into()));
    second.borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert!(reply(&ui).text().ends_with("Stopped"));
    assert_eq!(ui.node("send").unwrap().control.name(), "Resume");
    assert!(ui.input("send", Input::Activate));
    let third = log.borrow()[2].clone();
    assert_eq!(third.borrow().request.prompt, "queued");
    assert_eq!(third.borrow().request.session.as_deref(), Some("session-a"));
    assert!(third
        .borrow()
        .request
        .retry_prompt
        .as_ref()
        .unwrap()
        .contains("first"));
    assert!(ui.input("threads", Input::Open(1)));
    assert!(reply(&ui).text().ends_with("🍊"));
    assert!(second.borrow().dropped);
    drop(ui);
    assert!(third.borrow().dropped);
}

#[test]
fn sidebar_queue_drains_in_order_after_success_or_provider_error() {
    let (mut ui, log) = window();
    send(&mut ui, "first");
    send(&mut ui, "second");
    send(&mut ui, "third");
    log.borrow()[0].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert_eq!(log.borrow()[1].borrow().request.prompt, "second");
    log.borrow()[1]
        .borrow_mut()
        .send(Event::Failed("fixture error".into()));
    ui.poll_local(|| {});
    assert!(reply(&ui).text().contains("fixture error"));
    assert_eq!(log.borrow().len(), 3);
    assert_eq!(log.borrow()[2].borrow().request.prompt, "third");
}

#[test]
fn sidebar_retry_replaces_the_failed_pair_without_sending_the_current_draft() {
    let (mut ui, log) = window();
    send(&mut ui, "actual request");
    assert!(ui.input("draft", Input::Edit("unrelated draft".into())));
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Text("partial".into()));
    ui.poll_local(|| {});
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Failed("failed".into()));
    ui.poll_local(|| {});
    assert!(reply(&ui).text().contains("partial\nfailed"));
    assert!(ui.input("retry", Input::Activate));
    assert!(!ui.input("retry", Input::Activate));
    assert_eq!(log.borrow()[1].borrow().request.prompt, "actual request");
    let text = reply(&ui).text();
    assert_eq!(text.matches("actual request").count(), 1);
    assert!(!text.contains("partial") && !text.contains("failed"));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor { value, .. } if value == "unrelated draft")
    );
}

#[test]
fn sidebar_unavailable_requests_do_not_start_the_next_turn() {
    let (mut ui, log) = window();
    send(&mut ui, "first");
    send(&mut ui, "queued");
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Blocked("approval required".into()));
    ui.poll_local(|| {});
    assert!(reply(&ui).text().ends_with("approval required"));
    assert_eq!(ui.node("send").unwrap().control.name(), "Resume");
    assert_eq!(log.borrow().len(), 1);
    assert!(log.borrow()[0].borrow().dropped);
}

fn missing_folder_notice(
    root: Option<String>,
    block: impl FnOnce(&mut Conversation, &str),
) -> String {
    let mut model = build(
        "Example".into(),
        root,
        "codex/test".into(),
        Box::new(|request| {
            Box::new(Stream(Rc::new(RefCell::new(Producer {
                request,
                events: VecDeque::new(),
                waker: None,
                dropped: false,
            }))))
        }),
    );
    let thread = &model.threads[&model.current];
    let (key, path) = (thread.key, thread.reply.project_path().to_owned());
    let id = model.current.clone();
    let live = model.live.as_mut().unwrap();
    live.unavailable.insert(path);
    block(live.conversations.entry(key).or_default(), &id);
    let ui = Session::new(model, 1280., 740.);
    ui.node("notice").unwrap().control.name().to_owned()
}

#[test]
fn sidebar_missing_folder_notice_names_what_blocks_a_folder_change() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = || {
        Some(
            dir.path()
                .canonicalize()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
        )
    };
    let idle = missing_folder_notice(root(), |_, _| {});
    assert!(
        idle.ends_with("Choose a project folder to continue."),
        "{idle}"
    );
    let fixed = missing_folder_notice(None, |_, _| {});
    assert!(
        fixed.ends_with("Restore the folder to continue."),
        "{fixed}"
    );
    let running = missing_folder_notice(root(), |c, _| {
        let turn: Box<dyn Turn> = Box::new(Stream(Rc::new(RefCell::new(Producer {
            request: Request {
                model: "codex/test".into(),
                model_options: Default::default(),
                fresh_session: false,
                project_scoped: true,
                project_path: None,
                thread_id: String::new(),
                session: None,
                prompt: String::new(),
                retry_prompt: None,
                thread_access: Default::default(),
                permission_mode: Default::default(),
            },
            events: VecDeque::new(),
            waker: None,
            dropped: false,
        }))));
        c.running = Some(Rc::new(RefCell::new(turn)));
    });
    assert!(
        running.ends_with("Interrupt the reply to change folders."),
        "{running}"
    );
    let queued = missing_folder_notice(root(), |c, id| {
        c.queue.push(id, "later", 0.);
    });
    assert!(
        queued.ends_with("Remove queued messages to change folders."),
        "{queued}"
    );
}

#[test]
fn archived_command_waits_for_running_and_queued_prompts() {
    let (mut ui, log) = window();
    send(&mut ui, "running");
    assert!(!ui.input("threads", Input::ContextMenu(0, "archive")));
    send(&mut ui, "held");
    assert!(ui.input("send", Input::Activate));
    assert!(!ui.input("threads", Input::ContextMenu(0, "archive")));
    let key = queued(&ui)[0].0;
    assert!(ui.input("queued", Input::Open(key)));
    assert!(ui.input("queue-remove", Input::Activate));
    assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn sidebar_new_prompt_releases_a_held_queue_after_it_completes() {
    let (mut ui, log) = window();
    send(&mut ui, "first");
    send(&mut ui, "queued");
    assert!(ui.input("send", Input::Activate));
    send(&mut ui, "new prompt");
    assert_eq!(log.borrow()[1].borrow().request.prompt, "new prompt");
    log.borrow()[1].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert_eq!(log.borrow().len(), 3);
    assert_eq!(log.borrow()[2].borrow().request.prompt, "queued");
}

#[test]
fn sidebar_enter_respects_markdown_and_keeps_unsupported_commands_local() {
    let (mut ui, log) = window();
    assert!(ui.input("draft", Input::Edit("- item".into())));
    ui.editor_command("draft", 6..6, edit::Command::ShiftEnter);
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor {value,..} if value == "- item\n- ")
    );
    let code = "```rust\n  let a = 1;\n```";
    let at = code.rfind('\n').unwrap();
    assert!(ui.input("draft", Input::Edit(code.into())));
    assert_eq!(
        ui.editor_command("draft", at..at, edit::Command::Enter),
        Some(at + 3..at + 3)
    );
    assert!(ui.input("draft", Input::Edit("/goal".into())));
    ui.editor_command("draft", 5..5, edit::Command::Enter);
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor {value,..} if value == "/goal")
    );
    assert!(log.borrow().is_empty());
    assert!(ui.input("draft", Input::Edit("hey".into())));
    assert_eq!(
        ui.editor_command("draft", 3..3, edit::Command::Enter),
        Some(0..0)
    );
    assert_eq!(log.borrow()[0].borrow().request.prompt, "hey");
}

#[test]
fn sidebar_completion_keeps_the_live_markdown_storage() {
    let (mut ui, log) = window();
    send(&mut ui, "Explain");
    let tx = log.borrow()[0].clone();
    let mut deliver = |event| {
        tx.borrow_mut().send(event);
        ui.poll_local(|| {});
        reply(&ui)
    };
    let start = deliver(Event::Text(
        "**intro**\n\n```rust\nlet a = 1;\n```\n\nTail".into(),
    ));
    let grown = deliver(Event::Text(" café".into()));
    assert_eq!(grown.appended_since(&start), Some(start.text().len()));
    let result = deliver(Event::Result {
        answer: String::new(),
        duration_ms: 123,
    });
    let done = deliver(Event::Done);
    assert_eq!(
        done.appended_since(&grown),
        Some(grown.text().len()),
        "result and completion keep live text"
    );
    assert_eq!(result.appended_since(&grown), Some(grown.text().len()));
    assert!(start.text().ends_with("intro\n\nlet a = 1;\n\nTail"));
    assert!(done.text().ends_with("Tail café"));
}

#[test]
fn sidebar_live_tools_only_show_interrupted_after_unfinished_exit() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    let tx = log.borrow()[0].clone();
    tx.borrow_mut().send(Event::Text("Reply".into()));
    ui.poll_local(|| {});
    tx.borrow_mut().send(Event::Tool(ToolCall {
        id: "local".into(),
        tool: "Bash".into(),
        input: serde_json::json!({"command":"echo fixture"}),
        text_offset: None,
        output: None,
        is_error: false,
    }));
    ui.poll_local(|| {});
    let running = reply(&ui).text();
    assert!(
        running.contains("Running echo") && !running.contains("(interrupted)"),
        "{running}"
    );
    tx.borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    let done = reply(&ui).text();
    assert!(done.contains("(interrupted)"), "{done}");
}

fn queued(ui: &Session<impl App>) -> Vec<(u64, String)> {
    let Control::List { rows, .. } = &ui.node("queued").expect("queue visible").control else {
        panic!("expected a queued message list")
    };
    rows.items()
        .iter()
        .map(|item| (item.id, item.label.to_string()))
        .collect()
}

fn draft(ui: &Session<impl App>) -> &str {
    let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
        panic!()
    };
    value
}

#[test]
fn sidebar_queue_edit_restores_draft_and_preserves_order_across_stream_events() {
    let (mut ui, log) = window();
    send(&mut ui, "active");
    send(&mut ui, "first");
    send(&mut ui, "second");
    let keys = queued(&ui);
    assert!(ui.input("draft", Input::Edit("my draft 🍊".into())));
    assert!(ui.input("queued", Input::Open(keys[1].0)));
    assert_eq!(draft(&ui), "second");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("queue-earlier", Input::Activate));
    assert_eq!(queued(&ui), vec![keys[1].clone(), keys[0].clone()]);
    assert!(ui.input("draft", Input::Edit("edited".into())));
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Text("hello".into()));
    ui.poll_local(|| {});
    assert_eq!(ui.node("send").unwrap().control.name(), "Save");
    ui.editor_command("draft", 6..6, edit::Command::Enter);
    assert_eq!(draft(&ui), "my draft 🍊");
    assert_eq!(queued(&ui)[0], (keys[1].0, "edited".to_owned()));
    assert!(ui.input("queued", Input::Open(keys[0].0)));
    assert!(ui.input("draft", Input::Edit("discard".into())));
    assert!(ui.input("queue-cancel", Input::Activate));
    assert_eq!(draft(&ui), "my draft 🍊");
    assert_eq!(log.borrow().len(), 1);
    for (index, expected) in ["edited", "first"].into_iter().enumerate() {
        log.borrow()[index].borrow_mut().send(Event::Done);
        ui.poll_local(|| {});
        assert_eq!(log.borrow()[index + 1].borrow().request.prompt, expected);
    }
    assert!(ui.node("queued").is_none());
}

#[test]
fn sidebar_queue_lost_edit_never_sends_uncommitted_changes() {
    for prior in ["", "prior"] {
        for remove in [true, false] {
            let (mut ui, log) = window();
            send(&mut ui, "active");
            send(&mut ui, "original");
            let id = queued(&ui)[0].0;
            if !prior.is_empty() {
                assert!(ui.input("draft", Input::Edit(prior.into())));
            }
            assert!(ui.input("queued", Input::Open(id)));
            assert!(ui.input("draft", Input::Edit("unfinished".into())));
            if remove {
                assert!(ui.input("queue-remove", Input::Activate));
            }
            log.borrow()[0].borrow_mut().send(Event::Done);
            ui.poll_local(|| {});
            assert_eq!(
                draft(&ui),
                if prior.is_empty() {
                    "unfinished"
                } else {
                    prior
                }
            );
            assert!(ui.node("queued").is_none());
            assert!(ui.node("queue-cancel").is_none());
            assert_eq!(log.borrow().len(), if remove { 1 } else { 2 });
            if !remove {
                assert_eq!(log.borrow()[1].borrow().request.prompt, "original");
            }
        }
    }
}

#[test]
fn sidebar_queue_switching_threads_does_not_retarget_an_edit_or_a_stale_click() {
    let (mut ui, log) = window();
    send(&mut ui, "active A");
    send(&mut ui, "queued A");
    let id = queued(&ui)[0].0;
    assert!(ui.input("queued", Input::Open(id)));
    assert!(ui.input("draft", Input::Edit("edited A".into())));
    assert!(ui.input("new", Input::Activate));
    send(&mut ui, "active B");
    send(&mut ui, "queued B");
    assert!(!ui.input("queued", Input::Open(id)));
    assert_eq!(draft(&ui), "");
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(draft(&ui), "edited A");
    assert!(ui.input("draft", Input::Edit(" ".into())));
    assert!(!ui.input("send", Input::Activate));
    ui.editor_command("draft", 1..1, edit::Command::Enter);
    assert_eq!(draft(&ui), " ");
    assert_eq!(queued(&ui)[0].1, "queued A");
    assert!(ui.input("queue-cancel", Input::Activate));
    assert!(ui.input("send", Input::Activate));
    assert_eq!(ui.node("send").unwrap().control.name(), "Resume");
    assert!(ui.input("queued", Input::Open(id)));
    assert!(ui.input("queue-remove", Input::Activate));
    assert_eq!(ui.node("send").unwrap().control.name(), "Send");
    assert_eq!(draft(&ui), "queued A");
    assert_eq!(log.borrow().len(), 2);
}

#[test]
fn sidebar_navigation_palette_keeps_the_live_turn_and_draft_until_completion() {
    let (mut ui, log) = window();
    send(&mut ui, "Explain");
    let tx = log.borrow()[0].clone();
    tx.borrow_mut()
        .send(Event::Text("**Example**\n\nTail".into()));
    ui.poll_local(|| {});
    let initial = reply(&ui);
    assert!(ui.input("draft", Input::Edit("Next 🍊".into())));
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some("draft")));
    assert_eq!(ui.take_focus(), Some("command-query"));
    assert!(ui.node("draft").is_none());
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.input("command-query", Input::Edit("open project".into())));
    assert!(ui.node("command-empty").is_some());
    tx.borrow_mut().send(Event::Text(" continues".into()));
    ui.poll_local(|| {});
    tx.borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert!(tx.borrow().dropped);
    assert!(ui.input("command-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(log.borrow().len(), 1);
    assert_eq!(draft(&ui), "Next 🍊");
    let done = reply(&ui);
    assert_eq!(done.appended_since(&initial), Some(initial.text().len()));
    assert!(done.text().ends_with("Example\n\nTail continues"));
}

#[test]
fn sidebar_mention_shortcut_keeps_the_draft_and_focus() {
    let (mut ui, log) = window();
    assert!(ui.input("draft", Input::Edit("Review 🍊".into())));
    assert!(
        ui.shortcut(peel::Shortcut::character('p', false, false), Some("draft")),
        "mention shortcut unavailable"
    );
    assert_eq!(draft(&ui), "Review 🍊 @");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("draft", Input::Cancel));
    assert_eq!(draft(&ui), "Review 🍊 @");
    assert!(log.borrow().is_empty());
}

#[test]
fn sidebar_slash_settings_stays_local() {
    let (mut ui, log) = window();
    send(&mut ui, "/settings");
    assert!(
        log.borrow().is_empty(),
        "local settings reached the provider"
    );
    assert!(ui.input("settings-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(draft(&ui), "");
}

#[test]
fn sidebar_slash_filter_keeps_the_empty_composer_in_place() {
    let (mut ui, _) = window();
    let y = ui.node("draft").unwrap().bounds.y;
    for query in ["/", "/e", "/mo", "/model", "/tmp/file"] {
        assert!(ui.input("draft", Input::Edit(query.into())));
        assert_eq!(
            ui.node("draft").unwrap().bounds.y,
            y,
            "suggestions moved the composer"
        );
    }
}

#[test]
fn sidebar_slash_navigation_wraps_and_escape_preserves_draft() {
    let (mut ui, log) = window();
    assert!(!ui.input("draft", Input::Down));
    assert!(ui.input("draft", Input::Edit("/".into())));
    for key in ["slash-clear", "slash-help", "slash-model", "slash-settings"] {
        let row = ui.node(key).unwrap();
        assert!(row.bounds.y + row.bounds.height <= ui.node("draft").unwrap().bounds.y);
    }
    assert!(ui.input("draft", Input::Up));
    assert!(ui.input("draft", Input::Activate));
    assert!(ui.input("settings-close", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("draft", Input::Edit("/".into())));
    assert!(ui.input("draft", Input::Down));
    assert!(ui.input("draft", Input::Down));
    assert!(ui.input("send", Input::Activate));
    assert_eq!(ui.take_focus(), Some("model-query"));
    assert!(ui.input("model-query", Input::Cancel));
    assert!(ui.input("draft", Input::Edit("/ttI".into())));
    assert!(ui.node("slash-settings").is_some());
    assert!(ui.node("slash-model").is_none());
    assert!(ui.input("draft", Input::Cancel));
    assert_eq!(draft(&ui), "/ttI");
    assert!(ui.node("slash-settings").is_none());
    assert!(!ui.input("draft", Input::Up));
    assert!(ui.input("draft", Input::Edit("/HELP".into())));
    assert!(ui.input("slash-help", Input::Activate));
    assert_eq!(ui.take_focus(), Some("slash-close"));
    assert!(ui.node("slash-hint").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(draft(&ui), "");
    assert!(ui.node("reply").is_none());
    assert!(log.borrow().is_empty());
    send(&mut ui, "/tmp/settings");
    assert_eq!(log.borrow()[0].borrow().request.prompt, "/tmp/settings");
}

#[test]
fn sidebar_slash_clear_rejects_confirmation_when_the_draft_changed() {
    let (model, log) = test_model(None);
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Keep this");
    log.borrow()[0].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert!(ui.input("draft", Input::Edit("/clear".into())));
    assert!(ui.input("draft", Input::Activate));
    ui.dispatch(Action::Draft("Replacement".into()));
    assert!(ui.input("slash-confirm", Input::Activate));
    assert!(reply(&ui).text().contains("Keep this"));
    assert_eq!(draft(&ui), "Replacement");
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn sidebar_slash_clear_waits_for_idle_and_confirmation_then_resets_context() {
    let (mut ui, log) = window();
    send(&mut ui, "Earlier");
    let tx = log.borrow()[0].clone();
    for event in [
        Event::Session(Some("old".into())),
        Event::Text("prior content".into()),
    ] {
        tx.borrow_mut().send(event);
        ui.poll_local(|| {});
    }
    assert!(ui.input("draft", Input::Edit("/clear".into())));
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(draft(&ui), "/clear");
    assert!(ui.node("slash-confirm").is_none());
    tx.borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert!(ui.input("draft", Input::Activate));
    assert_eq!(ui.take_focus(), Some("slash-close"));
    assert!(ui.dismiss_dialog());
    assert_eq!(draft(&ui), "/clear");
    assert!(reply(&ui).text().contains("prior content"));
    assert!(ui.input("send", Input::Activate));
    assert!(ui.input("slash-confirm", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("reply").is_none());
    assert_eq!(draft(&ui), "");
    assert_eq!(log.borrow().len(), 1);
    send(&mut ui, "Next");
    let calls = log.borrow();
    let next = calls[1].borrow();
    assert_eq!(next.request.thread_id, calls[0].borrow().request.thread_id);
    assert_eq!(next.request.prompt, "Next");
    assert!(next.request.session.is_none());
    assert!(next.request.fresh_session);
}

#[test]
fn sidebar_model_slash_opens_picker_without_contacting_the_provider() {
    let (mut ui, log) = window();
    send(&mut ui, "/model");
    assert!(
        log.borrow().is_empty(),
        "the picker command reached the provider"
    );
    assert_eq!(ui.take_focus(), Some("model-query"));
    assert!(ui.input("model-query", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.node("send").unwrap().control.name(), "Send");
}

#[test]
fn sidebar_model_keyboard_search_and_effort_preserve_the_draft() {
    let (mut ui, log) = window();
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    assert!(ui.shortcut(peel::Shortcut::character('m', true, false), Some("draft")));
    assert!(!ui.input("draft", Input::Edit("covered".into())));
    assert!(ui.input("model-query", Input::Edit("openai 5.4".into())));
    assert!(ui.input("model-query", Input::Activate));
    assert_eq!(ui.take_focus(), Some("model-options"));
    assert!(ui.input("model-options", Input::Down));
    assert!(ui.input("model-options", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.node("model").unwrap().control.name(), "GPT-5.4");
    assert_eq!(ui.node("effort").unwrap().control.name(), "Medium");
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(log.borrow()[0].borrow().request.prompt, "keep 🍊");
}

#[test]
fn sidebar_model_catalog_is_cancellable_scoped_and_handles_legacy_disclosure() {
    use bruhs_models::delivery::writer_catalog::WriterCatalog;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let model = desktop_with_catalog(
        dir.path(),
        "codex/gpt-5.5".into(),
        move |path| {
            assert_eq!(path, root);
            let mut catalog = WriterCatalog::saved_model_metadata();
            catalog
                .models
                .iter_mut()
                .find(|m| m.id == "gpt-5.4")
                .unwrap()
                .is_legacy = true;
            Ok(catalog)
        },
        |_| panic!("picker must not send"),
    )
    .unwrap();
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("model", Input::Activate));
    let first = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.dismiss_dialog());
    assert!(ui.input("model", Input::Activate));
    assert!(!ui.complete(first));
    assert!(ui.node("model-loading").is_some());
    let second = ui.take_requests().pop().unwrap();
    assert!(ui.complete(second.run().unwrap()));
    let choices = |ui: &Session<_>| {
        let Control::List { rows, .. } = &ui.node("models").unwrap().control else {
            panic!()
        };
        rows.items()
            .iter()
            .map(|r| (r.id, r.label.to_string()))
            .collect::<Vec<_>>()
    };
    let rows = choices(&ui);
    assert!(!rows
        .iter()
        .any(|(_, l)| l == "GPT-5.4" || l.contains("Claude")));
    assert_eq!(
        rows.iter().filter(|(_, l)| l.contains("GPT-5.5")).count(),
        1
    );
    let older = rows.last().unwrap();
    assert_eq!(older.1, "Show older models");
    assert!(ui.input("models", Input::Open(older.0)));
    let old = choices(&ui)
        .into_iter()
        .find(|(_, l)| l == "GPT-5.4")
        .unwrap()
        .0;
    assert!(ui.input("model-query", Input::Edit("5.4".into())));
    assert!(!ui.input("models", Input::Open(old)));
    assert!(ui.shortcut(
        peel::Shortcut::character('1', false, false),
        Some("model-query")
    ));
    assert_eq!(ui.take_focus(), Some("model-options"));
    assert!(ui.input("favorite-model", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("claude/other".into())));
    assert!(!ui.input("model-query", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("codex/local-one".into())));
    assert!(ui.input("model-query", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui
        .node("model")
        .unwrap()
        .control
        .name()
        .contains("local-one"));
    assert!(ui.node("effort").is_none());
    assert!(ui.input("model", Input::Activate));
    let third = ui.take_requests().pop().unwrap();
    assert!(ui.complete(third.run().unwrap()));
    assert_eq!(choices(&ui)[0].1, "GPT-5.4");
}

#[test]
fn sidebar_model_discovery_failure_allows_manual_codex_only_when_enabled() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    for (error, enabled) in [
        (std::io::ErrorKind::Other, true),
        (std::io::ErrorKind::PermissionDenied, false),
    ] {
        let model = desktop_with_catalog(
            dir.path(),
            "codex/initial".into(),
            move |_| Err(std::io::Error::new(error, "Discovery unavailable")),
            |_| panic!("selection must not send"),
        )
        .unwrap();
        let mut ui = Session::new(model, 920., 650.);
        assert!(ui.input("model", Input::Activate));
        let result = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(result));
        assert!(ui.node("model-error").is_some());
        assert!(ui.input("model-query", Input::Edit("claude/custom".into())));
        assert!(!ui.input("model-query", Input::Activate));
        assert!(ui.input("model-query", Input::Edit("codex/manual".into())));
        assert_eq!(ui.input("model-query", Input::Activate), enabled);
        assert!(ui.dismiss_dialog());
        let label = ui.node("model").unwrap().control.name();
        assert!(label.contains(if enabled { "manual" } else { "initial" }));
    }
}

#[test]
fn general_chat_starts_unscoped_with_a_working_directory_and_locks_while_busy() {
    let home = bruhs_os::home_dir().unwrap().canonicalize().unwrap();
    let expected = home.to_str().unwrap().to_owned();
    let mut model = with_setup(
        None,
        "codex/test".into(),
        |_| unreachable!(),
        None,
        move |request| {
            assert!(!request.project_scoped);
            assert_eq!(request.project_path.as_ref(), Some(&expected));
            assert!(request.session.is_none());
            Box::new(Stream(Rc::new(RefCell::new(Producer {
                request,
                events: VecDeque::new(),
                waker: None,
                dropped: false,
            }))))
        },
    )
    .unwrap();
    model
        .projects
        .push(crate::projects::Project::from_directory(&home).unwrap());
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("draft", Input::Edit("first draft".into())));
    assert!(ui.input("choose", Input::Activate));
    assert!(ui.input("projects", Input::Open(0)));
    assert!(ui.node("hero-project").is_some());
    assert!(ui.input("new", Input::Activate));
    assert!(ui.input("command-results", Input::Open(7)));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("choose").is_some());
    assert_eq!(ui.model().threads.len(), 2);
    send(&mut ui, "general");
    assert!(!ui.input("project-crumb", Input::Activate));
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui.input("hero-project", Input::Activate));
    assert!(ui.input("clear-project", Input::Activate));
    assert!(ui.node("choose").is_some());
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor { value, .. } if value == "first draft")
    );
    send(&mut ui, "another");
}

#[test]
fn sidebar_live_composer_project_heading_opens_picker_and_preserves_draft() {
    let project = bruhs_os::temp::tempdir().unwrap();
    let name = "A folder with a long project name 🍊";
    let root = project.path().join(name);
    std::fs::create_dir(&root).unwrap();
    let app = desktop_in(&root, "codex/fixture".into(), |_| {
        panic!("changed project submitted a turn")
    })
    .unwrap();
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    for width in [1280., 680., 390., 320.] {
        ui.resize(width, 640.);
        let picker = ui
            .node("hero-project")
            .expect("project name must open the folder picker");
        assert_eq!(picker.control.name(), name);
        if width == 1280. {
            let prefix = ui.node("hero").unwrap();
            let cells = u16::try_from(prefix.control.name().chars().count()).unwrap();
            let em = f64::from(bruhs_ui::tokens::CHAT_HERO_SIZE);
            let advance = (picker.bounds.x - prefix.bounds.x) / f64::from(cells);
            assert!(
                (0.58 * em..=0.65 * em).contains(&advance),
                "project heading has excess space"
            );
        }
        assert!(picker.bounds.width >= 90. && picker.bounds.x + picker.bounds.width <= width);
        assert!(ui.input("hero-project", Input::Activate));
        assert_eq!(ui.take_focus(), Some("project-filter"));
        assert!(ui.node("clear-project").is_none());
        assert!(ui.input("cancel-project", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(
            matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="unsent")
        );
    }
    let (mut fixed, _) = window();
    assert!(!fixed.input("hero-project", Input::Activate));
}

#[test]
fn panel_chat_keeps_the_short_sign_in_prompt_inline_and_retry_readable() {
    use bruhs_models::logic::cli_login::CliSetupStep;
    let project = bruhs_os::temp::tempdir().unwrap();
    let account = Account::new(|_, op| {
        std::future::ready(AccountStatus::Needs(match op {
            AccountOperation::Login => CliSetupStep::SignInIncomplete,
            _ => CliSetupStep::SignIn,
        }))
    });
    let app = desktop_with_setup(
        project.path(),
        "codex/fixture".into(),
        |_| panic!("catalog"),
        Some(account),
        |_| panic!("unexpected turn"),
    )
    .unwrap();
    let mut ui = Session::new(app, 740., 900.);
    ui.poll_local(|| {});
    let bounds = |ui: &Session<_>, key| ui.node(key).expect("visible control").bounds;
    let draft = bounds(&ui, "draft");
    assert!(
        (draft.x - 269.).abs() < 0.01 && (draft.width - 450.).abs() < 0.01,
        "{draft:?}"
    );
    let detail = bounds(&ui, "setup-detail");
    let login = bounds(&ui, "setup-login");
    assert!(detail.x + detail.width <= login.x && detail.height >= 36.);
    assert!(login.y < detail.y + detail.height);
    assert!(login.x + login.width <= bounds(&ui, "setup-check").x);
    if cfg!(target_os = "macos") {
        assert!(ui.node("setup-provider").is_some());
    }
    ui.resize(640., 900.);
    let detail = bounds(&ui, "setup-detail");
    if cfg!(target_os = "macos") {
        assert_eq!(bounds(&ui, "draft").width, 350.);
        let login = bounds(&ui, "setup-login");
        assert!(detail.x + detail.width <= login.x);
        assert!(bounds(&ui, "setup-title").height >= 40. && detail.height >= 72.);
        ui.resize(360., 900.);
        let detail = bounds(&ui, "setup-detail");
        assert!(bounds(&ui, "setup-login").y >= detail.y + detail.height);
    } else {
        assert!(bounds(&ui, "setup-login").y >= detail.y + detail.height);
    }
    ui.resize(740., 900.);
    assert!(ui.input("setup-login", Input::Activate));
    ui.poll_local(|| {});
    let command = bounds(&ui, "setup-command");
    assert!(bounds(&ui, "setup-login").y >= command.y + command.height);
}

#[test]
fn sidebar_live_composer_retains_setup_guidance_after_recheck() {
    use bruhs_models::logic::cli_login::CliSetupStep;
    let project = bruhs_os::temp::tempdir().unwrap();
    let account = Account::new(|_, op| {
        std::future::ready(AccountStatus::Needs(match op {
            AccountOperation::Login => CliSetupStep::SignInIncomplete,
            _ => CliSetupStep::SignIn,
        }))
    });
    let app = desktop_with_setup(
        project.path(),
        "codex/fixture".into(),
        |_| panic!("catalog"),
        Some(account),
        |_| panic!("unexpected turn"),
    )
    .unwrap();
    let mut ui = Session::new(app, 1280., 740.);
    ui.poll_local(|| {});
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    let detail = |ui: &Session<_>| ui.node("setup-detail").unwrap().control.name().to_owned();
    assert_eq!(detail(&ui), "Connect your account to start chatting.");
    assert!(ui.input("setup-check", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(detail(&ui), "Connect your account to start chatting.");
    assert_eq!(
        ui.node("setup-note").unwrap().control.name(),
        "Checked again: still signed out."
    );
    assert!(ui.input("setup-login", Input::Activate));
    assert!(ui.node("setup-note").is_none());
    ui.poll_local(|| {});
    assert_eq!(
        detail(&ui),
        "Run this in a terminal on this computer, then check again."
    );
    assert_eq!(
        ui.node("setup-command").unwrap().control.name(),
        "codex login"
    );
    assert!(ui.input("setup-copy", Input::Activate));
    assert_eq!(ui.node("setup-copy").unwrap().control.name(), "Retry copy");
    let clipboard = Rc::new(RefCell::new(Vec::new()));
    let sink = clipboard.clone();
    ui.set_clipboard_writer(move |value| {
        sink.borrow_mut().push(value.to_owned());
        true
    });
    assert!(ui.input("setup-copy", Input::Activate));
    assert_eq!(clipboard.borrow().as_slice(), ["codex login"]);
    assert_eq!(ui.node("setup-copy").unwrap().control.name(), "Copied");
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="unsent")
    );
    assert!(ui.input("setup-check", Input::Activate));
    assert!(!ui.input("setup-copy", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("setup-copy").unwrap().control.name(),
        "Copy command"
    );
    assert_eq!(clipboard.borrow().len(), 1);
    assert!(!ui.input("send", Input::Activate));
}

#[cfg(target_os = "macos")]
#[test]
fn sidebar_live_composer_send_matches_desktop_and_restores_after_interrupt() {
    let (mut ui, log) = window();
    for enabled in [false, true, false] {
        let send = ui.node("send").unwrap();
        assert_eq!((send.bounds.width, send.bounds.height), (32., 32.));
        let Control::Button {
            style: Some(style),
            enabled: actual,
            ..
        } = &send.control
        else {
            panic!("missing Send style");
        };
        assert_eq!(*actual, enabled);
        assert_eq!(style.accessibility_label.as_deref(), Some("Send message"));
        assert!(style.icon_only && style.svg.is_some());
        if enabled {
            assert!(ui.input("send", Input::Activate));
            assert_eq!(ui.node("send").unwrap().control.name(), "Interrupt");
            assert!(ui.input("send", Input::Activate));
            assert!(log.borrow()[0].borrow().dropped);
        } else {
            assert!(!ui.input("send", Input::Activate));
            assert!(ui.input("draft", Input::Edit("hello".into())));
        }
    }
}

#[test]
fn sidebar_model_controls_remain_reachable_with_a_narrow_composer() {
    let (mut ui, _) = window();
    for width in [320., 375., 390., 680., 800., 1280.] {
        ui.resize(width, 650.);
        let send = ui.node("send").unwrap().bounds;
        let sized = if cfg!(target_os = "macos") {
            send.width == send.height
                && send.width
                    == if width < bruhs_models::logic::layout::SM_BREAKPOINT {
                        44.
                    } else {
                        32.
                    }
        } else {
            send.width >= 80.
        };
        assert!(sized && send.x + send.width <= width, "{width} {send:?}");
        assert!(ui.input("model", Input::Activate));
        for key in ["model-query", "models", "close-model"] {
            let rect = ui.node(key).unwrap().bounds;
            assert!(
                rect.width > 20. && rect.height > 20. && rect.x + rect.width <= width,
                "{key} {width} {rect:?}"
            );
        }
        assert!(ui.dismiss_dialog());
    }
}

#[test]
fn sidebar_setup_preserves_retry_instructions_and_fits_the_composer() {
    use bruhs_models::logic::cli_login::CliSetupStep;
    let project = bruhs_os::temp::tempdir().unwrap();
    let account = Account::new(|_, op| {
        std::future::ready(AccountStatus::Needs(match op {
            AccountOperation::Login => CliSetupStep::SignInIncomplete,
            _ => CliSetupStep::SignIn,
        }))
    });
    let app = desktop_with_setup(
        project.path(),
        "codex/fixture".into(),
        |_| panic!("catalog"),
        Some(account),
        |_| panic!("send"),
    )
    .unwrap();
    let mut ui = Session::new(app, 1280., 740.);
    assert!(!ui.input("setup-check", Input::Activate));
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    assert!(!ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("setup-login", Input::Activate));
    assert!(!ui.input("setup-login", Input::Activate));
    ui.poll_local(|| {});
    for width in [1280., 920., 680., 390., 320.] {
        ui.resize(width, 640.);
        let login = ui.node("setup-login").unwrap().bounds;
        let check = ui.node("setup-check").unwrap().bounds;
        let draft = ui.node("draft").unwrap().bounds;
        assert!(
            login.width >= 143. && check.width >= 104.,
            "{width}: {login:?} {check:?}"
        );
        assert!(login.x >= 0. && login.x + login.width <= check.x);
        assert!(check.x + check.width <= width && check.y + check.height <= draft.y);
    }
    assert!(ui.input("setup-check", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui
        .node("setup-command")
        .unwrap()
        .control
        .name()
        .contains("codex login"));
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="unsent")
    );
}

#[test]
fn sidebar_setup_retires_the_previous_projects_probe() {
    use std::{cell::Cell, path::Path};
    let mut sidebar = build(
        "First".into(),
        Some("/first".into()),
        "codex/fixture".into(),
        Box::new(|_| panic!("disabled send")),
    );
    sidebar.projects.push(crate::projects::Project {
        name: "Second".into(),
        path: "/second".into(),
    });
    let checks = Rc::new(Cell::new(0));
    let count = checks.clone();
    let stale = Rc::new(RefCell::new(None));
    let old = stale.clone();
    sidebar.live.as_mut().unwrap().account = Some(Account::new(move |project, op| {
        assert_eq!(op, AccountOperation::Initial);
        count.set(count.get() + 1);
        let old = old.clone();
        poll_fn(move |cx| {
            if project == Path::new("/first") {
                assert!(old.borrow().is_none(), "retired probe was polled again");
                old.replace(Some(cx.waker().clone()));
                Poll::Pending
            } else {
                assert_eq!(project, Path::new("/second"));
                Poll::Ready(AccountStatus::Disabled)
            }
        })
    }));
    let mut ui = Session::new(sidebar, 1280., 740.);
    ui.poll_local(|| {});
    ui.dispatch(Action::SetProject(Some(1)));
    ui.poll_local(|| {});
    stale.borrow().as_ref().unwrap().wake_by_ref();
    ui.dispatch(Action::SetProject(Some(1)));
    ui.poll_local(|| {});
    assert_eq!(checks.get(), 2);
    assert_eq!(
        ui.node("setup-title").unwrap().control.name(),
        "Codex is disabled"
    );
    assert!(ui.input("draft", Input::Edit("keep".into())));
    assert!(!ui.input("send", Input::Activate));
}

#[test]
fn sidebar_permission_is_bound_to_the_visible_thread_turn_and_prompt() {
    use std::sync::{Arc, Mutex};
    let log = Arc::new(Mutex::new(Vec::new()));
    let ask = |id: &str, file: &'static str| {
        let log = log.clone();
        Event::Permission(Permission::new(
            id.into(),
            "Read",
            &serde_json::json!({"file_path":file,"limit":42}),
            move |allow| {
                log.lock().unwrap().push((file, allow));
                std::future::ready(true)
            },
        ))
    };
    let (mut ui, producers) = window();
    send(&mut ui, "first");
    let first = producers.borrow()[0].clone();
    first.borrow_mut().send(Event::Text("Partial 🍊".into()));
    ui.poll_local(|| {});
    let before = reply(&ui);
    first.borrow_mut().send(ask("same", "a.txt"));
    ui.poll_local(|| {});
    let Control::Button { action, .. } = &ui.node("permission-approve").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("new", Input::Activate));
    assert!(ui.node("permission-title").is_none());
    send(&mut ui, "second");
    let second = producers.borrow()[1].clone();
    second.borrow_mut().send(ask("same", "b.txt"));
    ui.poll_local(|| {});
    ui.dispatch(stale.clone());
    ui.poll_local(|| {});
    assert!(log.lock().unwrap().is_empty());
    assert_eq!(
        ui.node("permission-summary").unwrap().control.name(),
        "Read: b.txt"
    );
    assert!(ui.input("permission-deny", Input::Activate));
    assert!(!ui.input("permission-approve", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(*log.lock().unwrap(), [("b.txt", false)]);
    assert!(ui.input("threads", Input::Open(0)));
    first
        .borrow_mut()
        .send(Event::PermissionCancelled("unrelated".into()));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("permission-summary").unwrap().control.name(),
        "Read: a.txt"
    );
    first
        .borrow_mut()
        .send(Event::PermissionCancelled("same".into()));
    ui.poll_local(|| {});
    assert!(ui.node("permission-title").is_none());
    first.borrow_mut().send(ask("same", "c.txt"));
    ui.poll_local(|| {});
    ui.dispatch(stale.clone());
    ui.poll_local(|| {});
    let Control::Document { text, .. } = &ui.node("permission-input").unwrap().control else {
        panic!()
    };
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&text.text()).unwrap(),
        serde_json::json!({"file_path":"c.txt","limit":42})
    );
    assert_eq!(reply(&ui).text(), before.text());
    assert_eq!(*log.lock().unwrap(), [("b.txt", false)]);
    assert!(ui.input("permission-approve", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(*log.lock().unwrap(), [("b.txt", false), ("c.txt", true)]);
    first.borrow_mut().send(ask("third", "d.txt"));
    ui.poll_local(|| {});
    assert!(ui.input("send", Input::Activate));
    assert!(first.borrow().dropped);
    assert!(ui.node("permission-title").is_none());
    send(&mut ui, "next");
    producers.borrow()[2]
        .borrow_mut()
        .send(ask("same", "a.txt"));
    ui.poll_local(|| {});
    ui.dispatch(stale);
    ui.poll_local(|| {});
    assert_eq!(log.lock().unwrap().len(), 2);
}

#[test]
fn sidebar_permission_delivery_failure_stops_the_turn_and_holds_the_queue() {
    let (mut ui, producers) = window();
    send(&mut ui, "first");
    send(&mut ui, "later");
    let turn = producers.borrow()[0].clone();
    turn.borrow_mut().send(Event::Permission(Permission::new(
        "a".into(),
        "Write",
        &serde_json::json!({"file_path":"fixture","content":"data"}),
        |_| std::future::ready(false),
    )));
    ui.poll_local(|| {});
    for width in [1280., 680., 390., 320.] {
        ui.resize(width, 640.);
        let approve = ui.node("permission-approve").unwrap().bounds;
        let deny = ui.node("permission-deny").unwrap().bounds;
        let review = ui.node("permission-input").unwrap().bounds;
        assert!(review.height >= 60. && review.y + review.height <= deny.y);
        assert!(
            deny.width > 95.
                && deny.x + deny.width <= approve.x
                && approve.x + approve.width <= width
        );
    }
    assert!(ui.input("permission-approve", Input::Activate));
    ui.poll_local(|| {});
    assert!(turn.borrow().dropped);
    assert!(ui.node("permission-title").is_none());
    assert!(reply(&ui).text().contains("did not get your answer"));
    assert_eq!(producers.borrow().len(), 1);
    assert_eq!(ui.node("send").unwrap().control.name(), "Resume");
}

#[test]
fn sidebar_permission_withdrawal_and_interrupt_release_pending_delivery() {
    use std::sync::Arc;
    for interrupt in [false, true] {
        let (mut ui, producers) = window();
        send(&mut ui, "review");
        let turn = producers.borrow()[0].clone();
        let guard = Arc::new(());
        let probe = Arc::downgrade(&guard);
        turn.borrow_mut().send(Event::Permission(Permission::new(
            "pending".into(),
            "Read",
            &serde_json::json!({"file_path": "fixture"}),
            move |_| {
                let guard = guard.clone();
                async move {
                    let _guard = guard;
                    std::future::pending().await
                }
            },
        )));
        ui.poll_local(|| {});
        assert!(ui.input("permission-approve", Input::Activate));
        ui.poll_local(|| {});
        assert!(probe.upgrade().is_some());
        assert!(!ui.input("permission-deny", Input::Activate));
        if interrupt {
            assert!(ui.input("send", Input::Activate));
        } else {
            turn.borrow_mut()
                .send(Event::PermissionCancelled("pending".into()));
            ui.poll_local(|| {});
        }
        assert!(probe.upgrade().is_none());
        assert!(ui.node("permission-title").is_none());
        assert_eq!(turn.borrow().dropped, interrupt);
    }
}

#[test]
fn sidebar_question_only_advances_a_mounted_page_and_submits_once() {
    use bruhs_models::logic::user_question::{QuestionReply, CHOICE_ADVANCE_DELAY_MS};
    use std::sync::{Arc, Mutex};
    let (mut ui, log) = window();
    let sent = Arc::new(Mutex::new(Vec::new()));
    let ask = || {
        let sent = sent.clone();
        Event::Permission(Permission::question("same".into(),serde_json::json!({
            "questions":[
                {"question":"What?","options":[{"label":"A"},{"label":"B"}]},
                {"question":"When?","allowCustom":false,"options":[{"label":"Today"},{"label":"Later"}]}
            ]
        }),move |answer| {
            sent.lock().unwrap().push(answer);
            std::future::ready(true)
        }).unwrap())
    };
    send(&mut ui, "first");
    let turn = log.borrow()[0].clone();
    turn.borrow_mut().send(ask());
    ui.poll_local(|| {});
    let Control::Button { action, .. } = &ui.node("question-next").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    for key in ["draft", "filter", "question-text"] {
        assert!(!ui.digit('1', Some(key)));
    }
    assert!(ui.digit('1', Some("question-body")));
    let timer = ui.take_requests().pop().unwrap();
    assert_eq!(
        timer.delay(),
        Some(std::time::Duration::from_millis(
            CHOICE_ADVANCE_DELAY_MS.into()
        ))
    );
    assert!(!ui.complete_with_focus(timer.run().unwrap(), |key| key == "question-text"));
    assert!(ui.digit('2', None));
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("question-toggle", Input::Activate));
    assert!(!ui.complete(old));
    assert!(!ui.digit('1', None));
    assert!(ui.input("question-toggle", Input::Activate));
    assert!(ui.digit('1', None));
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("new", Input::Activate));
    assert!(ui.input("threads", Input::Open(0)));
    assert!(!ui.complete(old));
    assert!(ui.node("question-text").is_some());
    assert!(ui.digit('2', None));
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    turn.borrow_mut()
        .send(Event::PermissionCancelled("same".into()));
    ui.poll_local(|| {});
    turn.borrow_mut().send(ask());
    ui.poll_local(|| {});
    ui.complete(old);
    ui.dispatch(stale.clone());
    assert!(!ui.input("question-next", Input::Activate));
    for digit in ['1', '2'] {
        assert!(ui.digit(digit, None));
        let timer = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.complete(timer));
        ui.dispatch(stale.clone());
        ui.poll_local(|| {});
    }
    let sent = sent.lock().unwrap().clone();
    let [QuestionReply::Answer { answers }] = sent.as_slice() else {
        panic!("expected one reply")
    };
    assert_eq!(answers[0].selected, [0]);
    assert_eq!(answers[1].selected, [1]);
    assert!(ui.node("question-toggle").is_none());
}

#[test]
fn sidebar_question_keeps_answers_after_delivery_failure_until_explicit_retry() {
    use bruhs_models::logic::user_question::QuestionReply;
    use std::sync::{Arc, Mutex};
    let (mut ui, log) = window();
    send(&mut ui, "ask");
    let turn = log.borrow()[0].clone();
    let attempts = Arc::new(Mutex::new(Vec::new()));
    let record = attempts.clone();
    let ask = Permission::question(
        "q".into(),
        serde_json::json!({"questions":[{"question":"When?"}]}),
        move |reply| {
            let mut log = record.lock().unwrap();
            log.push(reply);
            std::future::ready(log.len() > 1)
        },
    )
    .unwrap();
    turn.borrow_mut().send(Event::Permission(ask));
    ui.poll_local(|| {});
    assert!(ui.input("question-text", Input::Edit("mañana".into())));
    let Control::Button { action, .. } = &ui.node("question-next").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("question-next", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("question-delivery-error").is_some());
    assert!(!turn.borrow().dropped);
    assert!(
        matches!(&ui.node("question-text").unwrap().control, Control::Editor { value, .. } if value == "mañana")
    );
    ui.dispatch(stale);
    ui.poll_local(|| {});
    assert_eq!(attempts.lock().unwrap().len(), 1);
    assert!(ui.input("question-text", Input::Edit("Friday".into())));
    assert!(ui.input("question-next", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("question-toggle").is_none());
    let recorded = attempts.lock().unwrap().clone();
    let [QuestionReply::Answer { answers: first }, QuestionReply::Answer { answers: second }] =
        recorded.as_slice()
    else {
        panic!("expected a failed answer and a retry")
    };
    assert_eq!(first[0].text, "mañana");
    assert_eq!(second[0].text, "Friday");
}

#[test]
fn sidebar_question_keeps_long_previews_and_rejects_incomplete_or_oversize_text() {
    use bruhs_models::logic::user_question::MAX_ANSWER_BYTES;
    assert!(
        Permission::question("bad".into(), serde_json::json!({"questions":[]}), |_| {
            std::future::ready(true)
        })
        .is_none()
    );
    let (mut ui, log) = window();
    send(&mut ui, "first");
    let ask = Permission::question(
        "ask".into(),
        serde_json::json!({"questions":[
        {"question":"Which items?","multiSelect":true,"options":[
            {"label":"A","preview":format!("**Details** {} END", "中文 ".repeat(100))},
            {"label":"B"},{"label":"C"},{"label":"D"}]}
        ]}),
        |_| async { panic!("draft was submitted") },
    )
    .unwrap();
    let turn = log.borrow()[0].clone();
    turn.borrow_mut().send(Event::Permission(ask));
    ui.poll_local(|| {});
    assert!(ui
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains("Needs an answer"));
    assert!(!ui.input("question-next", Input::Activate));
    for (w, h) in [(1280., 740.), (640., 480.), (320., 540.), (390., 800.)] {
        ui.resize(w, h);
        let reply = ui.node("reply").unwrap().bounds;
        assert!(reply.height >= 32., "transcript at {w} × {h}: {reply:?}");
        assert!(ui.node("notice").unwrap().bounds.height >= 16.);
        for name in [
            "question-toggle",
            "question-body",
            "question-choice-3",
            "question-text",
            "question-skip",
            "question-next",
            "draft",
        ] {
            let b = ui.node(name).unwrap().bounds;
            assert!(
                b.height >= 24.
                    && b.width >= 60.
                    && b.x >= 0.
                    && b.x + b.width <= w + 0.01
                    && b.y + b.height <= h + 0.01,
                "{name}: {b:?}"
            );
        }
    }
    let Control::Document { text, .. } = &ui.node("question-body").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains(" END"));
    assert!(ui.input(
        "question-text",
        Input::Edit("🍊".repeat(MAX_ANSWER_BYTES / 4 + 1))
    ));
    assert!(ui.node("question-error").is_some());
    assert!(!ui.input("question-next", Input::Activate));
    assert!(ui.input("question-text", Input::Edit("fixed".into())));
    assert!(ui.node("question-error").is_none());
    assert!(ui.digit('2', None));
    assert!(ui.digit('2', None));
    assert!(work(&mut ui).is_empty());
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    assert!(turn.borrow().dropped);
    assert!(ui.node("question-toggle").is_none());
}

fn choose(ui: &mut Session<impl App>, paths: Vec<std::path::PathBuf>) {
    assert!(ui.input("attach", Input::Activate));
    let picker = ui.take_file_prompt().unwrap();
    assert!(ui.complete(picker.finish(Ok(paths)).unwrap()));
}

fn copy_next(ui: &mut Session<impl App>) {
    let mut jobs = work(ui);
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
}

fn test_store() -> FileStore {
    FileStore::new(
        |name, _| {
            Ok(UploadedFile {
                name: name.into(),
                path: format!("private/{name}"),
            })
        },
        |path| path.starts_with("private/"),
    )
}

#[test]
fn archived_attachment_finishes_on_its_own_thread() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "hello").unwrap();
    let (mut ui, log) = window_with_store(Some(test_store()));
    choose(&mut ui, vec![path]);
    assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
    copy_next(&mut ui);
    assert!(ui.node("file-name").is_none());
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-archived", Input::Activate));
    assert!(ui.input("archive-list", Input::ContextMenu(0, "restore")));
    assert!(ui.input("settings-close", Input::Activate));
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui.input("send", Input::Activate));
    assert!(log.borrow()[0]
        .borrow()
        .request
        .prompt
        .contains("private/a.txt"));
}

#[test]
fn attachments_follow_draft_across_threads_and_ignore_removed_uploads() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "hello").unwrap();
    let (mut ui, log) = window_with_store(Some(test_store()));
    choose(&mut ui, vec![]);
    assert!(ui.node("file-name").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("attach", Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    assert!(ui.input("new", Input::Activate));
    ui.take_focus();
    assert!(ui.complete(prompt.finish(Ok(vec![path.clone()])).unwrap()));
    assert_eq!(ui.take_focus(), None);
    assert!(ui.node("file-name").is_none());
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui
        .node("file-name")
        .unwrap()
        .control
        .name()
        .contains("a.txt"));
    assert!(ui.input("remove-file", Input::Activate));
    choose(&mut ui, vec![path]);
    copy_next(&mut ui);
    assert!(!ui.input("send", Input::Activate));
    copy_next(&mut ui);
    assert!(ui.input("send", Input::Activate));
    assert_eq!(
        log.borrow()[0].borrow().request.prompt,
        "Attached: a.txt\n\nRead these attached files\na.txt private/a.txt"
    );
    assert!(ui.node("file-name").is_none());
}

#[test]
fn attachments_failed_copy_retries_original_bytes_and_turn_reuses_receipt() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("sample.md");
    std::fs::write(&path, "orange").unwrap();
    let first = AtomicBool::new(true);
    let store = FileStore::new(
        move |name, bytes| {
            assert_eq!(bytes, b"orange");
            if first.swap(false, Ordering::Relaxed) {
                return Err(bruhs_models::logic::attachments::UPLOAD_DID_NOT_FINISH);
            }
            Ok(UploadedFile {
                name: name.into(),
                path: "private/receipt".into(),
            })
        },
        |p| p == "private/receipt",
    );
    let (mut ui, log) = window_with_store(Some(store));
    choose(&mut ui, vec![path.clone()]);
    assert!(ui.input("draft", Input::Edit("read it".into())));
    assert!(!ui.input("send", Input::Activate));
    copy_next(&mut ui);
    std::fs::remove_file(path).unwrap();
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.input("retry-file", Input::Activate));
    copy_next(&mut ui);
    assert!(ui.input("send", Input::Activate));
    let expected =
        "read it\n\nAttached: sample.md\n\nRead these attached files\nsample.md private/receipt";
    assert_eq!(log.borrow()[0].borrow().request.prompt, expected);
    assert_eq!(reply(&ui).text().matches("sample.md").count(), 1);
    assert!(!reply(&ui).text().contains("private/"));
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Failed("failed".into()));
    ui.poll_local(|| {});
    assert!(ui.input("retry", Input::Activate));
    assert_eq!(log.borrow()[1].borrow().request.prompt, expected);
    assert_eq!(reply(&ui).text().matches("sample.md").count(), 1);
}

#[test]
fn attachments_queue_leaves_files_for_next_direct_send() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("a.md");
    std::fs::write(&path, "orange").unwrap();
    let (mut ui, log) = window_with_store(Some(test_store()));
    send(&mut ui, "first");
    choose(&mut ui, vec![path]);
    send(&mut ui, "second");
    copy_next(&mut ui);
    log.borrow()[0].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert_eq!(log.borrow()[1].borrow().request.prompt, "second");
    log.borrow()[1].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert!(ui.input("send", Input::Activate));
    assert_eq!(
        log.borrow()[2].borrow().request.prompt,
        "Attached: a.md\n\nRead these attached files\na.md private/a.md"
    );
}

#[test]
fn attachments_invalid_batch_never_reaches_storage_or_provider() {
    use bruhs_models::logic::attachments::*;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let empty = dir.path().join("empty");
    let large = dir.path().join("large.png");
    std::fs::write(&empty, "").unwrap();
    std::fs::File::create(&large)
        .unwrap()
        .set_len(MAX_IMAGE_BYTES + 1)
        .unwrap();
    let (mut ui, log) = window_with_store(Some(FileStore::new(
        |_, _| panic!("invalid upload"),
        |_| false,
    )));
    choose(&mut ui, vec![empty, large, dir.path().to_owned()]);
    ui.resize(320., 640.);
    for _ in 0..3 {
        copy_next(&mut ui);
    }
    for expected in [COULD_NOT_READ, IMAGE_TOO_LARGE, EMPTY_FILE] {
        assert_eq!(ui.node("file-status").unwrap().control.name(), expected);
        assert!(!ui.input("send", Input::Activate));
        assert!(ui.input("remove-file", Input::Activate));
    }
    assert!(log.borrow().is_empty());
    assert!(ui.node("file-name").is_none());
}

fn file_control_fits(key: &str, window: f64, width: f64, height: f64) -> bool {
    match key {
        "stash" if cfg!(target_os = "macos") => {
            (width, height)
                == if window < bruhs_models::logic::layout::SM_BREAKPOINT {
                    (44., 44.)
                } else {
                    (30., 24.)
                }
        }
        "attach" | "capture" => {
            width == height
                && width
                    == if window < bruhs_models::logic::layout::SM_BREAKPOINT {
                        44.
                    } else {
                        32.
                    }
        }
        _ => width >= 31.,
    }
}

#[test]
fn attachments_fit_the_narrow_footer_while_idle_and_streaming() {
    let (mut ui, _log) = window_with_store(Some(test_store()));
    for streaming in [false, true] {
        if streaming {
            send(&mut ui, "hello");
        }
        for width in [320., 340., 350., 390., 420., 440., 680., 800., 1280.] {
            ui.resize(width, 640.);
            let mut edge = 0.;
            for key in ["attach", "stash", "model", "send"] {
                let rect = ui.node(key).unwrap().bounds;
                assert!(
                    rect.x >= edge
                        && file_control_fits(key, width, rect.width, rect.height)
                        && rect.x + rect.width <= width - 12.,
                    "{key} width {width} streaming {streaming} bounds {rect:?}"
                );
                edge = rect.x + rect.width;
            }
        }
    }
}

#[test]
fn attachments_retry_reports_a_missing_copy_and_keeps_the_failed_turn() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("source");
    let copy = dir.path().join("receipt");
    std::fs::write(&path, "sample").unwrap();
    let dest = copy.clone();
    let store = FileStore::new(
        move |name, bytes| {
            std::fs::write(&dest, bytes).unwrap();
            Ok(UploadedFile {
                name: name.into(),
                path: dest.to_str().unwrap().into(),
            })
        },
        |path| std::path::Path::new(path).is_file(),
    );
    let (mut ui, log) = window_with_store(Some(store));
    choose(&mut ui, vec![path]);
    copy_next(&mut ui);
    send(&mut ui, "first request");
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Failed("turn failed".into()));
    ui.poll_local(|| {});
    std::fs::remove_file(copy).unwrap();
    assert!(ui.input("draft", Input::Edit("unrelated draft".into())));
    assert!(ui.input("retry", Input::Activate));
    assert_eq!(log.borrow().len(), 1);
    assert!(reply(&ui).text().contains("turn failed"));
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="unrelated draft")
    );
    assert!(ui
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains("Attach the file again"));
    send(&mut ui, "next request");
    assert!(!ui
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains("Attach the file again"));
}

fn captured() -> WindowCapture {
    WindowCapture {
        image: include_bytes!("../../assets/camera@3x.png").to_vec(),
        text: Ok("selected window text 🍊".into()),
    }
}

#[test]
fn window_capture_is_exclusive_and_stays_on_the_original_thread() {
    let store = test_store().with_window_capture(
        || Ok(Some(captured())),
        |_| panic!("inactive thread feedback"),
    );
    let (mut ui, log) = window_with_store(Some(store));
    assert!(ui.input("draft", Input::Edit("Explain".into())));
    assert!(ui.input("capture", Input::Activate));
    assert!(!ui.input("capture", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("new", Input::Activate));
    assert!(ui.input("draft", Input::Edit("other".into())));
    ui.take_focus();
    for _ in 0..3 {
        copy_next(&mut ui);
    }
    assert_eq!(ui.take_focus(), None);
    assert!(ui.node("file-name").is_none());
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui
        .node("file-name")
        .unwrap()
        .control
        .name()
        .contains("window-text.txt"));
    assert!(ui.input("send", Input::Activate));
    let prompt = log.borrow()[0].borrow().request.prompt.clone();
    assert_eq!(
        prompt,
        "Explain\n\nAttached: window.png\nAttached: window-text.txt\n\n\
         Read these attached files\nwindow.png private/window.png\n\
         window-text.txt private/window-text.txt"
    );
    assert_eq!(reply(&ui).text().matches("window.png").count(), 1);
    assert!(!reply(&ui).text().contains("private/"));
}

#[test]
fn window_capture_cancel_error_then_text_failure_preserves_the_image_and_existing_draft() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static FEEDBACK: AtomicUsize = AtomicUsize::new(0);
    let attempt = AtomicUsize::new(0);
    let store = test_store().with_window_capture(
        move || match attempt.fetch_add(1, Ordering::Relaxed) {
            0 => Ok(None),
            1 => Err("Permission denied".into()),
            _ => Ok(Some(WindowCapture {
                text: Err("Text unavailable".into()),
                ..captured()
            })),
        },
        |image| {
            assert_eq!(image, captured().image);
            FEEDBACK.fetch_add(1, Ordering::Relaxed);
        },
    );
    let (mut ui, log) = window_with_store(Some(store));
    assert!(ui.input("draft", Input::Edit("explain".into())));
    for expected in [None, Some("Permission denied"), Some("Uploading…")] {
        assert!(ui.input("capture", Input::Activate));
        copy_next(&mut ui);
        assert_eq!(ui.node("file-status").map(|n| n.control.name()), expected);
        assert!(
            matches!(&ui.node("draft").unwrap().control, Control::Editor { value, .. } if value == "explain")
        );
    }
    assert_eq!(FEEDBACK.load(Ordering::Relaxed), 1);
    assert!(!ui.input("send", Input::Activate));
    copy_next(&mut ui);
    assert_eq!(
        ui.node("file-status").unwrap().control.name(),
        "Text unavailable"
    );
    assert!(ui.input("send", Input::Activate));
    assert_eq!(
        log.borrow()[0].borrow().request.prompt,
        "explain\n\nAttached: window.png\n\nRead these attached files\nwindow.png private/window.png"
    );
}

#[test]
fn window_capture_respects_an_in_flight_upload_and_discarded_result() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    std::fs::write(&path, "draft").unwrap();
    let store = test_store().with_window_capture(|| Ok(Some(captured())), |_| {});
    let (mut ui, log) = window_with_store(Some(store));
    choose(&mut ui, vec![path]);
    let original = ui.take_requests().pop().unwrap();
    assert!(ui.input("capture", Input::Activate));
    copy_next(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("remove-file", Input::Activate));
    assert!(ui.complete(original.run().unwrap()));
    copy_next(&mut ui);
    assert!(ui.input("send", Input::Activate));
    let prompt = log.borrow()[0].borrow().request.prompt.clone();
    assert!(prompt.ends_with("notes.md private/notes.md\nwindow.png private/window.png"));
    assert!(!prompt.contains("window-text"));
    assert!(ui.input("capture", Input::Activate));
    let request = ui.take_requests().pop().unwrap();
    drop(ui);
    assert!(request.run().is_none());
    let (plain, _) = window_with_store(Some(test_store()));
    assert!(plain.node("capture").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn window_capture_fits_beside_saved_prompts_during_queue_and_resume() {
    let store = test_store().with_window_capture(|| Ok(None), |_| {});
    let (mut ui, _log) = window_with_store(Some(store));
    for state in ["Send", "Interrupt", "Queue", "Resume", "Save"] {
        match state {
            "Save" => assert!(ui.input("queued", Input::Open(1))),
            "Interrupt" => send(&mut ui, "first"),
            "Queue" => assert!(ui.input("draft", Input::Edit("second".into()))),
            "Resume" => {
                assert!(ui.input("send", Input::Activate));
                assert!(ui.input("send", Input::Activate));
            }
            _ => {}
        }
        assert_eq!(ui.node("send").unwrap().control.name(), state);
        for width in [320., 340., 350., 390., 403., 404., 452., 680., 1280.] {
            ui.resize(width, 740.);
            let mut edge = 0.;
            for key in ["attach", "capture", "stash", "model", "send"] {
                let rect = ui.node(key).unwrap().bounds;
                assert!(
                    rect.x >= edge
                        && file_control_fits(key, width, rect.width, rect.height)
                        && rect.width >= rect.height
                        && rect.x + rect.width <= width - 12.,
                    "{state} {width} {key} {rect:?}"
                );
                edge = rect.x + rect.width;
            }
        }
    }
}
