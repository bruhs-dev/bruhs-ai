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
    assert!(!notice(&ui).contains(STEER_UNAVAILABLE));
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
    assert!(!notice(&ui).contains("No turn"));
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
