use super::*;
use peel::{Control, Input, Session, Shortcut};

fn open(width: f64) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.about = Some(About {
        version: "1.2.3",
        load: || {
            Ok(vec![Component {
                name: "Apricot".into(),
                version: Some("2.1".into()),
                bundle: "Tests".into(),
                license: "MIT".into(),
                source: Some("https://example.invalid/apricot".into()),
                texts: vec!["Exact notice".into()],
            }])
        },
        open: Arc::new(|url| {
            assert_eq!(url, "https://example.invalid/apricot");
            false
        }),
    });
    let mut ui = Session::new(model, width, 640.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    ui
}

fn press(ui: &mut Session<Sidebar>, key: &str) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

fn finish(ui: &mut Session<Sidebar>) {
    let mut jobs = ui
        .take_requests()
        .into_iter()
        .filter(|job| job.delay().is_none());
    let result = jobs.next().expect("expected request").run().unwrap();
    assert!(jobs.next().is_none());
    assert!(ui.complete(result));
}

#[test]
fn settings_license_search_and_escape_restore_the_correct_control() {
    for width in [390., 1150.] {
        let mut ui = open(width);
        assert!(ui.shortcut(
            Shortcut::character('f', false, false),
            Some("width-comfortable")
        ));
        assert!(ui.input(SEARCH, Input::Edit("licenses".into())));
        assert_eq!(ui.node(RESULTS).unwrap().selected, Some(LICENSES));
        assert!(ui.input(RESULTS, Input::Open(LICENSES)));
        assert_eq!(ui.take_focus(), Some("licenses-about"));
        assert!(ui.node("licenses-loading").is_some());
        finish(&mut ui);
        assert_eq!(ui.take_focus(), Some("licenses-search"));
        assert!(ui.input("licenses-search", Input::Edit("MIT apri".into())));
        assert!(ui.input("licenses-list", Input::Open(0)));
        assert_eq!(ui.take_focus(), Some("licenses-notice"));
        ui.resize(390., 520.);
        let Control::Document { text, .. } = &ui.node("licenses-notice").unwrap().control else {
            panic!("missing notice")
        };
        assert_eq!(text.text(), "Exact notice");
        press(&mut ui, "licenses-source");
        finish(&mut ui);
        assert!(ui.node("settings-web-error").is_some());
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("licenses-list"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("licenses-search"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("about-open-licenses"));
        assert!(ui
            .node("about-version")
            .unwrap()
            .control
            .name()
            .contains("1.2.3"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("draft"));
    }
}

#[test]
fn about_loading_cannot_steal_focus_after_leaving() {
    let mut ui = open(1150.);
    press(&mut ui, "settings-about");
    press(&mut ui, "about-open-licenses");
    let job = ui
        .take_requests()
        .into_iter()
        .find(|job| job.delay().is_none())
        .unwrap();
    press(&mut ui, "settings-appearance");
    assert_eq!(ui.take_focus(), Some("settings-appearance"));
    if let Some(result) = job.run() {
        assert!(!ui.complete(result));
    }
    assert!(ui.node("licenses-search").is_none());
    assert!(ui.node("width-comfortable").is_some());
    assert_eq!(ui.take_focus(), None);
}

#[test]
fn license_load_leaves_settings_search_in_progress() {
    let mut ui = open(1150.);
    press(&mut ui, "settings-about");
    press(&mut ui, "about-open-licenses");
    assert!(ui.shortcut(
        Shortcut::character('f', false, false),
        Some("licenses-about")
    ));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert!(ui.input(SEARCH, Input::Edit("appearance".into())));
    finish(&mut ui);
    assert!(matches!(ui.take_focus(), None | Some(SEARCH)));
    let Control::Field { value, .. } = &ui.node(SEARCH).unwrap().control else {
        panic!("missing settings search")
    };
    assert_eq!(value, "appearance");
    assert!(ui.node(RESULTS).is_some());
}
