use super::*;
use bruhs_models::PersonObservation;
use peel::{App, Control, Input, Session};

#[derive(Default)]
struct Browser(State);

impl App for Browser {
    type Action = Action;

    fn view(&self) -> View<Action> {
        self.0.view(510., false, false, false)
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        if bounds.width < 1000. {
            self.0.view(bounds.width, false, false, false)
        } else {
            row([
                self.0.sidebar().width(220),
                self.0.view(bounds.width - 220., true, false, false),
            ])
        }
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        match action {
            Action::Dock(Event::Library(super::super::Edit::People(event))) => {
                self.0.update(event, cx)
            }
            Action::Dock(Event::Library(super::super::Edit::Loaded(Ok(data)))) => {
                self.0.load(data, cx)
            }
            _ => panic!("unexpected library action"),
        }
    }
}

fn load(ui: &mut Session<Browser>, people: Vec<PersonProfile>) {
    let content = Content::People(
        people.into_iter().map(Arc::new).collect(),
        Default::default(),
        Default::default(),
    );
    ui.dispatch(super::super::edit(super::super::Edit::Loaded(Ok(
        Arc::new(content),
    ))));
}

fn person(id: &str, name: &str, time: i64) -> PersonProfile {
    PersonProfile {
        id: id.into(),
        updated_at: time,
        ..PersonProfile::new(name)
    }
}

fn list(ui: &Session<Browser>) -> &Rows {
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!("expected people list")
    };
    rows
}

fn profile(ui: &Session<Browser>) -> &TextSnapshot {
    let Control::Document { text, .. } = &ui.node(PROFILE).unwrap().control else {
        panic!("expected profile text")
    };
    text
}

#[test]
fn people_search_opens_aliases_and_keeps_profile_and_rows_across_resizes() {
    let mut ui = Session::new(Browser::default(), 1160., 680.);
    let mut zoe = person("z", "Zoë", 1);
    zoe.aliases = vec!["François".into()];
    zoe.voice_embedding = Some(vec![0.123456]);
    zoe.observations = [("Earlier decision", 1), ("Latest decision", 2)]
        .into_iter()
        .map(|(text, created_at)| PersonObservation {
            text: text.into(),
            at_meeting_id: "not shown".into(),
            created_at,
            kind: ObservationKind::Decision,
        })
        .collect();
    load(&mut ui, vec![zoe, person("b", "Bee", 2)]);
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert!(ui.input(SEARCH, Input::Edit("  FRANÇO  ".into())));
    assert_eq!(list(&ui).items().len(), 1);
    let rows = list(&ui).clone();
    assert!(ui.input(SEARCH, Input::Activate));
    assert_eq!(ui.take_focus(), Some(BACK));
    let doc = profile(&ui).clone();
    let text = doc.text();
    assert!(text.contains("Zoë") && text.contains("François") && text.contains("voice enrolled"));
    assert!(!text.contains("0.123456") && !text.contains("not shown"));
    assert!(text.find("Latest decision").unwrap() < text.find("Earlier decision").unwrap());
    ui.resize(430., 570.);
    assert!(ui.node(LIST).is_none());
    assert!(profile(&ui).same_document(&doc));
    let back = ui.model().0.cancel().unwrap();
    ui.dispatch(back);
    assert_eq!(ui.take_focus(), Some(LIST));
    assert!(list(&ui).same_snapshot(&rows));
    ui.resize(1160., 680.);
    assert!(list(&ui).same_snapshot(&rows));
    let clear = ui.model().0.cancel().unwrap();
    ui.dispatch(clear);
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert_eq!(list(&ui).items().len(), 2);
}

#[test]
fn people_pages_are_ordered_clamped_and_reload_is_by_identity() {
    let mut ui = Session::new(Browser::default(), 1160., 680.);
    let mut people: Vec<_> = (0..26)
        .rev()
        .map(|i| person(&format!("id{i:02}"), &format!("Name{i:02}"), 3))
        .collect();
    people[0].updated_at = 4;
    load(&mut ui, people.clone());
    assert_eq!(list(&ui).items().len(), 25);
    assert_eq!(list(&ui).items()[0].label.as_ref(), "Name25");
    assert_eq!(list(&ui).items()[1].label.as_ref(), "Name00");
    let stale = list(&ui).items()[0].id;
    assert!(!ui.input("people-previous", Input::Activate));
    assert!(ui.input("people-next", Input::Activate));
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(
        ui.node("people-page").unwrap().control.name(),
        "Page 2 of 2"
    );
    assert!(!ui.input("people-next", Input::Activate));
    assert!(!ui.input(LIST, Input::Open(stale)));
    assert!(ui.input(LIST, Input::Activate));
    assert!(profile(&ui).text().contains("Name24"));
    let mut moved = people.remove(1);
    moved.display_name = "Updated".into();
    load(&mut ui, vec![moved]);
    assert!(profile(&ui).text().contains("Updated"));
    assert!(ui.node("people-next").is_none());
    load(&mut ui, vec![]);
    assert!(ui.node(PROFILE).is_none());
    assert_eq!(ui.node("people-empty").unwrap().control.name(), copy::EMPTY);
}

#[test]
fn people_filters_combine_with_unicode_search_and_clear_no_matches() {
    let mut ui = Session::new(Browser::default(), 480., 620.);
    let mut first = person("a", "Zoë", 1);
    first.tracked = false;
    first.voice_embedding = Some(vec![]);
    load(&mut ui, vec![first, person("b", "B", 2)]);
    assert!(ui.input("people-all", Input::Down));
    assert_eq!(ui.take_focus(), Some("people-tracked"));
    assert!(ui.input("people-tracked", Input::Activate));
    assert_eq!(list(&ui).items()[0].label.as_ref(), "B");
    assert!(ui.input(SEARCH, Input::Edit("ZOË".into())));
    assert_eq!(
        ui.node("people-empty").unwrap().control.name(),
        copy::SEARCH_EMPTY
    );
    assert!(ui.input("people-voice", Input::Activate));
    assert_eq!(list(&ui).items()[0].label.as_ref(), "Zoë");
    assert!(ui.input("people-clear", Input::Activate));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert_eq!(list(&ui).items().len(), 1);
    assert!(ui.input("people-all", Input::Activate));
    assert_eq!(list(&ui).items().len(), 2);
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn people_and_knowledge_sidebar_rows_match_the_inbox_and_titles_are_centered() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    std::fs::write(&path, r#"{"threads":[]}"#).unwrap();
    for (app, keys) in [
        (
            6,
            vec![
                "people-all",
                "people-tracked",
                "people-not-tracked",
                "people-voice",
            ],
        ),
        (
            5,
            vec![
                "knowledge-all",
                "knowledge-documents",
                "knowledge-sources",
                "knowledge-folder",
            ],
        ),
    ] {
        let mut model = crate::Sidebar::fixture();
        model.dock.library.source = Some(path.clone());
        model.dock.library.writable = true;
        let mut ui = Session::new(model, 1280., 820.);
        ui.take_requests();
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(app)));
        let job = ui.take_requests().pop().unwrap();
        assert!(ui.complete(job.run().unwrap()));
        let rows: Vec<_> = keys.iter().map(|k| ui.node(k).unwrap().bounds).collect();
        assert!(
            rows.iter().all(|r| (r.x, r.height) == (8., 30.)),
            "sidebar rows: {rows:?}"
        );
        assert!(rows.windows(2).all(|r| r[1].y - r[0].y == 34.));
        crate::appearance::tests::check_page_title(&ui.node("library-title").unwrap().control);
        let title = ui.node("library-title").unwrap().bounds;
        let chat = ui.node("library-chat").unwrap().bounds;
        assert!(title.height <= 20., "title fills the bar: {title:?}");
        assert_eq!(title.y * 2. + title.height, chat.y * 2. + chat.height);
    }
}
