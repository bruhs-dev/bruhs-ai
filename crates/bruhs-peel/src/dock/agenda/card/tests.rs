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
