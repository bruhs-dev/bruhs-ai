use super::*;
use bruhs_models::{
    delivery::writer_catalog::WriterCatalog,
    reactive::{ReactiveCommand, ReactiveRun, ReactiveSnapshot},
};
use peel::{Control, Input, Session, Shortcut};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

#[derive(Default)]
struct Host {
    settings: Mutex<Preferences>,
    writes: Mutex<Vec<Preferences>>,
    offline: AtomicBool,
    fail: AtomicBool,
}
impl Host {
    fn saved(&self) -> Preferences {
        self.settings.lock().expect("fixture").clone()
    }
    fn writes(&self) -> Vec<Preferences> {
        self.writes.lock().expect("commands").clone()
    }
}
impl AutomationHost for Host {
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        if self.offline.load(Ordering::Relaxed) {
            return Err("private service diagnostic".into());
        }
        Ok(ReactiveSnapshot {
            notification_settings: self.saved(),
            ..Default::default()
        })
    }
    fn trusted(&self, _: &str) -> bool {
        false
    }
    fn models(&self, _: &str) -> Result<WriterCatalog, String> {
        unreachable!()
    }
    fn runs(&self, _: &str) -> Result<Vec<ReactiveRun>, String> {
        unreachable!()
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        let ReactiveCommand::SetNotificationSettings { settings } = command else {
            panic!("unexpected command")
        };
        self.writes.lock().expect("commands").push(settings.clone());
        if self.fail.load(Ordering::Relaxed) {
            return Err("private service diagnostic".into());
        }
        *self.settings.lock().expect("fixture") = settings;
        self.snapshot()
    }
}
fn open(host: &Arc<Host>, readonly: bool) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.automations.host = Some(host.clone());
    if readonly {
        model.dock.library.source = Some("fictional".into());
    }
    let mut ui = Session::new(model, 1190., 850.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, LINK);
    ui
}
fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}
fn text(ui: &mut Session<Sidebar>, key: Key, value: &str) {
    assert!(ui.input(key, Input::Edit(value.to_owned())), "{key}");
}
fn value(ui: &Session<Sidebar>, key: Key) -> String {
    let Control::Field { value, .. } = &ui.node(key).unwrap().control else {
        panic!("missing field")
    };
    value.to_string()
}
fn run(ui: &mut Session<Sidebar>) {
    let request = ui
        .take_requests()
        .into_iter()
        .find(|r| r.key() == Some(REQUEST))
        .expect("notification request");
    assert!(ui.complete(request.run().expect("fixture response")));
}
fn spoken(ui: &Session<Sidebar>, key: Key) -> String {
    ui.node(key)
        .unwrap()
        .control
        .accessibility_label()
        .unwrap()
        .to_owned()
}
fn no_request(ui: &mut Session<Sidebar>) {
    assert!(ui
        .take_requests()
        .into_iter()
        .all(|r| r.key() != Some(REQUEST)));
}
fn quiet(start: &str) -> QuietHours {
    QuietHours {
        start: start.into(),
        end: "07:00".into(),
        time_zone: "UTC".into(),
    }
}
#[test]
fn agent_notifications_only_save_changed_fields_and_merge_unrelated_server_switches() {
    let host = Arc::new(Host::default());
    host.settings.lock().unwrap().quiet_hours = Some(quiet("22:00"));
    let mut ui = open(&host, false);
    assert!(ui.node(STATUS).is_some());
    run(&mut ui);
    assert_eq!(spoken(&ui, UPDATES), "Updates, off");
    assert_eq!(spoken(&ui, QUIET), "Quiet hours, on");
    assert_eq!(spoken(&ui, SAVE), "Save notification settings");
    press(&mut ui, UPDATES);
    press(&mut ui, UPDATES);
    assert!(!ui.input(SAVE, Input::Activate));
    no_request(&mut ui);
    text(&mut ui, START, " 21:30 ");
    host.settings.lock().unwrap().system_ask = true;
    press(&mut ui, SAVE);
    assert!(!ui.input(SAVE, Input::Activate));
    assert!(!ui.input(QUESTIONS, Input::Activate));
    run(&mut ui);
    assert_eq!(
        host.writes(),
        [Preferences {
            system_notify: false,
            system_ask: true,
            quiet_hours: Some(quiet("21:30"))
        }]
    );
    assert_eq!(spoken(&ui, QUESTIONS), "Questions, on");
    assert_eq!(value(&ui, START), "21:30");
    assert!(ui.take_alerts().is_empty());
    assert!(!ui.input(RESTORE, Input::Activate));
}
#[test]
fn agent_notifications_validation_and_failed_save_keep_the_draft_until_explicit_discard() {
    let host = Arc::new(Host::default());
    host.offline.store(true, Ordering::Relaxed);
    let mut ui = open(&host, false);
    run(&mut ui);
    assert_eq!(ui.node(STATUS).unwrap().control.name(), OFFLINE);
    host.offline.store(false, Ordering::Relaxed);
    press(&mut ui, RETRY);
    run(&mut ui);
    press(&mut ui, QUIET);
    assert_eq!(value(&ui, START), "22:00");
    assert_eq!(value(&ui, END), "07:00");
    assert_eq!(value(&ui, ZONE), "UTC");
    for (key, bad, good) in [
        (START, "25:42", "20:30"),
        (END, "not a time", "07:00"),
        (ZONE, " ", "UTC"),
    ] {
        text(&mut ui, key, bad);
        press(&mut ui, SAVE);
        assert_eq!(ui.take_focus(), Some(key));
        no_request(&mut ui);
        text(&mut ui, key, good);
    }
    press(&mut ui, QUIET);
    assert!(ui.node(START).is_none());
    press(&mut ui, QUIET);
    assert_eq!(value(&ui, START), "20:30");
    host.fail.store(true, Ordering::Relaxed);
    press(&mut ui, SAVE);
    run(&mut ui);
    assert_eq!(ui.node(STATUS).unwrap().control.name(), FAILED);
    assert_eq!(value(&ui, START), "20:30");
    assert_eq!(host.writes().len(), 1);
    host.settings.lock().unwrap().quiet_hours = Some(quiet("21:15"));
    host.fail.store(false, Ordering::Relaxed);
    press(&mut ui, SAVE);
    run(&mut ui);
    assert_eq!(ui.node(STATUS).unwrap().control.name(), CHANGED);
    assert_eq!(host.writes().len(), 1);
    press(&mut ui, RESET);
    run(&mut ui);
    assert_eq!(value(&ui, START), "21:15");
    assert!(!ui.input(SAVE, Input::Activate));
}
#[test]
fn agent_notifications_reset_and_banner_click_leave_unsaved_agent_choices_alone() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host, false);
    run(&mut ui);
    press(&mut ui, QUESTIONS);
    press(&mut ui, IN_APP);
    press(&mut ui, RESTORE);
    assert_eq!(ui.take_focus(), Some(CANCEL));
    assert!(!ui.activate_alert("absent"));
    assert!(ui.node(CONFIRM).is_some());
    press(&mut ui, CONFIRM);
    assert!(!ui.model().alerts.prefs.in_app);
    assert_eq!(spoken(&ui, QUESTIONS), "Questions, on");
    let thread = ui.model().current.clone();
    assert!(ui.activate_alert(&thread));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node(LINK).is_none());
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    press(&mut ui, LINK);
    assert_eq!(spoken(&ui, QUESTIONS), "Questions, on");
    no_request(&mut ui);
    assert!(host.writes().is_empty());
    press(&mut ui, SAVE);
    press(&mut ui, "settings-close");
    run(&mut ui);
    assert_eq!(host.writes().len(), 1);
    assert!(host.saved().system_ask);
    assert!(ui.node(LINK).is_none());
    assert!(ui.take_alerts().is_empty());
}
#[test]
fn agent_notifications_are_unavailable_in_read_only_workspaces() {
    let host = Arc::new(Host::default());
    let mut ui = open(&host, true);
    no_request(&mut ui);
    assert!(ui.node(SAVE).is_none());
    ui.dispatch(dispatch(Event::Save));
    no_request(&mut ui);
    assert!(host.writes().is_empty());
}
#[test]
fn agent_notifications_open_from_automations_and_close_back_to_the_invoker() {
    let host = Arc::new(Host::default());
    let mut model = Sidebar::fixture();
    model.dock.automations.host = Some(host);
    model.dock.page = crate::dock::Page::Automations;
    let mut ui = Session::with_scroll_areas(model, 1100., 810.);
    press(&mut ui, SHORTCUT);
    run(&mut ui);
    press(&mut ui, QUIET);
    ui.resize(610., 520.);
    let area = ui
        .scroll_areas()
        .iter()
        .find(|a| a.key == "settings-notifications-scroll")
        .expect("settings scroll area");
    assert!(area.content_height > area.viewport.height);
    assert!(ui.node(ZONE).is_some());
    press(&mut ui, "settings-close");
    assert_eq!(ui.take_focus(), Some(SHORTCUT));
}

#[test]
fn settings_agent_notifications_line_up_their_loading_note_with_the_page() {
    let ui = open(&Arc::new(Host::default()), false);
    let note = ui.node(STATUS).unwrap();
    assert_eq!(note.control.name(), "Loading notification preferences…");
    let title = ui.node("settings-desktop-alerts").unwrap().bounds;
    assert!(
        (note.bounds.x - title.x).abs() <= 3.,
        "the note should start under the page's text: {:?} {title:?}",
        note.bounds
    );
}
