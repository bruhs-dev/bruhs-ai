use super::*;
use bruhs_models::agent_extensions::RegistryDefaults;
use peel::{Control, Input, Session, Shortcut};
use std::sync::{atomic::AtomicUsize, mpsc, Mutex};

const TOKEN: &str = "registry-only-failure-details";
#[derive(Default)]
struct Calls {
    loads: Mutex<Vec<bool>>,
    attempts: AtomicUsize,
    started: Mutex<Option<mpsc::Sender<mpsc::Sender<()>>>>,
    offline: AtomicBool,
    already: AtomicBool,
    failed: AtomicBool,
    saved: Mutex<Option<AcpInstance>>,
}
struct Release(String, Arc<Calls>);
impl RegistryAgent for Release {
    fn name(&self) -> &str {
        &self.0
    }
    fn description(&self) -> &str {
        "Local example"
    }
    fn origin(&self) -> RegistryOrigin {
        RegistryOrigin {
            agent_id: self.0.clone(),
            version: "1.4.1".into(),
            distribution: "npm".into(),
            executable_override: None,
            auth_method_id: None,
            defaults: Some(RegistryDefaults {
                args: vec!["--alpha".into(), "literal $HOME".into()],
                environment: std::collections::BTreeMap::from([("COLOUR".into(), "purple".into())]),
            }),
        }
    }
    fn search_rank(&self, query: &str) -> Option<u8> {
        if query == self.0 {
            Some(0)
        } else if self.0.contains(query) {
            Some(1)
        } else {
            None
        }
    }
    fn prepare(&self, cancel: &AtomicBool) -> io::Result<String> {
        assert!(!cancel.load(Ordering::Acquire));
        self.1.attempts.fetch_add(1, Ordering::AcqRel);
        let started = self.1.started.lock().unwrap().take();
        if let Some(started) = started {
            let (resume, wait) = mpsc::channel();
            started.send(resume).unwrap();
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            assert!(cancel.load(Ordering::Acquire));
            return Err(io::ErrorKind::Interrupted.into());
        }
        if self.1.failed.load(Ordering::Acquire) {
            Err(io::Error::other(TOKEN))
        } else {
            Ok("/fixtures/pear-agent".into())
        }
    }
}
struct Host(Arc<Calls>);
impl RuntimeHost for Host {
    fn offers_registry(&self) -> bool {
        true
    }
    fn registry(&self, refresh: bool) -> io::Result<RegistryCatalog> {
        self.0.loads.lock().unwrap().push(refresh);
        if self.0.offline.load(Ordering::Acquire) {
            return Err(io::Error::other(TOKEN));
        }
        let mut added = HashSet::from(["agent.1".into()]);
        if self.0.already.load(Ordering::Acquire) {
            added.insert("agent.24".into());
        }
        let agents = (1..=24)
            .map(|i| format!("agent.{i}"))
            .chain(["codex-acp".into()])
            .map(|id| Arc::new(Release(id, self.0.clone())) as Arc<dyn RegistryAgent>)
            .collect();
        Ok(RegistryCatalog {
            agents,
            added,
            cached: !refresh,
        })
    }
    fn check(&self) -> Vec<RuntimeCheck> {
        vec![]
    }
    fn disabled(&self) -> io::Result<HashSet<AgentProvider>> {
        Ok(Default::default())
    }
    fn set_enabled(&self, _: AgentProvider, _: bool) -> io::Result<()> {
        unreachable!()
    }
    fn inventory(&self) -> RuntimeInventory {
        RuntimeInventory {
            builtin: vec![],
            custom: Some(Ok(self
                .0
                .saved
                .lock()
                .unwrap()
                .iter()
                .cloned()
                .map(|mut instance| {
                    if self.0.already.load(Ordering::Acquire) {
                        instance.registry =
                            Some(Release("agent.24".into(), self.0.clone()).origin());
                    }
                    CustomRuntime {
                        instance,
                        status: None,
                    }
                })
                .collect())),
        }
    }
    fn edit_instance(
        &self,
        before: Option<&AcpInstance>,
        after: Option<&AcpInstance>,
    ) -> io::Result<()> {
        let mut saved = self.0.saved.lock().unwrap();
        assert_eq!(before, saved.as_ref());
        *saved = after.cloned();
        drop(saved);
        Ok(())
    }
}

fn click(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
fn text(ui: &mut Session<Sidebar>, key: Key, value: &str) {
    assert!(ui.input(key, Input::Edit(value.into())), "{key}");
}
fn field(ui: &Session<Sidebar>, key: Key) -> String {
    let Control::Field { value, .. } = &ui.node(key).unwrap().control else {
        panic!()
    };
    value.clone()
}
fn hits(ui: &Session<Sidebar>) -> Vec<Item> {
    let Control::List { rows, .. } = &ui.node(RESULTS).unwrap().control else {
        panic!()
    };
    rows.items().to_vec()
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
fn open() -> (Arc<Calls>, Session<Sidebar>) {
    let calls = Arc::new(Calls::default());
    let mut model = Sidebar::fixture();
    model.dock.runtimes.host = Some(Arc::new(Host(calls.clone())));
    let mut ui = Session::new(model, 1100., 850.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    click(&mut ui, "settings-providers");
    run(&mut ui);
    click(&mut ui, ADD);
    text(&mut ui, COMMAND, "/fixture/before");
    text(&mut ui, "acp-args", "draft --arg");
    assert!(calls.loads.lock().unwrap().is_empty());
    click(&mut ui, BROWSE);
    assert_eq!(ui.take_focus(), Some(SEARCH));
    (calls, ui)
}
fn review(ui: &mut Session<Sidebar>) {
    run(ui);
    text(ui, SEARCH, "agent.24");
    assert_eq!(hits(ui).len(), 1);
    let row = hits(ui)[0].id;
    assert!(ui.input(RESULTS, Input::Open(row)));
}
#[test]
fn registry_searches_beyond_twenty_and_reviews_before_install_then_preserves_the_release() {
    let (calls, mut ui) = open();
    run(&mut ui);
    assert!(ui.node("acp-registry-cached").is_some());
    assert_eq!(hits(&ui).len(), 20);
    assert!(ui
        .node("acp-registry-count")
        .unwrap()
        .control
        .name()
        .contains("20 of 24"));
    let added = hits(&ui)[0].id;
    assert!(ui.input(RESULTS, Input::Open(added)));
    assert!(ui.node(ERROR).is_some());
    assert!(ui.node(PREPARE_BUTTON).is_none());
    click(&mut ui, "acp-registry-refresh");
    review(&mut ui);
    assert_eq!(*calls.loads.lock().unwrap(), [false, true]);
    assert!(ui.node("acp-registry-trust").is_some());
    assert_eq!(calls.attempts.load(Ordering::Acquire), 0);
    click(&mut ui, PREPARE_BUTTON);
    assert!(ui.node(PREPARE_BUTTON).is_none());
    run(&mut ui);
    assert_eq!(calls.attempts.load(Ordering::Acquire), 1);
    assert!(calls.saved.lock().unwrap().is_none());
    assert_eq!(ui.take_focus(), Some(EXEC));
    text(&mut ui, AUTH, " session ");
    click(&mut ui, "acp-back-registry");
    assert_eq!(field(&ui, SEARCH), "agent.24");
    let row = hits(&ui)[0].id;
    assert!(ui.input(RESULTS, Input::Open(row)));
    click(&mut ui, PREPARE_BUTTON);
    assert_eq!(calls.attempts.load(Ordering::Acquire), 1);
    assert_eq!(field(&ui, AUTH), " session ");
    click(&mut ui, "acp-next");
    assert_eq!(field(&ui, "acp-id"), "agent-24");
    click(&mut ui, "acp-save");
    run(&mut ui);
    let saved = calls.saved.lock().unwrap().clone().unwrap();
    assert_eq!(saved.command, "/fixtures/pear-agent");
    assert_eq!(saved.args, ["--alpha", "literal $HOME"]);
    assert_eq!(
        saved.environment["COLOUR"],
        AcpVariable::Plain {
            value: "purple".into()
        }
    );
    let mut origin = Release("agent.24".into(), calls).origin();
    origin.auth_method_id = Some("session".into());
    assert_eq!(saved.registry, Some(origin));
}

#[test]
fn registry_id_entry_rejects_unknown_and_installed_releases_and_restores_the_local_draft() {
    let (calls, mut ui) = open();
    calls.already.store(true, Ordering::Release);
    run(&mut ui);
    click(&mut ui, "acp-source-id");
    for value in ["../no-such-release", "agent.24"] {
        text(&mut ui, IDENTIFIER, value);
        click(&mut ui, "acp-registry-review");
        assert!(ui.node(ERROR).is_some());
        assert!(ui.node(PREPARE_BUTTON).is_none());
    }
    text(&mut ui, IDENTIFIER, "  agent.4 ");
    click(&mut ui, "acp-registry-review");
    assert!(ui.node(PREPARE_BUTTON).is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(IDENTIFIER));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(BROWSE));
    assert_eq!(field(&ui, COMMAND), "/fixture/before");
    assert_eq!(calls.attempts.load(Ordering::Acquire), 0);
    assert!(calls.saved.lock().unwrap().is_none());
}

#[test]
fn registry_cancel_in_flight_never_dispatches_a_waiting_install_or_accepts_a_late_result() {
    let (calls, mut ui) = open();
    review(&mut ui);
    click(&mut ui, PREPARE_BUTTON);
    let pending = ui
        .take_requests()
        .into_iter()
        .find(|r| r.delay().is_none())
        .unwrap();
    click(&mut ui, "acp-registry-cancel");
    if let Some(done) = pending.run() {
        assert!(!ui.complete(done));
    }
    assert_eq!(calls.attempts.load(Ordering::Acquire), 0);
    click(&mut ui, PREPARE_BUTTON);
    let result = ui
        .take_requests()
        .into_iter()
        .find(|r| r.delay().is_none())
        .unwrap()
        .run()
        .unwrap();
    click(&mut ui, "acp-editor-close");
    click(&mut ui, ADD);
    if ui.complete(result) {
        assert!(ui.node("acp-registry-origin").is_none());
    }
    assert!(field(&ui, COMMAND).is_empty());
    assert_eq!(calls.attempts.load(Ordering::Acquire), 1);
    assert!(calls.saved.lock().unwrap().is_none());
}

#[test]
fn registry_service_failures_hide_diagnostics_and_keep_the_matching_review_for_retry() {
    let (calls, mut ui) = open();
    calls.offline.store(true, Ordering::Release);
    run(&mut ui);
    assert!(!ui.node(ERROR).unwrap().control.name().contains(TOKEN));
    calls.offline.store(false, Ordering::Release);
    click(&mut ui, "acp-registry-refresh");
    review(&mut ui);
    calls.failed.store(true, Ordering::Release);
    click(&mut ui, PREPARE_BUTTON);
    run(&mut ui);
    assert!(!ui.node(ERROR).unwrap().control.name().contains(TOKEN));
    assert!(ui.node(PREPARE_BUTTON).is_some());
    assert!(calls.saved.lock().unwrap().is_none());
    calls.failed.store(false, Ordering::Release);
    click(&mut ui, PREPARE_BUTTON);
    run(&mut ui);
    assert!(ui.node("acp-registry-origin").is_some());
}
#[test]
fn read_only_settings_reject_registry_dispatch_even_if_an_old_action_arrives() {
    let calls = Arc::new(Calls::default());
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(std::path::PathBuf::from("/fixture/readonly"));
    model.dock.library.writable = false;
    model.dock.runtimes.host = Some(Arc::new(Host(calls.clone())));
    let mut ui = Session::new(model, 1100., 850.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    click(&mut ui, "settings-providers");
    run(&mut ui);
    assert!(ui.node(ADD).is_none());
    ui.dispatch(action(Event::New));
    ui.dispatch(choose(Choice::Browse(1)));
    run(&mut ui);
    assert!(ui.node(BROWSE).is_none());
    assert!(calls.loads.lock().unwrap().is_empty());
    assert_eq!(calls.attempts.load(Ordering::Acquire), 0);
}

#[test]
fn registry_refresh_ignores_an_old_review_and_resumes_search_on_manual_back() {
    let (calls, mut ui) = open();
    run(&mut ui);
    let old = hits(&ui)[1].id;
    click(&mut ui, "acp-source-id");
    click(&mut ui, "acp-registry-refresh");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(SEARCH));
    run(&mut ui);
    ui.dispatch(choose(Choice::Review(old)));
    assert!(ui.node(PREPARE_BUTTON).is_none());
    assert_eq!(hits(&ui).len(), 20);
    assert_eq!(calls.attempts.load(Ordering::Acquire), 0);
}

#[test]
fn registry_close_stops_the_active_worker_before_it_can_return_a_launcher() {
    let (calls, mut ui) = open();
    review(&mut ui);
    let (started, ready) = mpsc::channel();
    *calls.started.lock().unwrap() = Some(started);
    click(&mut ui, PREPARE_BUTTON);
    let request = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(PREPARE))
        .unwrap();
    let worker = std::thread::spawn(move || request.run().is_none());
    let resume = ready.recv_timeout(Duration::from_secs(10)).unwrap();
    click(&mut ui, "acp-editor-close");
    resume.send(()).unwrap();
    assert!(worker.join().unwrap());
    assert_eq!(calls.attempts.load(Ordering::Acquire), 1);
    assert!(calls.saved.lock().unwrap().is_none());
    assert_eq!(ui.take_focus(), Some(ADD));
}
