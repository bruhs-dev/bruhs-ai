use super::*;
use peel::{Control, Input, Session, Shortcut};

#[derive(Default)]
struct Store {
    state: ExportSettings,
    calls: Vec<(Signal, Job, String)>,
    fail_read: bool,
    fail_save: bool,
}
struct Host(Arc<Mutex<Store>>);
impl ReceiverHost for Host {
    fn settings(&self, change: Option<&SetEndpoint>) -> Result<ExportSettings, &'static str> {
        let mut store = self.0.lock().unwrap();
        if let Some(change) = change {
            let i = change.signal.index();
            assert!(store.state.signals[i].environment.is_none());
            store
                .calls
                .push((change.signal, Job::Save, change.url.clone()));
            if store.fail_save {
                return Err("Save failed");
            }
            store.state.signals[i].url.clone_from(&change.url);
        } else if store.fail_read {
            return Err("Owner offline");
        }
        Ok(store.state.clone())
    }
    fn check(&self, change: &SetEndpoint) -> Result<(), &'static str> {
        let mut store = self.0.lock().unwrap();
        assert_eq!(store.state.signals[change.signal.index()].url, change.url);
        store
            .calls
            .push((change.signal, Job::Check, change.url.clone()));
        drop(store);
        Ok(())
    }
}
fn finish(ui: &mut Session<Sidebar>) {
    let requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    for r in requests {
        assert!(ui.complete(r.run().unwrap()));
    }
}
fn open(fail_read: bool) -> (Session<Sidebar>, Arc<Mutex<Store>>) {
    let mut data = Store {
        fail_read,
        ..Default::default()
    };
    data.state.signals[1] = Endpoint {
        url: "https://metrics.invalid".into(),
        environment: Some(Signal::Metrics.variable().into()),
    };
    let store = Arc::new(Mutex::new(data));
    let mut model = Sidebar::fixture();
    model
        .dock
        .diagnostics
        .attach(Some(Arc::new(Host(store.clone()))));
    let mut ui = Session::new(model, 1100., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.take_requests().iter().all(|r| r.delay().is_some()));
    assert!(ui.input("settings-diagnostics", Input::Activate));
    finish(&mut ui);
    (ui, store)
}

#[test]
fn diagnostics_receiver_checks_only_the_submitted_url_after_a_successful_save() {
    let (mut ui, store) = open(false);
    for invalid in [
        "https://",
        "https://owner:token@example.invalid",
        "file:///fixture",
        "https://fixture.invalid/#fragment",
    ] {
        assert!(ui.input(URLS[0], Input::Edit(invalid.into())));
        assert!(ui.node(CHECKS[0]).is_none());
        assert!(ui.input(URLS[0], Input::Activate));
        assert!(ui.take_requests().is_empty());
    }
    let trace = "https://example.invalid/v1/traces";
    assert!(ui.input(URLS[0], Input::Edit(trace.into())));
    assert!(ui.input(URLS[0], Input::Activate));
    assert!(ui.input(CHECKS[0], Input::Activate));
    assert!(!ui.input(CHECKS[0], Input::Activate));
    assert!(ui.input(URLS[0], Input::Edit(format!("{trace}/changed"))));
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input(CHECKS[0], Input::Activate));
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui
        .node(STATUS[0])
        .unwrap()
        .control
        .name()
        .contains("answered"));
    assert!(ui.input(URLS[0], Input::Edit(String::new())));
    assert!(ui.input(URLS[0], Input::Activate));
    finish(&mut ui);
    let calls = &store.lock().unwrap().calls;
    assert_eq!(calls.len(), 4);
    assert!(matches!(&calls[0],(Signal::Traces,Job::Save,url) if url==trace));
    assert!(matches!(&calls[1],(Signal::Traces,Job::Save,url) if url.ends_with("/changed")));
    assert!(matches!(&calls[2],(Signal::Traces,Job::Check,url) if url.ends_with("/changed")));
    assert!(matches!(&calls[3],(Signal::Traces,Job::Save,url) if url.is_empty()));
}

#[test]
fn diagnostics_receivers_retry_without_editing_environment_overrides_or_probing_after_close() {
    let (mut ui, store) = open(true);
    assert!(ui.node("export-error").is_some());
    store.lock().unwrap().fail_read = false;
    assert!(ui.input("export-retry", Input::Activate));
    finish(&mut ui);
    assert!(matches!(
        ui.node(URLS[1]).unwrap().control,
        Control::Field { enabled: false, .. }
    ));
    assert!(ui.input(CHECKS[1], Input::Activate));
    finish(&mut ui);
    store.lock().unwrap().fail_save = true;
    assert!(ui.input(URLS[2], Input::Edit("https://logs.invalid".into())));
    assert!(ui.input(CHECKS[2], Input::Activate));
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert_eq!(ui.node(STATUS[2]).unwrap().control.name(), "Save failed");
    store.lock().unwrap().fail_save = false;
    assert!(ui.input(CHECKS[2], Input::Activate));
    assert!(ui.dismiss_dialog());
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert_eq!(store.lock().unwrap().calls.len(), 3);
}

#[test]
fn diagnostics_receiver_reopening_does_not_restart_a_dismissed_check() {
    let (mut ui, store) = open(false);
    assert!(ui.input(URLS[0], Input::Edit("https://traces.invalid".into())));
    assert!(ui.input(CHECKS[0], Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-diagnostics", Input::Activate));
    finish(&mut ui);
    assert!(
        ui.take_requests().is_empty(),
        "reopening restarted a dismissed check"
    );
    assert_eq!(store.lock().unwrap().calls.len(), 1);
}
