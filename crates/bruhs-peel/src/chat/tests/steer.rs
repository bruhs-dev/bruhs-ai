use super::*;
use bruhs_models::{agent::DEFAULT_AGENT_MODEL, logic::follow_up::STEER_UNAVAILABLE};
use peel::{Shortcut, ShortcutKey};

type Steered = Rc<RefCell<Vec<String>>>;

struct Steering {
    stream: Stream,
    steered: Steered,
    outcome: Result<(), String>,
}

impl Turn for Steering {
    fn poll_event(&mut self, cx: &mut task::Context<'_>) -> Poll<Event> {
        self.stream.poll_event(cx)
    }

    fn steer(&mut self, prompt: String) -> Option<SteerDelivery> {
        self.steered.borrow_mut().push(prompt);
        let outcome = self.outcome.clone();
        Some(Box::new(move || outcome))
    }
}

fn claude(outcome: Result<(), String>, steer_first: bool) -> (Session<Sidebar>, Log, Steered) {
    let (model, log, steered) = steering(outcome, steer_first);
    (Session::new(model, 1280., 740.), log, steered)
}

fn steering(outcome: Result<(), String>, steer_first: bool) -> (Sidebar, Log, Steered) {
    let log = Log::default();
    let steered = Steered::default();
    let (calls, prompts) = (log.clone(), steered.clone());
    let mut model = build(
        "Example".into(),
        None,
        DEFAULT_AGENT_MODEL.into(),
        Box::new(move |request| {
            let producer = Rc::new(RefCell::new(Producer {
                request,
                events: VecDeque::new(),
                waker: None,
                dropped: false,
            }));
            calls.borrow_mut().push(producer.clone());
            Box::new(Steering {
                stream: Stream(producer),
                steered: prompts.clone(),
                outcome: outcome.clone(),
            })
        }),
    );
    model.live.as_mut().unwrap().follow_up_steer = steer_first;
    (model, log, steered)
}

const COMMAND_ENTER: Shortcut = Shortcut {
    primary: true,
    shift: false,
    alt: false,
    key: ShortcutKey::Enter,
};

fn notice(ui: &Session<Sidebar>) -> String {
    match &ui.node("notice").unwrap().control {
        Control::Label { text, .. } => text.as_str().to_owned(),
        _ => panic!("notice is a label"),
    }
}

fn deliver(ui: &mut Session<Sidebar>) {
    let request = ui
        .take_requests()
        .into_iter()
        .find(|request| request.key() == Some("steer"))
        .expect("steer delivery");
    assert!(ui.complete(request.run().unwrap()));
}

#[test]
fn command_enter_steers_a_running_claude_turn_above_its_reply() {
    let (mut ui, log, steered) = claude(Ok(()), false);
    send(&mut ui, "build it");
    assert!(ui.input("draft", Input::Edit("also add tests 🍊".into())));
    assert_eq!(ui.node("send").unwrap().control.name(), "Queue");
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(*steered.borrow(), ["also add tests 🍊"]);
    assert_eq!(draft(&ui), "");
    assert_eq!(log.borrow().len(), 1, "the running turn takes the prompt");
    assert!(ui.node("queued").is_none(), "nothing was queued");
    let text = shown(&ui);
    let (asked, steer) = (
        text.find("build it").unwrap(),
        text.find("also add tests 🍊").unwrap(),
    );
    assert!(asked < steer, "{text}");
    deliver(&mut ui);
    assert!(shown(&ui).contains("also add tests 🍊"));
    assert!(ui.node("notice").is_none());
    log.borrow()[0].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert!(
        shown(&ui).contains("also add tests 🍊"),
        "the steer stays in the transcript"
    );
}

#[test]
fn a_delivered_steer_forgets_its_pasted_text_files() {
    let (mut model, _log, steered) = steering(Ok(()), false);
    model.live.as_mut().unwrap().store = Some(test_store());
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "build it");
    let large = "x".repeat(bruhs_models::logic::composer_text::LARGE_PASTE_BYTES);
    ui.set_clipboard_reader(move || Some(large.clone()));
    assert!(ui.input("draft", Input::Edit("see".into())));
    let pasted = ui.press_shortcut(
        Shortcut::character('v', false, false),
        Some("draft"),
        9,
        false,
        |_| Some(("see".into(), 3..3)),
    );
    assert!(pasted);
    while let Some(job) = work(&mut ui).pop() {
        assert!(ui.complete(job.run().unwrap()));
    }
    let count = |ui: &Session<Sidebar>| ui.model().live.as_ref().unwrap().pasted_text.len();
    assert_eq!(count(&ui), 1);
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert!(steered.borrow()[0].contains("Read these text files"));
    assert_eq!(count(&ui), 1, "kept until the steer is delivered");
    deliver(&mut ui);
    assert_eq!(count(&ui), 0);
}

#[test]
fn a_failed_steer_drops_the_message_and_restores_an_empty_draft() {
    let (mut ui, _log, steered) = claude(Err("No turn is running here".into()), false);
    send(&mut ui, "build it");
    assert!(ui.input("draft", Input::Edit("try again".into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(steered.borrow().len(), 1);
    deliver(&mut ui);
    assert_eq!(draft(&ui), "try again");
    assert!(!shown(&ui).contains("try again"));
    assert_eq!(notice(&ui), "No turn is running here");
    assert!(ui.input("send", Input::Activate));
    assert_eq!(draft(&ui), "", "a new send clears the error and queues");
    assert!(ui.node("notice").is_none());
}

#[test]
fn the_stored_steer_preference_swaps_enter_and_command_enter() {
    let (mut ui, log, steered) = claude(Ok(()), true);
    send(&mut ui, "build it");
    assert!(ui.input("draft", Input::Edit("steer this".into())));
    assert_eq!(ui.node("send").unwrap().control.name(), "Steer");
    assert!(ui.input("send", Input::Activate));
    assert_eq!(*steered.borrow(), ["steer this"]);
    deliver(&mut ui);
    assert!(ui.input("draft", Input::Edit("queue this".into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(steered.borrow().len(), 1);
    assert_eq!(draft(&ui), "");
    assert!(ui.node("queued").is_some());
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn codex_cannot_steer_and_command_enter_when_idle_sends() {
    let (mut ui, log) = window();
    assert!(ui.input("draft", Input::Edit("first".into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(log.borrow().len(), 1, "idle Command+Enter sends");
    ui.poll_local(|| {});
    assert!(ui.input("draft", Input::Edit("follow up".into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(draft(&ui), "follow up", "the draft is kept");
    assert!(ui.node("queued").is_none());
    let Control::Label { text, .. } = &ui.node("notice").unwrap().control else {
        panic!("notice")
    };
    assert_eq!(text.as_str(), STEER_UNAVAILABLE);
    assert!(!ui.shortcut(COMMAND_ENTER, Some("reply")));
}

#[test]
fn a_second_thread_steering_during_another_delivery_keeps_its_draft_and_says_why() {
    let (mut ui, log, steered) = claude(Ok(()), false);
    send(&mut ui, "build it");
    assert!(ui.input("draft", Input::Edit("first steer".into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert!(ui.input("new", Input::Activate));
    send(&mut ui, "other work");
    assert_eq!(log.borrow().len(), 2);
    assert!(ui.input("draft", Input::Edit("second steer 🍊".into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(draft(&ui), "second steer 🍊", "the draft is kept");
    assert!(!shown(&ui).contains("second steer 🍊"));
    assert_eq!(notice(&ui), crate::chat::steer::STEER_BUSY);
    assert_ne!(notice(&ui), STEER_UNAVAILABLE);
    deliver(&mut ui);
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(draft(&ui), "");
    assert!(shown(&ui).contains("second steer 🍊"));
    assert_eq!(steered.borrow().last().unwrap(), "second steer 🍊");
}

#[test]
fn saved_send_shortcut_multiline_keeps_enter_in_the_editor_until_modified() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    std::fs::write(
        &path,
        r#"{"threads":[],"send_shortcut":"mod-enter-multiline"}"#,
    )
    .unwrap();
    let (initial, log, steered) = steering(Ok(()), false);
    let model = recovery::open_store(initial, dir.path(), &path).unwrap();
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "first");
    let lines = "one\ntwo";
    assert!(ui.input("draft", Input::Edit(lines.into())));
    let selection = ui.editor_command("draft", 7..7, edit::Command::Enter);
    assert_eq!(
        draft(&ui),
        "one\ntwo\n",
        "multiline Enter submitted an unfinished draft"
    );
    assert_eq!(selection, Some(8..8));
    assert!(ui.node("queued").is_none());
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(queued(&ui).len(), 1);
    assert!(steered.borrow().is_empty());
    assert!(ui.input("draft", Input::Edit("single".into())));
    ui.editor_command("draft", 6..6, edit::Command::Enter);
    assert_eq!(queued(&ui).len(), 2);
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn saved_send_shortcut_modifier_sends_and_shift_selects_the_other_follow_up() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    std::fs::write(
        &path,
        r#"{"threads":[],"send_shortcut":"mod-enter","follow_up":"steer"}"#,
    )
    .unwrap();
    let (initial, log, steered) = steering(Ok(()), false);
    let model = recovery::open_store(initial, dir.path(), &path).unwrap();
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "first");
    assert!(ui.input("draft", Input::Edit("steer".into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(
        *steered.borrow(),
        ["steer"],
        "modified Enter inverted the saved follow-up"
    );
    deliver(&mut ui);
    assert!(ui.input("draft", Input::Edit("queue".into())));
    let alternate = Shortcut {
        shift: true,
        ..COMMAND_ENTER
    };
    assert!(!ui.shortcut(alternate, Some("filter")));
    assert!(ui.shortcut(alternate, Some("draft")));
    assert_eq!(queued(&ui).len(), 1);
    assert_eq!(*steered.borrow(), ["steer"]);
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn saved_send_shortcut_retains_selection_markdown_and_queued_edits() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    std::fs::write(&path, r#"{"threads":[],"send_shortcut":"mod-enter"}"#).unwrap();
    let (initial, log) = test_model(None);
    let model = recovery::open_store(initial, dir.path(), &path).unwrap();
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("a🍊b".into())));
    let caret = ui.editor_command("draft", 1..5, edit::Command::Enter);
    assert_eq!(
        draft(&ui),
        "a\nb",
        "plain Enter sent instead of replacing a selection"
    );
    assert_eq!(caret, Some(2..2));
    assert!(log.borrow().is_empty());
    assert!(ui.input("draft", Input::Edit("- item".into())));
    ui.editor_command("draft", 6..6, edit::Command::Enter);
    assert_eq!(draft(&ui), "- item\n- ");
    send(&mut ui, "active");
    send(&mut ui, "queued");
    assert!(ui.input("draft", Input::Edit("prior draft".into())));
    let id = queued(&ui)[0].0;
    assert!(ui.input("queued", Input::Open(id)));
    ui.editor_command("draft", 6..6, edit::Command::Enter);
    assert_eq!(draft(&ui), "queued\n");
    let Control::Label { text, .. } = &ui.node("queue-editing-hint").unwrap().control else {
        panic!("queue save hint");
    };
    let key = if cfg!(target_os = "macos") {
        "⌘Enter"
    } else {
        "Ctrl+Enter"
    };
    assert_eq!(text.as_str(), format!("{key} to save  Esc to cancel"));
    assert!(ui.input("draft", Input::Edit("changed".into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    assert_eq!(draft(&ui), "prior draft");
    assert_eq!(queued(&ui)[0].1, "changed");
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn saved_send_shortcut_unknown_and_default_leave_shift_modifier_inert() {
    for stored in ["enter", "unknown", "mod-enter-multiline"] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let path = dir.path().join("desktop-state.json");
        let state = serde_json::json!({"threads": [], "send_shortcut": stored});
        std::fs::write(&path, state.to_string()).unwrap();
        let (initial, log) = test_model(None);
        let model = recovery::open_store(initial, dir.path(), &path).unwrap();
        let mut ui = Session::new(model, 1280., 740.);
        assert!(ui.input("draft", Input::Edit("one".into())));
        assert!(
            ui.shortcut(
                Shortcut {
                    shift: true,
                    ..COMMAND_ENTER
                },
                Some("draft")
            ),
            "unused Shift-modifier-Enter must not reach native submit"
        );
        assert_eq!(draft(&ui), "one");
        assert!(log.borrow().is_empty());
        ui.editor_command("draft", 3..3, edit::Command::Enter);
        assert_eq!(log.borrow()[0].borrow().request.prompt, "one");
    }
}

#[test]
fn late_steer_refusal_keeps_the_next_identical_prompt_and_new_draft() {
    let (mut ui, log, steered) = claude(Err("Turn disconnected".into()), false);
    send(&mut ui, "start");
    let repeated = "continue 🍊";
    assert!(ui.input("draft", Input::Edit(repeated.into())));
    assert!(ui.shortcut(COMMAND_ENTER, Some("draft")));
    let delivery = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some("steer"))
        .unwrap();
    for event in [Event::Text("First answer".into()), Event::Done] {
        log.borrow()[0].borrow_mut().send(event);
        ui.poll_local(|| {});
    }
    send(&mut ui, repeated);
    assert_eq!(log.borrow().len(), 2);
    assert!(ui.input("draft", Input::Edit("a newer draft".into())));
    assert!(ui.complete(delivery.run().unwrap()));
    let model = ui.model();
    let history = model.threads[&model.current].reply.search_messages();
    assert_eq!(
        history
            .iter()
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>(),
        ["start", "First answer", repeated],
        "Late steering failure removed the next turn instead of the refused message"
    );
    assert_eq!(draft(&ui), "a newer draft");
    assert_eq!(*steered.borrow(), [repeated]);
    assert_eq!(log.borrow().len(), 2);
    assert!(ui.node("queued").is_none());
    assert!(notice(&ui).contains("Turn disconnected"));
}
