use super::*;
use peel::{Control, Input, Session, Shortcut};
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Host {
    pub(crate) disabled: Mutex<HashSet<AgentProvider>>,
    pub(crate) writes: Mutex<Vec<(AgentProvider, bool)>>,
    pub(crate) instance: Mutex<Option<AcpInstance>>,
    pub(crate) checks: Mutex<usize>,
    pub(crate) fail: bool,
    pub(crate) read_only: bool,
}

impl RuntimeHost for Host {
    fn inventory(&self) -> RuntimeInventory {
        RuntimeInventory {
            builtin: self.check(),
            custom: Some(Ok(self
                .instance
                .lock()
                .unwrap()
                .iter()
                .cloned()
                .map(|instance| CustomRuntime {
                    instance,
                    status: None,
                })
                .collect())),
        }
    }
    fn edit_instance(
        &self,
        before: Option<&AcpInstance>,
        next: Option<&AcpInstance>,
    ) -> std::io::Result<()> {
        let mut current = self.instance.lock().unwrap();
        if current.as_ref() != before {
            return Err(std::io::Error::other("changed"));
        }
        *current = next.cloned();
        drop(current);
        Ok(())
    }
    fn offers_setup(&self) -> bool {
        true
    }
    fn disabled(&self) -> std::io::Result<HashSet<AgentProvider>> {
        if self.fail {
            return Err(std::io::Error::other("denied"));
        }
        Ok(self.disabled.lock().unwrap().clone())
    }

    fn set_enabled(&self, provider: AgentProvider, enabled: bool) -> std::io::Result<()> {
        if self.fail || self.read_only {
            return Err(std::io::Error::other("read-only"));
        }
        self.writes.lock().unwrap().push((provider, enabled));
        if enabled {
            self.disabled.lock().unwrap().remove(&provider);
        } else {
            self.disabled.lock().unwrap().insert(provider);
        }
        Ok(())
    }

    fn check(&self) -> Vec<RuntimeCheck> {
        *self.checks.lock().unwrap() += 1;
        let disabled = self.disabled.lock().unwrap();
        RUNTIMES
            .into_iter()
            .map(|provider| RuntimeCheck {
                provider,
                state: if disabled.contains(&provider) {
                    RuntimeState::Disabled
                } else if provider == AgentProvider::Codex {
                    RuntimeState::SignedOut
                } else {
                    RuntimeState::Ready
                },
                version: (provider == AgentProvider::Claude).then(|| "2.1.0".to_owned()),
                models: (provider == AgentProvider::Claude).then_some(3),
            })
            .collect()
    }
}

fn window(host: &Arc<Host>) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.runtimes.host = Some(host.clone());
    Session::new(model, 1100., 820.)
}

fn run(ui: &mut Session<Sidebar>) {
    for request in ui.take_requests() {
        if request.delay().is_none() {
            if let Some(done) = request.run() {
                assert!(ui.complete(done));
            }
        }
    }
}

fn open(host: &Arc<Host>) -> Session<Sidebar> {
    let mut ui = window(host);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    assert_eq!(ui.node("dock-title").unwrap().control.name(), TITLE);
    ui
}

fn title(ui: &Session<Sidebar>, key: &str) -> String {
    ui.node(key).unwrap().control.name().to_string()
}

fn switch(ui: &Session<Sidebar>) -> bool {
    let Control::List { rows, .. } = &ui.node(SWITCH).unwrap().control else {
        panic!("expected the Enabled switch")
    };
    rows.items()[0].checked.expect("switch state")
}

#[test]
fn providers_page_needs_a_desktop_host_and_sits_first_under_agents() {
    let mut plain = Session::new(Sidebar::fixture(), 1100., 820.);
    assert!(plain.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(plain.node(LINK).is_none() && plain.node("settings-agents").is_none());
    let host = Arc::new(Host::default());
    let ui = window(&host);
    let mut ui = ui;
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    let y = |key| ui.node(key).unwrap().bounds.y;
    assert!(y(keyboard::LINK) < y("settings-agents"));
    assert!(y("settings-agents") < y(LINK));
    assert!(y(LINK) < y("settings-connections"));
    assert_eq!(*host.checks.lock().unwrap(), 0);
    let tick = ui
        .take_requests()
        .into_iter()
        .find(|request| request.delay() == Some(LAUNCH_DELAY))
        .expect("a check scheduled after launch");
    assert!(ui.complete(tick.run().unwrap()));
    let requests = ui.take_requests();
    assert!(requests
        .iter()
        .any(|request| request.delay() == Some(Duration::from_secs(300))));
    for request in requests {
        if request.delay().is_none() {
            assert!(ui.complete(request.run().unwrap()));
        }
    }
    assert_eq!(*host.checks.lock().unwrap(), 1, "a check runs after launch");
}

#[test]
fn providers_search_opens_and_changes_only_the_requested_runtime() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.input("provider-select-grok", Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit("Codex".into())));
    assert!(ui.input(SEARCH, Input::Activate));
    assert_eq!(
        title(&ui, "provider-title"),
        "Codex",
        "search must replace the previously selected runtime"
    );
    assert_eq!(ui.take_focus(), Some("provider-select-codex"));
    run(&mut ui);
    assert_eq!(title(&ui, "provider-state"), "Signed out");
    assert!(host.writes.lock().unwrap().is_empty());
    assert!(ui.input(SWITCH, Input::Check(0, false)));
    run(&mut ui);
    run(&mut ui);
    assert_eq!(
        *host.writes.lock().unwrap(),
        [(AgentProvider::Codex, false)]
    );
    assert_eq!(title(&ui, "provider-state"), "Disabled");
}

#[test]
fn providers_search_lists_only_available_runtimes_and_includes_disabled_ones() {
    let mut plain = Session::new(Sidebar::fixture(), 1100., 820.);
    assert!(plain.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(plain.input(SEARCH, Input::Edit("Codex".into())));
    assert!(plain.node("settings-empty").is_some());

    let host = Arc::new(Host::default());
    host.disabled.lock().unwrap().insert(AgentProvider::Cursor);
    let mut ui = window(&host);
    ui.resize(650., 820.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    for provider in RUNTIMES {
        assert!(ui.input(SHOW, Input::Activate));
        let query = format!("enable {}", provider.label());
        assert!(ui.input(SEARCH, Input::Edit(query)));
        assert!(ui.input(SEARCH, Input::Activate));
        let compact = cfg!(target_os = "macos");
        assert_eq!(
            ui.take_focus(),
            Some(if compact {
                "provider-picker"
            } else {
                select_key(provider)
            })
        );
        run(&mut ui);
        if compact {
            assert!(title(&ui, "provider-picker").starts_with(provider.label()));
        } else {
            assert_eq!(title(&ui, "provider-title"), provider.label());
        }
        assert_eq!(switch(&ui), provider != AgentProvider::Cursor);
    }
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn providers_do_not_claim_to_be_unchecked_while_a_check_runs() {
    let mut ui = open(&Arc::new(Host::default()));
    assert_eq!(title(&ui, REFRESH), "Checking…");
    assert!(!ui
        .nodes()
        .iter()
        .any(|node| node.control.name() == "Not checked"));
    run(&mut ui);
    assert_eq!(title(&ui, "provider-state"), "Ready");
}

#[cfg(target_os = "macos")]
#[test]
fn compact_providers_choose_a_runtime_from_a_full_width_menu() {
    let mut ui = window(&Arc::new(Host::default()));
    ui.resize(650., 820.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    run(&mut ui);
    ui.take_focus();
    let shown = |ui: &Session<Sidebar>| {
        RUNTIMES
            .into_iter()
            .filter(|provider| ui.node(select_key(*provider)).is_some())
            .count()
    };
    assert_eq!(shown(&ui), 0);
    assert_eq!(title(&ui, "provider-picker"), "Claude Code (Ready)");
    let picker = ui.node("provider-picker").unwrap().bounds;
    assert!(picker.y + picker.height <= ui.node(SWITCH).unwrap().bounds.y);

    assert!(ui.input("provider-picker", Input::Activate));
    assert_eq!(shown(&ui), RUNTIMES.len());
    assert_eq!(ui.take_focus(), Some("provider-select-claude"));
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert_eq!(shown(&ui), 0);
    assert_eq!(ui.take_focus(), Some("provider-picker"));
    assert_eq!(title(&ui, "provider-picker"), "Codex (Signed out)");
}

#[cfg(target_os = "macos")]
#[test]
fn the_runtime_menu_replaces_the_list_until_both_columns_fit() {
    let mut ui = open(&Arc::new(Host::default()));
    for (width, menu) in [(700., true), (969., true), (970., false)] {
        ui.resize(width, 820.);
        assert_eq!(ui.node("provider-picker").is_some(), menu, "at {width}");
        let list = ui.node("provider-select-claude").is_some();
        assert_eq!(list, !menu, "at {width}");
    }
}

#[test]
fn providers_page_shows_the_real_check_state_and_refreshes_on_request() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    assert_eq!(ui.take_focus(), Some(LINK));
    assert_eq!(title(&ui, REFRESH), "Checking…");
    assert!(matches!(
        ui.node(REFRESH).unwrap().control,
        Control::Button { enabled: false, .. }
    ));
    run(&mut ui);
    assert_eq!(*host.checks.lock().unwrap(), 1);
    assert_eq!(title(&ui, REFRESH), "Refresh");
    let Control::Button {
        style: Some(style), ..
    } = &ui.node(REFRESH).unwrap().control
    else {
        panic!("Refresh is a styled button")
    };
    assert_eq!(style.svg_size, Some(14));
    assert_eq!(title(&ui, "provider-title"), "Claude Code");
    assert_eq!(title(&ui, "provider-state"), "Ready");
    assert_eq!(title(&ui, "provider-version"), "Version 2.1.0");
    assert_eq!(title(&ui, "provider-models"), "3 models");
    assert!(switch(&ui));
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert_eq!(title(&ui, "provider-title"), "Codex");
    assert_eq!(title(&ui, "provider-state"), "Signed out");
    assert!(ui.node("provider-version").is_none());
    assert!(ui.input(REFRESH, Input::Activate));
    assert_eq!(title(&ui, REFRESH), "Checking…");
    run(&mut ui);
    assert_eq!(*host.checks.lock().unwrap(), 2);
    for key in [
        "provider-select-claude",
        "provider-select-codex",
        "provider-select-cursor",
        "provider-select-antigravity",
        "provider-select-grok",
        "provider-select-opencode",
    ] {
        assert!(ui.node(key).is_some(), "missing {key}");
    }
    assert!(ui.input("provider-select-codex", Input::Down));
    assert_eq!(ui.take_focus(), Some("provider-select-cursor"));
}

#[test]
fn providers_switch_writes_the_host_and_hides_the_runtime_from_the_model_picker() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert!(ui.input(SWITCH, Input::Check(0, false)));
    run(&mut ui);
    assert_eq!(
        *host.writes.lock().unwrap(),
        [(AgentProvider::Codex, false)]
    );
    assert!(!switch(&ui));
    run(&mut ui);
    assert_eq!(title(&ui, "provider-state"), "Disabled");
    assert!(ui
        .model()
        .dock
        .runtimes
        .disabled
        .contains(&AgentProvider::Codex));
    assert!(ui.input("settings-close", Input::Activate));
    ui.dispatch(crate::model_picker::open(false));
    let offered = |ui: &Session<Sidebar>| {
        let Control::List { rows, .. } = &ui.node("model-providers").unwrap().control else {
            panic!("expected the provider tabs")
        };
        rows.items()
            .iter()
            .map(|item| item.label.to_string())
            .collect::<Vec<_>>()
    };
    let listed = offered(&ui);
    assert!(listed.iter().any(|runtime| runtime == "Anthropic"));
    assert!(
        listed.iter().all(|runtime| runtime != "OpenAI Codex"),
        "{listed:?}"
    );
    assert!(ui.dismiss_dialog());
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    run(&mut ui);
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert!(ui.input(SWITCH, Input::Open(0)));
    run(&mut ui);
    run(&mut ui);
    assert!(switch(&ui));
    assert!(ui.input("settings-close", Input::Activate));
    ui.dispatch(crate::model_picker::open(false));
    assert!(offered(&ui).iter().any(|runtime| runtime == "OpenAI Codex"));
}

#[test]
fn providers_failed_writes_keep_the_switch_and_say_why() {
    let host = Arc::new(Host {
        fail: true,
        ..Host::default()
    });
    let mut ui = open(&host);
    run(&mut ui);
    assert!(title(&ui, "provider-error").contains("Could not read provider settings"));
    assert!(ui.input(SWITCH, Input::Check(0, false)));
    run(&mut ui);
    assert!(switch(&ui));
    assert!(title(&ui, "provider-error").contains("Could not change provider settings"));
}

#[test]
fn a_failed_write_still_shows_after_the_follow_up_check_reads_fine() {
    let host = Arc::new(Host {
        read_only: true,
        ..Host::default()
    });
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.node("provider-error").is_none());
    assert!(ui.input(SWITCH, Input::Check(0, false)));
    run(&mut ui);
    run(&mut ui);
    assert!(switch(&ui));
    assert!(title(&ui, "provider-error").contains("Could not change provider settings"));
    assert!(host.writes.lock().unwrap().is_empty());
}

#[test]
fn providers_interval_clamps_reschedules_and_turns_off() {
    let host = Arc::new(Host::default());
    let mut ui = window(&host);
    let delays = |ui: &mut Session<Sidebar>| {
        let mut delays = Vec::new();
        for request in ui.take_requests() {
            match request.delay() {
                Some(delay) => delays.push(delay),
                None => {
                    if let Some(done) = request.run() {
                        assert!(ui.complete(done));
                    }
                }
            }
        }
        delays
    };
    assert!(delays(&mut ui).contains(&LAUNCH_DELAY));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    run(&mut ui);
    assert!(ui.node(INTERVAL).is_none());
    assert!(ui.input(ADVANCED, Input::Activate));
    for (typed, saved) in [("5", 30), ("90000", 86_400), ("soon", 86_400), ("0", 0)] {
        assert!(ui.input(INTERVAL, Input::Edit(typed.into())));
        assert!(ui.input(INTERVAL, Input::Activate));
        assert_eq!(ui.model().dock.runtimes.interval, saved);
        let Control::Field { value, .. } = &ui.node(INTERVAL).unwrap().control else {
            panic!("expected the interval field")
        };
        assert_eq!(value, &saved.to_string());
    }
    assert!(ui.input(INTERVAL, Input::Edit("45".into())));
    assert!(ui.input(INTERVAL, Input::Activate));
    assert!(delays(&mut ui).contains(&Duration::from_secs(45)));
    ui.dispatch(change(Change::Tick));
    let requests = ui.take_requests();
    assert!(requests
        .iter()
        .any(|r| r.delay() == Some(Duration::from_secs(45))));
    assert!(requests.iter().any(|r| r.delay().is_none()));
}

#[test]
fn providers_interval_imports_with_the_desktop_meaning() {
    for (saved, expected) in [(0, 0), (10, 30), (600, 600), (999_999, 86_400)] {
        let bytes = serde_json::to_vec(&serde_json::json!({
            "threads":[{"id":"a","title":"One","project_name":"","messages":[]}],
            "health_interval": saved
        }))
        .unwrap();
        let model = crate::snapshot::decode(&bytes, bruhs_models::EpochMs::now()).unwrap();
        assert_eq!(model.dock.runtimes.interval, expected);
    }
    let bytes = serde_json::to_vec(&serde_json::json!({
        "threads":[{"id":"a","title":"One","project_name":"","messages":[]}]
    }))
    .unwrap();
    let model = crate::snapshot::decode(&bytes, bruhs_models::EpochMs::now()).unwrap();
    assert_eq!(model.dock.runtimes.interval, DEFAULT_INTERVAL);
}

#[test]
fn providers_switching_off_the_live_runtime_blocks_sending_until_it_is_back() {
    use crate::chat::{Account, AccountOperation, AccountStatus};
    let host = Arc::new(Host::default());
    let mut sidebar = crate::chat::build(
        "Example".into(),
        None,
        "codex/test".into(),
        Box::new(|_| panic!("a disabled runtime must not start a turn")),
    );
    let probe = host.clone();
    let operations = Arc::new(Mutex::new(Vec::new()));
    let seen = operations.clone();
    sidebar.live.as_mut().unwrap().account = Some(Account::new(move |_, operation| {
        seen.lock().unwrap().push(operation);
        let off = probe
            .disabled
            .lock()
            .unwrap()
            .contains(&AgentProvider::Codex);
        std::future::ready(if off {
            AccountStatus::Disabled
        } else {
            AccountStatus::Ready
        })
    }));
    sidebar.dock.runtimes.host = Some(host);
    let mut ui = Session::new(sidebar, 1280., 820.);
    ui.poll_local(|| {});
    assert!(ui.node("setup-title").is_none());
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    run(&mut ui);
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert!(ui.input(SWITCH, Input::Check(0, false)));
    run(&mut ui);
    ui.poll_local(|| {});
    assert_eq!(
        operations.lock().unwrap().last(),
        Some(&AccountOperation::Recheck)
    );
    assert!(ui.input("settings-close", Input::Activate));
    assert_eq!(title(&ui, "setup-title"), "Codex is disabled");
    assert!(ui.input("draft", Input::Edit("blocked".into())));
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    run(&mut ui);
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert!(ui.input(SWITCH, Input::Check(0, true)));
    run(&mut ui);
    ui.poll_local(|| {});
    assert!(ui.input("settings-close", Input::Activate));
    assert!(ui.node("setup-title").is_none());
}

#[test]
fn provider_marks_take_one_muted_ink_and_keep_unfilled_shapes() {
    for provider in RUNTIMES {
        let svg = tint(provider_mark(provider).bytes, Rgb(0xf5, 0xed, 0xe7));
        assert!(svg.contains("<g opacity=\"0.6\" "), "{provider:?}");
        let mut rest = svg.as_str();
        while let Some(at) = rest.find("fill=\"") {
            rest = &rest[at + 6..];
            let value = &rest[..rest.find('"').unwrap()];
            assert!(
                value == "none" || value == "#F5EDE7",
                "{provider:?} {value}"
            );
        }
    }
    assert!(std::ptr::eq(
        muted_mark(AgentProvider::Grok, Rgb(1, 2, 3)),
        muted_mark(AgentProvider::Grok, Rgb(1, 2, 3))
    ));
}

#[test]
fn providers_switching_off_a_runtime_rechecks_only_threads_on_it() {
    use crate::chat::{Account, AccountStatus, AccountTarget};
    let host = Arc::new(Host::default());
    let mut sidebar = crate::chat::build(
        "Example".into(),
        None,
        "codex/test".into(),
        Box::new(|_| panic!("no turn")),
    );
    sidebar.models.initial = crate::model_picker::Selection::new("grok/grok-4".into());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    sidebar.live.as_mut().unwrap().account =
        Some(Account::new(move |target: AccountTarget, operation| {
            seen.lock().unwrap().push((target.provider, operation));
            std::future::ready(AccountStatus::Ready)
        }));
    sidebar.dock.runtimes.host = Some(host);
    let mut ui = Session::new(sidebar, 1280., 820.);
    ui.poll_local(|| {});
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    ui.poll_local(|| {});
    ui.dispatch(Action::Open(0));
    let before = calls.lock().unwrap().len();
    assert_eq!(before, 2);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    run(&mut ui);
    assert!(ui.input("provider-select-grok", Input::Activate));
    assert!(ui.input(SWITCH, Input::Check(0, false)));
    run(&mut ui);
    ui.poll_local(|| {});
    assert_eq!(
        calls.lock().unwrap().len(),
        before,
        "a Codex thread is not rechecked for Grok"
    );
    assert!(ui.input("settings-close", Input::Activate));
    ui.dispatch(Action::Open(1));
    ui.poll_local(|| {});
    assert_eq!(
        calls.lock().unwrap().last(),
        Some(&(AgentProvider::Grok, crate::chat::AccountOperation::Initial)),
        "the Grok thread's old result was dropped"
    );
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    run(&mut ui);
    assert!(ui.input("provider-select-grok", Input::Activate));
    assert!(ui.input(SWITCH, Input::Check(0, true)));
    run(&mut ui);
    ui.poll_local(|| {});
    assert_eq!(
        calls.lock().unwrap().last(),
        Some(&(AgentProvider::Grok, crate::chat::AccountOperation::Recheck))
    );
}

#[test]
fn settings_providers_offer_sign_in_only_for_the_selected_enabled_runtime() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.node("provider-sign-in").is_none());
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert!(
        ui.node("provider-sign-in").is_some(),
        "signed out runtime has no setup action"
    );
    assert!(ui.node("provider-install").is_none());
    let Control::Button { action, .. } = &ui.node("provider-sign-in").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("provider-select-claude", Input::Activate));
    ui.dispatch(stale);
    assert!(ui.node("provider-sign-in").is_none());
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|request| request.delay().is_some()));
    host.disabled.lock().unwrap().insert(AgentProvider::Codex);
    assert!(ui.input(REFRESH, Input::Activate));
    run(&mut ui);
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert!(ui.node("provider-sign-in").is_none());
}

#[test]
fn settings_provider_retries_are_scoped_to_the_original_selection() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert!(ui.input("provider-sign-in", Input::Activate));
    assert!(!ui.input("provider-sign-in", Input::Activate));
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    let failed = requests.pop().unwrap().run().unwrap();
    assert!(ui.input("provider-select-claude", Input::Activate));
    assert!(ui.input("provider-select-codex", Input::Activate));
    assert!(ui.complete(failed));
    assert!(ui.node("provider-error").is_none());
    assert!(ui.node("provider-terminal").is_none());
    assert!(ui.input("provider-sign-in", Input::Activate));
    run(&mut ui);
    assert!(title(&ui, "provider-error").contains("Sign-in"));
    assert!(!ui.input("provider-terminal", Input::Activate));
    assert!(ui.input("provider-select-claude", Input::Activate));
    assert!(ui.node("provider-error").is_none());
}

#[test]
fn settings_providers_add_command_suggests_an_id_and_refuses_invalid_commands() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(
        ui.input("acp-add-provider", Input::Activate),
        "Providers has no Add provider action"
    );
    assert_eq!(ui.take_focus(), Some("acp-command"));
    assert!(ui.input("acp-command", Input::Edit("-version".into())));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(ui.node("acp-error").is_some());
    assert!(ui.node("acp-name").is_none());
    assert!(ui.input("acp-command", Input::Edit("/fixtures/My Agent".into())));
    assert!(ui.input("acp-next", Input::Activate));
    assert_eq!(ui.take_focus(), Some("acp-name"));
    let Control::Field { value, .. } = &ui.node("acp-id").unwrap().control else {
        panic!()
    };
    assert_eq!(value.as_str(), "my-agent");
    assert!(ui.input("acp-back", Input::Activate));
    assert!(ui.input("acp-cancel", Input::Activate));
    assert!(ui.node("acp-command").is_none());
    assert_eq!(ui.take_focus(), Some("acp-add-provider"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn settings_providers_keep_literal_arguments_and_refuse_a_stale_custom_provider_removal() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.input("acp-add-provider", Input::Activate));
    assert!(ui.input("acp-command", Input::Edit("/fixtures/pear".into())));
    assert!(ui.input(
        "acp-args",
        Input::Edit("--name\nOrchard room\n$HOME".into())
    ));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(ui.input("acp-color", Input::Edit("#invalid".into())));
    assert!(ui.input("acp-save", Input::Activate));
    assert!(ui.node("acp-error").is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("acp-color", Input::Edit("#8866ff".into())));
    assert!(ui.input("acp-models", Input::Edit("small\nlarge".into())));
    assert!(ui.input("acp-save", Input::Activate));
    assert!(!ui.input("acp-save", Input::Activate));
    run(&mut ui);
    run(&mut ui);
    let original = host.instance.lock().unwrap().clone().unwrap();
    assert_eq!(original.args, ["--name", "Orchard room", "$HOME"]);
    assert_eq!(original.models, ["small", "large"]);
    let row = |ui: &Session<Sidebar>| {
        let Control::List { rows, .. } = &ui.node("acp-providers").unwrap().control else {
            panic!()
        };
        rows.items()[0].id
    };
    let first = row(&ui);
    assert!(ui.input("acp-providers", Input::Check(first, false)));
    run(&mut ui);
    run(&mut ui);
    assert!(!host.instance.lock().unwrap().as_ref().unwrap().enabled);
    let updated = row(&ui);
    assert_ne!(first, updated);
    assert!(ui.input("acp-providers", Input::Open(updated)));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(ui.node("acp-id").is_none());
    assert!(ui.input("acp-remove", Input::Activate));
    assert!(ui.input("acp-back", Input::Activate));
    assert!(ui.input("acp-remove", Input::Activate));
    assert!(ui.input("acp-confirm-remove", Input::Activate));
    host.instance.lock().unwrap().as_mut().unwrap().name = "Changed elsewhere".into();
    run(&mut ui);
    assert!(ui.node("acp-error").is_some());
    assert_eq!(
        host.instance.lock().unwrap().as_ref().unwrap().name,
        "Changed elsewhere"
    );
}

#[test]
fn settings_providers_kiro_preserves_command_drafts_and_inherits_the_driver_defaults() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.input("acp-add-provider", Input::Activate));
    assert!(ui.input("acp-command", Input::Edit("/fixtures/plum".into())));
    assert!(ui.input("acp-args", Input::Edit("--keep-this".into())));
    assert!(
        ui.input("acp-source-kiro", Input::Activate),
        "missing Kiro provider source"
    );
    assert!(ui.node("acp-args").is_none());
    assert!(ui.input("acp-command", Input::Edit("/fixtures/kiro".into())));
    assert!(ui.input("acp-source-command", Input::Activate));
    let Control::Field { value, .. } = &ui.node("acp-command").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "/fixtures/plum");
    assert!(ui.input("acp-source-kiro", Input::Activate));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(ui.input("acp-name", Input::Edit("My team".into())));
    assert!(ui.input("acp-id", Input::Edit(String::new())));
    assert!(ui.node("acp-models").is_none());
    assert!(ui.input("acp-save", Input::Activate));
    run(&mut ui);
    let saved = host.instance.lock().unwrap().clone().unwrap();
    assert_eq!(
        saved,
        AcpInstance::kiro("kiro_my-team".into(), "My team".into(), "/fixtures/kiro")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_providers_review_variables_before_saving_ordered_command_environment() {
    use bruhs_models::agent_extensions::AcpVariable;
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.input("acp-add-provider", Input::Activate));
    assert!(ui.input("acp-command", Input::Edit("/fixtures/orchard".into())));
    assert!(
        ui.input("acp-add-variable", Input::Activate),
        "Custom provider setup must offer Add variable"
    );
    assert_eq!(ui.take_focus(), Some("acp-variable-name"));
    assert!(ui.input("acp-variable-plain", Input::Activate));
    assert!(ui.input("acp-variable-name", Input::Edit("12-invalid".into())));
    assert!(ui.input(
        "acp-variable-value",
        Input::Edit("  literal $HOME  ".into())
    ));
    assert!(ui.input("acp-variable-done", Input::Activate));
    assert!(ui.node("acp-variable-error").is_some());
    assert!(ui.input("acp-variable-name", Input::Edit("PROJECT".into())));
    assert!(ui.input("acp-variable-done", Input::Activate));
    assert!(ui.input("acp-add-variable", Input::Activate));
    assert!(ui.input("acp-variable-plain", Input::Activate));
    assert!(ui.input("acp-variable-name", Input::Edit("PROJECT".into())));
    assert!(ui.input("acp-variable-value", Input::Edit("second".into())));
    assert!(ui.input("acp-variable-done", Input::Activate));
    assert!(ui.node("acp-variable-error").is_some());
    assert!(ui.input("acp-variable-name", Input::Edit("BASE".into())));
    assert!(ui.input("acp-variable-done", Input::Activate));
    assert!(ui.input("acp-source-kiro", Input::Activate));
    assert!(ui.node("acp-add-variable").is_none());
    assert!(ui.input("acp-source-command", Input::Activate));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(host.instance.lock().unwrap().is_none());
    assert!(ui.input("acp-save", Input::Activate));
    run(&mut ui);
    let saved = host.instance.lock().unwrap().clone().unwrap();
    assert_eq!(
        saved
            .environment
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["PROJECT", "BASE"]
    );
    assert_eq!(
        saved.environment["PROJECT"],
        AcpVariable::Plain {
            value: "  literal $HOME  ".into()
        }
    );
    assert_eq!(
        saved.environment["BASE"],
        AcpVariable::Plain {
            value: "second".into()
        }
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_providers_configure_native_acp_selectors_and_follow_the_edited_name() {
    use bruhs_models::agent::PermissionMode;
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.input("acp-add-provider", Input::Activate));
    assert!(ui.input("acp-command", Input::Edit("/fixtures/orchard".into())));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(
        ui.input("acp-modes", Input::Activate),
        "Custom providers need native ACP model and mode selectors"
    );
    assert!(ui.input("acp-plan", Input::Edit(" inspect ".into())));
    assert!(ui.input("acp-mode-option", Input::Edit("agent-mode".into())));
    assert!(ui.input("acp-model-option", Input::Edit("model-name".into())));
    assert!(ui.input("acp-modes", Input::Activate));
    assert!(ui.input("acp-name", Input::Edit("Pear Team".into())));
    let Control::Field { value, .. } = &ui.node("acp-id").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "pear-team");
    assert!(ui.input("acp-id", Input::Edit("pear-cli".into())));
    assert!(ui.input("acp-name", Input::Edit("Pear".into())));
    assert!(ui.input("acp-save", Input::Activate));
    run(&mut ui);
    let saved = host.instance.lock().unwrap().clone().unwrap();
    assert_eq!(saved.id, "pear-cli");
    assert_eq!(saved.modes.len(), 1);
    assert_eq!(saved.modes[PermissionMode::Plan.as_str()], "inspect");
    assert_eq!(saved.mode_config_id.as_deref(), Some("agent-mode"));
    assert_eq!(saved.model_config_id.as_deref(), Some("model-name"));
}

#[cfg(target_os = "macos")]
#[test]
fn settings_providers_keep_the_editor_centered_and_its_footer_visible_while_scrolling() {
    let host = Arc::new(Host::default());
    let mut model = Sidebar::fixture();
    model.dock.runtimes.host = Some(host.clone());
    let mut ui = Session::with_scroll_areas(model, 1100., 820.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input(LINK, Input::Activate));
    run(&mut ui);
    assert!(ui.input("acp-add-provider", Input::Activate));
    let rect = ui.dialog_bounds().expect("provider dialog");
    assert_eq!(
        rect.width, 768.,
        "Provider editing needs its own centered dialog"
    );
    assert_eq!(rect.x, 166.);
    assert!(ui.node("settings-providers").is_none());
    assert!(ui.input("acp-command", Input::Edit("/fixtures/pear".into())));
    assert!(ui.input("acp-add-variable", Input::Activate));
    assert!(ui.node("acp-title").is_some());
    assert!(ui.node("acp-variable-name").is_some());
    assert_eq!(ui.node("acp-variable-done").unwrap().scroll, None);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("acp-add-variable"));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(ui.input("acp-modes", Input::Activate));
    ui.resize(610., 570.);
    let compact = ui.dialog_bounds().unwrap();
    assert_eq!(compact.width, 578.);
    assert!(compact.height <= 530.);
    assert_eq!(ui.node("acp-save").unwrap().scroll, None);
    assert_eq!(ui.node("acp-title").unwrap().scroll, None);
    assert_eq!(
        ui.node("acp-model-option").unwrap().scroll,
        Some("custom-provider-scroll")
    );
    assert!(ui.input("acp-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some("acp-add-provider"));
    assert!(host.instance.lock().unwrap().is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn settings_providers_edit_registry_overrides_without_detaching_the_managed_launcher() {
    use bruhs_models::agent_extensions::{RegistryDefaults, RegistryOrigin};
    let host = Arc::new(Host::default());
    let mut ui = open(&host);
    run(&mut ui);
    assert!(ui.input("acp-add-provider", Input::Activate));
    assert!(ui.input("acp-command", Input::Edit("/fixture/managed".into())));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(ui.input("acp-save", Input::Activate));
    run(&mut ui);
    run(&mut ui);
    let mut instance = host.instance.lock().unwrap().clone().unwrap();
    let mut origin = RegistryOrigin {
        agent_id: "orchard.pear".into(),
        version: "1.3.8".into(),
        distribution: "Binary".into(),
        executable_override: None,
        auth_method_id: Some("token".into()),
        defaults: Some(RegistryDefaults {
            args: vec!["--native".into()],
            environment: Default::default(),
        }),
    };
    instance.registry = Some(origin.clone());
    *host.instance.lock().unwrap() = Some(instance.clone());
    assert!(ui.input("provider-health-check", Input::Activate));
    run(&mut ui);
    let Control::List { rows, .. } = &ui.node("acp-providers").unwrap().control else {
        panic!()
    };
    let id = rows.items()[0].id;
    assert!(ui.input("acp-providers", Input::Open(id)));
    assert!(
        ui.node("acp-registry-origin").is_some(),
        "Registry instances must identify the managed launch command"
    );
    assert!(ui.node("acp-command").is_none());
    assert!(ui.input("acp-registry-executable", Input::Edit(" --unsafe".into())));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(ui.node("acp-error").is_some());
    assert!(ui.input(
        "acp-registry-executable",
        Input::Edit(" /fixture/other ".into())
    ));
    assert!(ui.input("acp-registry-auth-method", Input::Edit("   ".into())));
    assert!(ui.input("acp-next", Input::Activate));
    assert!(ui.input("acp-save", Input::Activate));
    run(&mut ui);
    origin.executable_override = Some("/fixture/other".into());
    origin.auth_method_id = None;
    instance.registry = Some(origin);
    assert_eq!(host.instance.lock().unwrap().as_ref(), Some(&instance));
}

#[test]
fn settings_providers_keep_add_provider_in_place_while_the_first_check_runs() {
    let mut ui = open(&Arc::new(Host::default()));
    let add = |ui: &Session<Sidebar>| {
        let node = ui
            .node("acp-add-provider")
            .expect("Add provider keeps its place");
        let Control::Button { enabled, .. } = node.control else {
            panic!("expected a button")
        };
        (node.bounds.x + node.bounds.width, enabled)
    };
    let (edge, enabled) = add(&ui);
    assert!(!enabled);
    assert!(!ui.input("acp-add-provider", Input::Activate));
    run(&mut ui);
    assert_eq!(add(&ui), (edge, true));
}

#[test]
fn settings_providers_center_the_enabled_name_beside_its_switch() {
    struct Name(peel::Rows);
    impl peel::App for Name {
        type Action = ();
        fn view(&self) -> peel::View<()> {
            self.0
                .cell(0, crate::appearance::theme())
                .expect("Enabled draws its own name")
        }
        fn update(&mut self, (): (), _: &mut peel::Context<()>) {}
    }
    let ui = open(&Arc::new(Host::default()));
    let Control::List { rows, .. } = &ui.node(SWITCH).unwrap().control else {
        panic!("expected the Enabled switch")
    };
    let height = f64::from(rows.cell_height_at(0).unwrap_or(32));
    let name = Session::new(Name(rows.clone()), 300., height);
    let bounds = name.node("provider-enabled-label").unwrap().bounds;
    assert_eq!(bounds.x, 15.);
    assert!((bounds.y * 2. + bounds.height - height).abs() < 1.);
    assert_eq!(
        rows.items()[0].check_label.as_deref(),
        Some("Enable Claude Code")
    );
}
