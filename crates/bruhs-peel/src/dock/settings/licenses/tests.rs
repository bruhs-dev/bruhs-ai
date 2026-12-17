use super::*;
use peel::{App, Control, Input, Session};

#[derive(Default)]
struct Page {
    browser: Browser,
    load: Option<Result<Vec<Component>, String>>,
    source: Option<String>,
    left: bool,
}

impl App for Page {
    type Action = Action;

    fn start(&mut self, cx: &mut Context<Action>) {
        if let Some(load) = self.load.take() {
            self.browser.loaded(load, true, cx);
        }
    }

    fn view(&self) -> View<Action> {
        self.browser.view(false)
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.browser.view(bounds.width < 400.)
    }

    fn cancel(&self, _: Key) -> Option<Action> {
        Some(edit(Edit::AboutBack))
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let Action::Dock(Event::Preferences(change)) = action else {
            panic!("unrelated action")
        };
        match change {
            Edit::Licenses(event) => self.browser.update(event, cx),
            Edit::RetryLicenses => self.browser.loaded(Ok(components()), true, cx),
            Edit::AboutBack => self.left = !self.browser.escape(cx),
            Edit::Web(url) => self.source = Some(url),
            _ => panic!("unrelated settings action"),
        }
    }
}

fn components() -> Vec<Component> {
    vec![
        Component {
            name: "Café".into(),
            version: Some("1.9".into()),
            license: "BSD-2-Clause".into(),
            bundle: "Editor".into(),
            source: None,
            texts: vec!["Text one".into()],
        },
        Component {
            name: "Café".into(),
            version: None,
            license: "MIT / Apache".into(),
            bundle: "Phone".into(),
            source: Some("https://example.invalid/".into()),
            texts: vec!["  © Author\r\nLine two 🦀\n".into(), "\tSecond\n\n".into()],
        },
    ]
}

fn browser(result: Result<Vec<Component>, String>) -> Session<Page> {
    Session::new(
        Page {
            load: Some(result),
            ..Default::default()
        },
        600.,
        520.,
    )
}

fn rows(ui: &Session<Page>) -> &Rows {
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!("expected results")
    };
    rows
}

fn notice(ui: &Session<Page>) -> &TextSnapshot {
    let Control::Document { text, actions, .. } = &ui.node(NOTICE).unwrap().control else {
        panic!("expected selectable notice")
    };
    assert!(actions.is_empty());
    text
}

#[test]
fn words_match_across_metadata_only_and_hidden_rows_cannot_open() {
    let mut ui = browser(Ok(components()));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    let other = rows(&ui).items()[1].id;
    assert!(ui.input(SEARCH, Input::Edit("  1.9  bSd\tCAFÉ eDiTor ".into())));
    assert_eq!(rows(&ui).items().len(), 1);
    ui.dispatch(change(Change::Open(other)));
    assert!(ui.node(NOTICE).is_none());
    assert!(ui.input(SEARCH, Input::Activate));
    assert_eq!(notice(&ui).text(), "Text one");
    assert!(ui.node("licenses-source").is_none());
    assert!(ui.input("licenses-back", Input::Activate));
    for text in ["mit 1.9", "Author", "example.invalid"] {
        assert!(ui.input(SEARCH, Input::Edit(text.into())));
        assert!(ui.node("licenses-empty").is_some());
        assert!(ui.node(LIST).is_none());
    }
    assert!(ui.input("licenses-clear", Input::Activate));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert_eq!(rows(&ui).items().len(), 2);
}

#[test]
fn keyboard_reading_preserves_text_and_return_restores_the_same_filtered_row() {
    let mut ui = browser(Ok(components()));
    assert!(ui.input(SEARCH, Input::Edit("café".into())));
    let initial = rows(&ui).clone();
    let selected = initial.items()[1].id;
    assert!(ui.input(SEARCH, Input::Down));
    assert!(ui.input(SEARCH, Input::Activate));
    assert_eq!(ui.take_focus(), Some(NOTICE));
    let text = notice(&ui).clone();
    assert_eq!(text.text(), "  © Author\r\nLine two 🦀\n\n\n\tSecond\n\n");
    assert!(text.starts_at_top());
    ui.resize(196., 190.);
    assert!(notice(&ui).same_document(&text));
    assert!(ui.node(NOTICE).unwrap().bounds.height >= 64.);
    assert!(ui.node("licenses-source").unwrap().bounds.width >= 70.);
    assert!(ui.model().source.is_none());
    assert!(ui.input("licenses-source", Input::Activate));
    assert_eq!(
        ui.model().source.as_deref(),
        Some("https://example.invalid/")
    );
    assert!(ui.input(NOTICE, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(ui.node(LIST).unwrap().selected, Some(selected));
    assert!(rows(&ui).same_snapshot(&initial));
    assert!(ui.input(LIST, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert!(!ui.model().left);
    assert!(ui.input(SEARCH, Input::Cancel));
    assert!(ui.model().left);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn loading_failure_retry_and_empty_catalog_are_distinct() {
    let pending = Session::new(Page::default(), 260., 220.);
    assert!(pending.node("licenses-loading").is_some());
    assert!(pending.node("licenses-about").is_some());
    let mut ui = browser(Err("Catalog missing".into()));
    assert!(ui.node("licenses-error").is_some());
    assert_eq!(ui.take_focus(), Some("licenses-retry"));
    assert!(ui.input("licenses-retry", Input::Activate));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert!(ui.node("licenses-error").is_none());
    assert_eq!(rows(&ui).items().len(), 2);
    let mut empty = browser(Ok(vec![]));
    assert!(empty.node("licenses-empty").is_some());
    assert!(empty.node("licenses-retry").is_none());
    assert!(empty.input("licenses-about", Input::Activate));
    assert!(empty.model().left);
}
