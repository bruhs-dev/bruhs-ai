use super::*;
use crate::panel::{Backend, Page as PanelPage, Read, Snapshot};
use peel::{Input, Session};
use std::{future::Future, pin::Pin, sync::Mutex};

#[derive(Default)]
struct Links(Mutex<Vec<String>>);

impl Backend for Links {
    fn read(&self, _: &str, _: Read) -> Result<PanelPage, String> {
        unreachable!()
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        unreachable!()
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn open_preview(&self, url: &str) -> Result<(), String> {
        self.0
            .lock()
            .expect("fixture link log")
            .push(url.to_owned());
        Err("fixture unavailable".into())
    }
}

fn invitation(link: &str) -> (Session<Sidebar>, Arc<Links>) {
    let mut model = Sidebar::fixture();
    let links = Arc::new(Links::default());
    model.panel.service = Some(links.clone());
    let date = Date::new(2026, 5, 12).expect("fixture date");
    let a = &mut model.dock.agenda;
    a.anchor = date;
    let start = instant(cal::at_hour(date, 10));
    a.test_now = EpochMs::new(start).ok();
    a.load_provider(vec![serde_json::from_value(serde_json::json!({
        "id":"test","title":"Site visit","source":"google","start_at_ms":start,
        "end_at_ms":start+3600000,"created_at":1,"updated_at":1,"all_day":false,
        "html_link":link,"notes":"One\nTwo\nThree\nFour\nFive"
    }))
    .expect("fixture invitation")]);
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-week", Input::Activate));
    assert!(ui.input("block-0-0", Input::Activate));
    (ui, links)
}

#[test]
fn agenda_card_provider_web_link_requires_an_explicit_current_activation() {
    for url in [
        "javascript:void(0)",
        "file:///path",
        "mailto:test@example.test",
        "https://owner@fixture.test/",
    ] {
        let (mut ui, links) = invitation(url);
        assert!(ui.node("calendar-card-provider-link").is_none());
        assert!(ui
            .take_requests()
            .iter()
            .all(|request| request.key() != Some(LINK)));
        assert!(links.0.lock().unwrap().is_empty());
    }
    let url = "https://calendar.example.test/review";
    let (mut ui, links) = invitation(url);
    assert_eq!(
        ui.node("calendar-card-notes").unwrap().control.name(),
        "One\nTwo\nThree\nFour"
    );
    let details = ui.node("calendar-card-details").unwrap().bounds;
    let link = ui.node("calendar-card-provider-link").unwrap().bounds;
    assert!(link.y >= details.y + details.height);
    assert!(link.width >= f64::from(style::small_width("Open in Google Calendar")));
    let owner = ui.model().dock.agenda.editor_id;
    ui.dispatch(edit(Edit::Cancel));
    assert!(ui.input("block-0-0", Input::Activate));
    ui.dispatch(edit(Edit::Card(owner, Command::Visit)));
    assert!(ui
        .take_requests()
        .iter()
        .all(|request| request.key() != Some(LINK)));
    assert!(ui.input("calendar-card-provider-link", Input::Activate));
    assert!(!ui.input("calendar-card-provider-link", Input::Activate));
    let mut requests = ui
        .take_requests()
        .into_iter()
        .filter(|r| r.key() == Some(LINK));
    let request = requests.next().expect("one explicit link request");
    assert!(requests.next().is_none());
    assert!(links.0.lock().unwrap().is_empty());
    assert!(ui.complete(request.run().unwrap()));
    assert_eq!(*links.0.lock().unwrap(), [url]);
    assert!(ui.node("calendar-card-error").is_some());
}

#[test]
fn agenda_card_guard_rejects_changed_event_with_same_id_and_deletes_only_on_confirmation() {
    let mut model = Sidebar::fixture();
    let a = &mut model.dock.agenda;
    let start = cal::at_hour(a.anchor, 10);
    a.test_now = EpochMs::new(instant(start)).ok();
    let mut form = EventForm::at(start);
    form.event.title = "Review".into();
    a.events = Arc::new(vec![form.prepare().unwrap().0]);
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-day", Input::Activate));
    assert!(ui.input("block-0-0", Input::Activate));
    assert!(ui.input("calendar-card-delete", Input::Activate));
    let active = &ui.model().dock.agenda;
    let Some(Form::Event(f)) = &active.form else {
        panic!("missing confirmation")
    };
    let card = f.preview().unwrap();
    assert!(card.current(active));
    let mut changed = Agenda {
        events: active.events.clone(),
        ..Default::default()
    };
    Arc::make_mut(&mut changed.events)[0].title = "Replacement".into();
    assert!(!card.current(&changed));
    assert!(ui.input("agenda-confirm", Input::Activate));
    assert!(ui.model().dock.agenda.events.is_empty());
}

#[test]
fn agenda_editor_opens_only_the_selected_current_provider_link() {
    for url in ["file:///fixture", "https://owner@example.test/path"] {
        let (mut ui, links) = invitation(url);
        assert!(ui.input("calendar-card-details", Input::Activate));
        assert!(ui.node("event-provider-link").is_none());
        assert!(links.0.lock().unwrap().is_empty());
    }
    let url = "https://calendar.example.test/meeting";
    let (mut ui, links) = invitation(url);
    assert!(ui.input("calendar-card-details", Input::Activate));
    let owner = ui.model().dock.agenda.editor_id;
    ui.node("event-provider-link")
        .expect("The read-only event editor lost Open in Google Calendar");
    for key in ["agenda-title", "event-start", "event-end"] {
        assert!(ui.node(key).is_some());
        assert!(!ui.input(key, Input::Edit("Do not save".into())));
    }
    assert!(!ui.input("event-color-select", Input::Activate));
    assert!(!ui.input("event-all-day", Input::Activate));
    for key in [
        "agenda-save",
        "agenda-delete",
        "event-open-task",
        "event-record-meeting",
    ] {
        assert!(ui.node(key).is_none());
    }
    assert!(ui.dismiss_dialog());
    assert!(ui.input("calendar-grid-events", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    ui.dispatch(edit(Edit::Card(owner, Command::Visit)));
    assert!(ui.take_requests().iter().all(|r| r.key() != Some(LINK)));
    assert!(ui.input("event-provider-link", Input::Activate));
    assert!(!ui.input("event-provider-link", Input::Activate));
    let mut jobs = ui
        .take_requests()
        .into_iter()
        .filter(|r| r.key() == Some(LINK));
    let request = jobs.next().expect("one link request");
    assert!(jobs.next().is_none());
    assert!(links.0.lock().unwrap().is_empty());
    assert!(ui.complete(request.run().unwrap()));
    assert_eq!(*links.0.lock().unwrap(), [url]);
    assert!(ui.node("agenda-error").is_some());
    assert!(ui.input("event-provider-link", Input::Activate));
}

#[test]
fn agenda_editor_opens_one_linked_task_without_losing_event_edits() {
    let mut model = Sidebar::fixture();
    let date = Date::new(2026, 5, 12).unwrap();
    let a = &mut model.dock.agenda;
    a.anchor = date;
    let mut form = EventForm::at(cal::at_hour(date, 10));
    form.event.title = "Focus: deliveries".into();
    form.event.id = "deliver".into();
    a.events = Arc::new(vec![form.prepare().unwrap().0]);
    let task:Task=serde_json::from_value(serde_json::json!({"id":"linked","title":"Confirm pickup","priority":"medium","status":"todo","planning":{"time_block_event_ids":["deliver"]},"updated_at":1})).unwrap();
    model.dock.board.items = Arc::new(vec![Arc::new(task)]);
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-week", Input::Activate));
    assert!(ui.input("calendar-grid-events", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    ui.node("event-open-task")
        .expect("Full Calendar editor lost its linked task");
    assert!(ui.input("agenda-body", Input::Edit("Keep this".into())));
    assert!(!ui.input("event-open-task", Input::Activate));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.input("block-0-0", Input::Activate));
    assert!(ui.input("calendar-card-edit", Input::Activate));
    assert!(ui.input("event-open-task", Input::Activate));
    assert!(
        matches!(&ui.node("task-detail-title").unwrap().control,peel::Control::Field{value,..} if value=="Confirm pickup")
    );
    assert_eq!(
        ui.model().dock.agenda.events[0].notes.as_deref(),
        Some("Keep this")
    );
}

#[test]
fn agenda_editor_compact_color_list_restores_focus_and_keeps_notes_reachable() {
    let mut ui = Session::new(Sidebar::fixture(), 390., 340.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("May review".into())));
    assert!(ui.input("agenda-body", Input::Edit("Keep this".into())));
    ui.node("event-color-select")
        .expect("The narrow event editor did not offer a color menu");
    assert!(ui.input("event-color-select", Input::Activate));
    assert_eq!(ui.take_focus(), Some("event-color-options"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("event-color-select"));
    assert!(ui.input("event-color-select", Input::Activate));
    assert!(ui.input("event-color-options", Input::Open(1)));
    assert_eq!(ui.take_focus(), Some("event-color-select"));
    assert_eq!(
        ui.node("event-color-select")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Event color, Blueberry")
    );
    let dialog = ui.dialog_bounds().unwrap();
    let save = ui.node("agenda-save").unwrap().bounds;
    assert!(save.height >= 30. && save.y + save.height <= dialog.y + dialog.height);
    assert!(ui.input("agenda-save", Input::Activate));
    let event = &ui.model().dock.agenda.events[0];
    assert_eq!(event.color.as_deref(), Some("blueberry"));
    assert_eq!(event.notes.as_deref(), Some("Keep this"));
}

#[test]
fn agenda_date_picker_keeps_typed_time_until_a_day_or_time_is_chosen() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
    let value = |ui: &Session<Sidebar>, key| {
        let peel::Control::Field { value, .. } = &ui.node(key).expect("date field").control else {
            panic!("Expected a date field")
        };
        value.to_string()
    };
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Leap day visit".into())));
    assert!(ui.input("event-start", Input::Edit("2028-02-27T13:42".into())));
    assert!(ui.input("event-end", Input::Edit("2028-02-27T16:30".into())));
    assert!(
        ui.input("event-start-picker", Input::Activate),
        "The Calendar editor did not open a start date picker"
    );
    assert!(ui.node("day-29").is_some());
    assert!(ui.node("day-30").is_none());
    assert_eq!(value(&ui, "picker-hour"), "13");
    assert_eq!(value(&ui, "picker-minute"), "42");
    assert!(ui.input("next-month", Input::Activate));
    assert!(ui.node("day-31").is_some());
    assert_eq!(value(&ui, "event-start"), "2028-02-27T13:42");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("event-start-picker"));
    assert!(ui.input("event-start-picker", Input::Activate));
    assert!(ui.input("day-29", Input::Activate));
    assert_eq!(value(&ui, "event-start"), "2028-02-29T13:42");
    assert!(ui.input("picker-hour", Input::Edit("11".into())));
    assert!(ui.input("picker-minute", Input::Edit("7".into())));
    assert_eq!(value(&ui, "event-start"), "2028-02-29T11:07");
    assert!(ui.input("event-start-picker", Input::Activate));
    assert!(ui.node("picker-hour").is_none());
    assert_eq!(value(&ui, "event-end"), "2028-02-27T16:30");
    assert!(ui.input("event-end-picker", Input::Activate));
    assert!(ui.input("day-29", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("event-end-picker"));
    assert!(ui.input("agenda-save", Input::Activate));
    let saved = &ui.model().dock.agenda.events[0];
    assert_eq!(saved.title, "Leap day visit");
    let (start, end) = times(saved).unwrap();
    assert_eq!(cal::format_event_form_datetime(start), "2028-02-29T11:07");
    assert_eq!(cal::format_event_form_datetime(end), "2028-02-29T16:30");
}

#[test]
fn agenda_date_picker_rejects_provider_changes_and_normalizes_invalid_time() {
    let (mut ui, _) = invitation("https://calendar.example.test/visit");
    assert!(ui.input("calendar-card-details", Input::Activate));
    assert!(!ui.input("event-start-picker", Input::Activate));
    assert!(!ui.input("event-end-picker", Input::Activate));
    assert!(ui.node("picker-hour").is_none());
    assert!(ui.dismiss_dialog());
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("event-end", Input::Edit("2026-05-01T11:47".into())));
    assert!(
        ui.input("event-end-picker", Input::Activate),
        "The Calendar editor did not open an end date picker"
    );
    assert!(ui.input("picker-hour", Input::Edit("26".into())));
    assert!(ui.input("picker-minute", Input::Edit("60".into())));
    assert!(
        matches!(&ui.node("event-end").unwrap().control,peel::Control::Field { value, .. } if value=="2026-05-01T23:59")
    );
    assert!(ui.input("picker-hour", Input::Edit(String::new())));
    assert!(ui.input("picker-minute", Input::Edit("n/a".into())));
    assert!(
        matches!(&ui.node("event-end").unwrap().control,peel::Control::Field { value, .. } if value=="2026-05-01T09:00")
    );
    assert!(ui.dismiss_dialog());
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.model().dock.agenda.events.is_empty());
}

#[test]
fn agenda_date_picker_reselecting_the_same_day_keeps_exact_saved_instants() {
    let mut model = Sidebar::fixture();
    let date = Date::new(2026, 11, 1).unwrap();
    let start = instant(cal::at_hour(date, 10)) + 41_813;
    let end = start + 3_600_123;
    model.dock.agenda.anchor = date;
    model.dock.agenda.events = Arc::new(vec![Appointment {
        id: "shifted".into(),
        title: "Planting review".into(),
        start_at: "2026-10-31T16:00:00".into(),
        end_at: "2026-10-31T17:00:00".into(),
        start_at_ms: Some(start),
        end_at_ms: Some(end),
        ..Default::default()
    }]);
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-day", Input::Activate));
    assert!(ui.input("calendar-grid-events", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(
        ui.input("event-start-picker", Input::Activate),
        "Saved instants did not have a local date picker"
    );
    assert_eq!(
        ui.node("day-1").unwrap().control.accessibility_label(),
        Some("2026-11-01, selected")
    );
    assert!(ui.input("day-1", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.input("agenda-body", Input::Edit("Reassigned".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    let event = &ui.model().dock.agenda.events[0];
    assert_eq!(event.notes.as_deref(), Some("Reassigned"));
    assert_eq!(
        (event.start_at_ms, event.end_at_ms),
        (Some(start), Some(end))
    );
}
