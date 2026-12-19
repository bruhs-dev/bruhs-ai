use super::*;
use crate::terminal::{Location, Shell, Status as ShellStatus};
use bruhs_models::logic::cli_login::SwitchAlternative;
use peel::{DocumentKey, TextSnapshot};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

type Answers = Rc<RefCell<HashMap<AgentProvider, Checked>>>;
type Opened = Rc<RefCell<Vec<Location>>>;
type Asked = Arc<Mutex<Vec<(AgentProvider, bool)>>>;

struct Host(Asked);

thread_local! {
    static AGENTS: RefCell<Vec<SwitchAlternative>> = const { RefCell::new(Vec::new()) };
}

impl SetupHost for Host {
    fn ready_agents(&self, project: &std::path::Path) -> Vec<SwitchAlternative> {
        assert_eq!(project, std::path::Path::new("/first"));
        AGENTS.with_borrow(Clone::clone)
    }

    fn terminal_command(&self, provider: AgentProvider, sign_in: bool) -> Option<String> {
        self.0.lock().unwrap().push((provider, sign_in));
        Some(if sign_in {
            format!("{} login", provider.as_str())
        } else {
            format!("install {}", provider.as_str())
        })
    }
}

struct Idle;

impl Shell for Idle {
    fn poll(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<ShellStatus, String>> {
        std::task::Poll::Pending
    }
    fn input(&mut self, _: DocumentKey) -> Result<(), String> {
        Ok(())
    }
    fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
        Ok(())
    }
    fn screen(&self) -> TextSnapshot {
        peel::TextBuffer::default().snapshot()
    }
    fn title(&self) -> String {
        "shell".into()
    }
}

struct Window {
    ui: Session<crate::Sidebar>,
    answers: Answers,
    calls: Calls,
    opened: Opened,
    asked: Asked,
}

fn window(model: &str, provider: AgentProvider, first: Checked, host: bool) -> Window {
    let mut sidebar = build(
        "First".into(),
        Some("/first".into()),
        model.into(),
        Box::new(|_| panic!("no turn in setup tests")),
    );
    sidebar.models.initial = Selection::new("cursor/auto".into());
    let answers = Answers::default();
    answers.borrow_mut().insert(provider, first);
    let calls = Calls::default();
    let (reply, seen) = (answers.clone(), calls.clone());
    let mut account = Account::new(move |target: Target, operation| {
        seen.borrow_mut()
            .push((target.provider, target.project.clone(), operation));
        let answer = reply
            .borrow()
            .get(&target.provider)
            .cloned()
            .unwrap_or_else(|| Status::Ready.into());
        std::future::ready(answer)
    });
    let asked = Asked::default();
    if host {
        account.host = Some(Arc::new(Host(Arc::clone(&asked))));
    }
    sidebar.live.as_mut().unwrap().account = Some(account);
    let opened = Opened::default();
    let record = opened.clone();
    sidebar.terminal.launch = Some(Box::new(move |location| {
        record.borrow_mut().push(location);
        Box::new(Idle)
    }));
    let mut ui = Session::new(sidebar, 1280., 740.);
    ui.poll_local(|| {});
    Window {
        ui,
        answers,
        calls,
        opened,
        asked,
    }
}

fn run(ui: &mut Session<crate::Sidebar>, key: peel::Key) -> usize {
    let mut ran = 0;
    for request in ui.take_requests() {
        if request.key() == Some(key) {
            ran += 1;
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
    ran
}

fn timer(ui: &mut Session<crate::Sidebar>) -> Option<peel::Request<Action>> {
    ui.take_requests()
        .into_iter()
        .find(|request| request.key() == Some(WATCH))
}

fn button(ui: &Session<crate::Sidebar>, key: &str) -> Option<(String, bool)> {
    match &ui.node(key)?.control {
        Control::Button { title, enabled, .. } => Some((title.to_string(), *enabled)),
        _ => None,
    }
}

fn text(ui: &Session<crate::Sidebar>, key: &str) -> Option<String> {
    ui.node(key).map(|node| node.control.name().to_owned())
}

fn needs(step: CliSetupStep) -> Checked {
    Status::Needs(step).into()
}

#[test]
fn install_types_the_command_in_a_new_terminal_and_watches_for_the_cli() {
    let mut w = window(
        "grok/fast",
        AgentProvider::Grok,
        needs(CliSetupStep::Install),
        true,
    );
    assert_eq!(title(&w.ui).as_deref(), Some("Grok CLI not found"));
    assert_eq!(
        button(&w.ui, "setup-terminal"),
        Some(("Install".into(), true))
    );
    assert_eq!(
        button(&w.ui, "setup-guide"),
        Some(("Install guide".into(), true)),
        "the guide stays beside the title"
    );
    let peel::Control::Button { style, .. } = &w.ui.node("setup-guide").unwrap().control else {
        panic!("install guide")
    };
    let link = crate::appearance::icon(crate::icons::EXTERNAL_LINK, "").bytes;
    assert_eq!(
        style.as_ref().and_then(|s| s.accessory),
        Some((link, 12)),
        "the guide shows that it opens a web page"
    );
    assert!(w.ui.input("setup-terminal", Input::Activate));
    let watch = timer(&mut w.ui).expect("watch timer");
    assert_eq!(watch.delay(), Some(WATCH_INTERVAL));
    assert_eq!(*w.asked.lock().unwrap(), []);
    w.ui.dispatch(Action::Setup(Event::Terminal {
        provider: AgentProvider::Grok,
        command: w
            .ui
            .model()
            .live
            .as_ref()
            .and_then(|live| live.account.as_ref())
            .and_then(|account| account.host.as_ref())
            .and_then(|host| host.terminal_command(AgentProvider::Grok, false)),
    }));
    assert_eq!(*w.asked.lock().unwrap(), [(AgentProvider::Grok, false)]);
    {
        let opened = w.opened.borrow();
        assert_eq!(opened.len(), 1);
        assert_eq!(opened[0].title.as_deref(), Some("Grok setup"));
        assert_eq!(opened[0].prefill.as_deref(), Some("install grok"));
        assert_eq!(opened[0].cwd, None);
    }
    assert_eq!(
        text(&w.ui, "setup-note").as_deref(),
        Some("Watching for the install to finish…")
    );
    w.ui.complete(watch.run().unwrap());
    w.ui.poll_local(|| {});
    assert_eq!(
        w.calls.borrow().last().map(|call| call.2),
        Some(Operation::Watch)
    );
    assert_eq!(
        text(&w.ui, "setup-note").as_deref(),
        Some("Watching for the install to finish…"),
        "still missing, still watching"
    );
    w.answers.borrow_mut().clear();
    let watch = timer(&mut w.ui).expect("next watch");
    w.ui.complete(watch.run().unwrap());
    w.ui.poll_local(|| {});
    assert_eq!(title(&w.ui), None, "the CLI appeared");
    assert!(timer(&mut w.ui).is_none());
}

#[test]
fn the_terminal_command_is_read_off_the_ui_thread() {
    let mut w = window(
        "grok/fast",
        AgentProvider::Grok,
        needs(CliSetupStep::Install),
        true,
    );
    assert!(w.ui.input("setup-terminal", Input::Activate));
    assert_eq!(run(&mut w.ui, TERMINAL), 1);
    assert_eq!(*w.asked.lock().unwrap(), [(AgentProvider::Grok, false)]);
    assert_eq!(
        w.opened.borrow()[0].prefill.as_deref(),
        Some("install grok")
    );
}

#[test]
fn a_new_terminal_from_a_setup_tab_opens_a_plain_shell() {
    let mut w = window(
        "grok/fast",
        AgentProvider::Grok,
        needs(CliSetupStep::Install),
        true,
    );
    assert!(w.ui.input("setup-terminal", Input::Activate));
    assert_eq!(run(&mut w.ui, TERMINAL), 1);
    assert!(w.ui.input("terminal-new", Input::Activate));
    let opened = w.opened.borrow();
    assert_eq!(opened.len(), 2);
    assert_eq!(opened[0].prefill.as_deref(), Some("install grok"));
    assert_eq!(opened[1].prefill, None, "the setup command is typed once");
    assert_eq!(opened[1].title, None);
    assert_eq!(opened[1].cwd, opened[0].cwd);
}

#[test]
fn terminal_setup_opens_a_sign_in_terminal_without_watching() {
    let mut w = window(
        "cursor/auto",
        AgentProvider::Cursor,
        Checked {
            status: Status::Needs(CliSetupStep::TerminalSetup),
            command: Some("cursor-agent login".into()),
            error: Some("Cursor reported: not logged in".into()),
        },
        true,
    );
    assert_eq!(
        button(&w.ui, "setup-terminal"),
        Some(("Open Terminal".into(), true))
    );
    assert_eq!(
        text(&w.ui, "setup-error").as_deref(),
        Some("Cursor reported: not logged in")
    );
    assert!(w.ui.input("setup-terminal", Input::Activate));
    assert_eq!(run(&mut w.ui, TERMINAL), 1);
    assert_eq!(*w.asked.lock().unwrap(), [(AgentProvider::Cursor, true)]);
    assert_eq!(
        w.opened.borrow()[0].prefill.as_deref(),
        Some("cursor login")
    );
    assert!(w.ui.node("setup-note").is_none());
    assert!(timer(&mut w.ui).is_none());
}

#[test]
fn without_a_host_terminal_the_banner_offers_only_the_command() {
    let w = window(
        "grok/fast",
        AgentProvider::Grok,
        needs(CliSetupStep::Install),
        false,
    );
    assert_eq!(title(&w.ui).as_deref(), Some("Grok CLI not found"));
    assert!(w.ui.node("setup-terminal").is_none());
    assert!(w.ui.node("setup-command").is_some());
    assert!(w.ui.node("setup-check").is_some());
}

#[test]
fn a_failed_check_shows_why_and_hides_the_error_on_other_steps() {
    let w = window(
        "grok/fast",
        AgentProvider::Grok,
        Checked {
            error: Some("Grok timed out".into()),
            ..needs(CliSetupStep::CheckFailed)
        },
        true,
    );
    assert_eq!(title(&w.ui).as_deref(), Some("Couldn’t check Grok setup"));
    assert_eq!(
        text(&w.ui, "setup-error").as_deref(),
        Some("Grok timed out")
    );
    assert_eq!(
        button(&w.ui, "setup-check"),
        Some(("Check again".into(), true))
    );
    let sign_in = window(
        "grok/fast",
        AgentProvider::Grok,
        Checked {
            error: Some("hidden".into()),
            ..needs(CliSetupStep::SignIn)
        },
        true,
    );
    assert_eq!(title(&sign_in.ui).as_deref(), Some("Sign in to Grok"));
    assert!(
        sign_in.ui.node("setup-error").is_none(),
        "only failed checks, ACP and terminal setup show the probe error"
    );
}

#[test]
fn a_ready_runtime_in_the_same_folder_is_offered_and_switches_the_thread() {
    let mut w = window(
        "codex/fixture",
        AgentProvider::Cursor,
        needs(CliSetupStep::SignIn),
        true,
    );
    assert_eq!(title(&w.ui), None, "Codex is ready in /first");
    w.ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    w.ui.poll_local(|| {});
    assert_eq!(title(&w.ui).as_deref(), Some("Sign in to Cursor"));
    assert_eq!(
        button(&w.ui, "setup-switch"),
        Some(("Use Codex".into(), true))
    );
    assert_eq!(
        run(&mut w.ui, AGENTS_KEY),
        0,
        "a ready built-in runtime skips the ACP probe"
    );
    assert!(w.ui.input("setup-switch", Input::Activate));
    w.ui.poll_local(|| {});
    let model = w.ui.model();
    assert_eq!(
        model.threads[&model.current].model.id,
        AgentProvider::Codex.default_model().unwrap()
    );
    assert_eq!(title(&w.ui), None);
}

#[test]
fn opening_the_install_guide_keeps_the_step() {
    let mut w = window(
        "grok/fast",
        AgentProvider::Grok,
        needs(CliSetupStep::Install),
        true,
    );
    w.answers
        .borrow_mut()
        .insert(AgentProvider::Grok, Status::GuideFailed.into());
    assert!(w.ui.input("setup-guide", Input::Activate));
    w.ui.poll_local(|| {});
    assert_eq!(title(&w.ui).as_deref(), Some("Grok CLI not found"));
    assert_eq!(
        text(&w.ui, "setup-detail").as_deref(),
        Some("Couldn’t open the install guide.")
    );
    assert!(
        w.ui.node("setup-terminal").is_some(),
        "still the Install step"
    );
}

#[test]
fn a_ready_acp_agent_is_offered_when_no_built_in_runtime_is_ready() {
    AGENTS.with_borrow_mut(|agents| {
        *agents = vec![
            SwitchAlternative::new("acp/team/default", "Team"),
            SwitchAlternative::new("acp/other/fast", "Other"),
        ];
    });
    let mut w = window(
        "acp/team/default",
        AgentProvider::Acp,
        needs(CliSetupStep::ConfigureAcp),
        true,
    );
    assert_eq!(button(&w.ui, "setup-switch"), None);
    assert_eq!(run(&mut w.ui, AGENTS_KEY), 1);
    assert_eq!(
        button(&w.ui, "setup-switch"),
        Some(("Use Other".into(), true)),
        "the thread's own agent is not offered"
    );
    assert!(w.ui.input("setup-switch", Input::Activate));
    w.ui.poll_local(|| {});
    let model = w.ui.model();
    assert_eq!(model.threads[&model.current].model.id, "acp/other/fast");
    let mut ready = window("grok/fast", AgentProvider::Grok, Status::Ready.into(), true);
    assert!(
        ready
            .ui
            .take_requests()
            .iter()
            .all(|r| r.key() != Some(AGENTS_KEY)),
        "a ready runtime asks for no alternatives"
    );
}
