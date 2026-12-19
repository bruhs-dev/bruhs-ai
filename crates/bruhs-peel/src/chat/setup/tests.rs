use super::*;
use crate::{chat::build, model_picker::Selection, Action};
use peel::{Control, Input, Session};
use std::{cell::RefCell, rc::Rc};

type Calls = Rc<RefCell<Vec<(AgentProvider, PathBuf, Operation)>>>;

fn recording(answer: fn(&Target) -> Checked) -> (Account, Calls) {
    let calls = Calls::default();
    let seen = calls.clone();
    let account = Account::new(move |target: Target, operation| {
        seen.borrow_mut()
            .push((target.provider, target.project.clone(), operation));
        std::future::ready(answer(&target))
    });
    (account, calls)
}

fn by_runtime(target: &Target) -> Checked {
    match target.provider {
        AgentProvider::Cursor => Checked {
            status: Status::Needs(CliSetupStep::TerminalSetup),
            command: Some(r#""$HOME/.local/bin/cursor-agent" login"#.into()),
            error: None,
        },
        AgentProvider::Grok => Status::Needs(CliSetupStep::Install).into(),
        _ if target.project.ends_with("second") => Status::Needs(CliSetupStep::SignIn).into(),
        _ => Status::Ready.into(),
    }
}

fn window(answer: fn(&Target) -> Checked) -> (Session<crate::Sidebar>, Calls) {
    let mut sidebar = build(
        "First".into(),
        Some("/first".into()),
        "codex/fixture".into(),
        Box::new(|_| panic!("no turn in setup tests")),
    );
    sidebar.projects.push(crate::projects::Project {
        name: "Second".into(),
        path: "/second".into(),
    });
    sidebar.models.initial = Selection::new("cursor/auto".into());
    let (account, calls) = recording(answer);
    sidebar.live.as_mut().unwrap().account = Some(account);
    let mut ui = Session::new(sidebar, 1280., 740.);
    ui.poll_local(|| {});
    (ui, calls)
}

fn title(ui: &Session<crate::Sidebar>) -> Option<String> {
    ui.node("setup-title")
        .map(|node| node.control.name().to_owned())
}

fn send_enabled(ui: &mut Session<crate::Sidebar>) -> bool {
    if !matches!(&ui.node("draft").expect("draft").control, Control::Editor { value, .. } if value == "hello")
    {
        assert!(ui.input("draft", Input::Edit("hello".into())));
    }
    matches!(
        ui.node("send").expect("send").control,
        Control::Button { enabled: true, .. }
    )
}

#[test]
fn the_banner_and_send_gate_follow_the_current_threads_runtime() {
    let (mut ui, calls) = window(by_runtime);
    assert_eq!(title(&ui), None);
    assert!(send_enabled(&mut ui));
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    assert_eq!(title(&ui).as_deref(), Some("Checking Cursor…"));
    assert!(
        !send_enabled(&mut ui),
        "a Ready Codex must not unlock Cursor"
    );
    ui.poll_local(|| {});
    assert_eq!(title(&ui).as_deref(), Some("Set up Cursor"));
    assert_eq!(
        ui.node("setup-command").unwrap().control.name(),
        r#""$HOME/.local/bin/cursor-agent" login"#
    );
    assert!(!send_enabled(&mut ui));
    assert_eq!(
        calls.borrow().as_slice(),
        [
            (AgentProvider::Codex, "/first".into(), Operation::Initial),
            (AgentProvider::Cursor, "/first".into(), Operation::Initial),
        ]
    );
    ui.dispatch(Action::Open(0));
    assert_eq!(title(&ui), None);
    assert!(send_enabled(&mut ui));
    ui.dispatch(Action::Open(1));
    assert_eq!(title(&ui).as_deref(), Some("Set up Cursor"));
    assert_eq!(
        calls.borrow().len(),
        2,
        "returning reuses each runtime's result"
    );
}

#[test]
fn each_folder_keeps_its_own_result() {
    let (mut ui, calls) = window(by_runtime);
    ui.dispatch(Action::SetProject(Some(1)));
    assert_eq!(title(&ui).as_deref(), Some("Checking Codex…"));
    assert!(!send_enabled(&mut ui));
    ui.poll_local(|| {});
    assert_eq!(title(&ui).as_deref(), Some("Sign in to Codex"));
    ui.dispatch(Action::SetProject(Some(0)));
    assert_eq!(title(&ui), None);
    assert!(send_enabled(&mut ui));
    ui.dispatch(Action::SetProject(Some(1)));
    assert_eq!(title(&ui).as_deref(), Some("Sign in to Codex"));
    assert_eq!(
        calls
            .borrow()
            .iter()
            .map(|(_, project, _)| project.to_string_lossy().into_owned())
            .collect::<Vec<_>>(),
        ["/first", "/second"]
    );
}

#[test]
fn switching_threads_retires_the_previous_runtimes_check() {
    let (mut ui, calls) = window(by_runtime);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    assert_eq!(title(&ui).as_deref(), Some("Checking Cursor…"));
    ui.dispatch(Action::Open(0));
    ui.poll_local(|| {});
    assert_eq!(title(&ui), None);
    ui.dispatch(Action::Open(1));
    assert_eq!(
        title(&ui).as_deref(),
        Some("Checking Cursor…"),
        "the retired check left no result"
    );
    ui.poll_local(|| {});
    assert_eq!(title(&ui).as_deref(), Some("Set up Cursor"));
    assert_eq!(
        calls
            .borrow()
            .iter()
            .filter(|(provider, ..)| *provider == AgentProvider::Cursor)
            .count(),
        2
    );
}

#[test]
fn a_new_model_checks_its_runtime_and_acp_agents_are_checked_apart() {
    let mut account = Account::new(|_: Target, _| std::future::pending::<Status>());
    let target = |model: &str| Target {
        provider: AgentProvider::for_model(model),
        model: model.into(),
        project: "/first".into(),
    };
    assert_eq!(target("acp/one/fast").key(), target("acp/one/slow").key());
    assert_ne!(target("acp/one/fast").key(), target("acp/two/fast").key());
    assert_eq!(target("cursor/auto").key(), target("cursor/other").key());
    account.current = Some(target("cursor/auto").key());
    account
        .known
        .insert(target("cursor/auto").key(), Status::Ready.into());
    account
        .known
        .insert(target("grok/fast").key(), Status::Ready.into());
    let mut elsewhere = target("grok/fast");
    elsewhere.project = "/second".into();
    account.known.insert(elsewhere.key(), Status::Ready.into());
    account.forget(AgentProvider::Grok);
    account.forget(AgentProvider::Cursor);
    assert_eq!(
        account.known.keys().cloned().collect::<Vec<_>>(),
        [target("cursor/auto").key()],
        "only the current thread's result outlives a settings change"
    );
    assert!(matches!(
        account_model_changed(),
        Action::Setup(Event::Start(Operation::Initial))
    ));
}

struct Pending;

impl crate::chat::Turn for Pending {
    fn poll_event(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<crate::chat::Event> {
        std::task::Poll::Pending
    }
}

#[test]
fn a_prompt_queued_before_the_check_sends_once_the_runtime_is_ready() {
    let sent = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen = sent.clone();
    let mut sidebar = build(
        "First".into(),
        Some("/first".into()),
        "codex/fixture".into(),
        Box::new(move |request| {
            seen.borrow_mut().push(request.prompt);
            Box::new(Pending)
        }),
    );
    let (account, _) = recording(|_| Status::Ready.into());
    let current = sidebar.current.clone();
    let key = sidebar.threads[&current].key;
    let live = sidebar.live.as_mut().unwrap();
    live.account = Some(account);
    let state = live.conversations.entry(key).or_default();
    state.queue.push_with_chips(&current, "hello", &[], 1.);
    let mut ui = Session::new(sidebar, 1280., 740.);
    assert!(sent.borrow().is_empty(), "nothing sends before the check");
    ui.poll_local(|| {});
    assert_eq!(sent.borrow().as_slice(), ["hello"]);
}

mod actions;
