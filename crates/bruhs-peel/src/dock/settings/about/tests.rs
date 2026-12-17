use super::*;
use peel::{App, Input, Session};

const VERSION: &str = "1.2.3+test";
struct Probe {
    phone: bool,
    actions: Vec<Edit>,
}

impl App for Probe {
    type Action = Action;

    fn view(&self) -> View<Action> {
        view(VERSION, self.phone, false, 540.)
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        view(VERSION, self.phone, bounds.width < 400., bounds.height)
    }

    fn update(&mut self, action: Action, _: &mut Context<Action>) {
        let Action::Dock(Event::Preferences(change)) = action else {
            panic!("unexpected action")
        };
        self.actions.push(change);
    }
}

fn page(phone: bool, width: f64, height: f64) -> Session<Probe> {
    Session::new(
        Probe {
            phone,
            actions: vec![],
        },
        width,
        height,
    )
}

#[test]
fn about_rows_navigate_without_opening_until_activated() {
    let mut ui = page(true, 650., 540.);
    assert!(ui
        .node("about-version")
        .unwrap()
        .control
        .name()
        .contains(VERSION));
    assert!(ui.input("about-open-mobile", Input::Down));
    assert_eq!(ui.take_focus(), Some("about-report-bug"));
    assert!(ui.input("about-report-bug", Input::End));
    assert_eq!(ui.take_focus(), Some("desktop-settings-about-design-link"));
    assert!(ui.model().actions.is_empty());
    assert!(ui.input("about-open-mobile", Input::Activate));
    assert!(ui.input("about-open-licenses", Input::Activate));
    assert!(matches!(
        ui.model().actions.as_slice(),
        [Edit::Section(SHARING), Edit::OpenLicenses]
    ));
}

#[test]
fn about_links_send_only_the_expected_destinations_for_each_layout() {
    let destinations = [
        (
            "about-report-bug",
            format!(
                "https://report.bruhs.dev/bruhs-ai?version=1.2.3%2Btest&platform={}",
                std::env::consts::OS
            ),
        ),
        ("about-open-privacy", "https://bruhs.ai/privacy".to_string()),
        (
            "desktop-settings-github-repo",
            format!("https://github.com/{}", bruhs_models::updates::RELEASE_REPO),
        ),
        (
            "desktop-settings-about-design-link",
            "https://design.bruhs.dev".to_string(),
        ),
    ];
    for (width, height) in [(620., 540.), (224., 500.), (224., 172.)] {
        let mut ui = page(false, width, height);
        assert!(ui.node("about-open-mobile").is_none());
        assert!(ui.node("about-open-licenses").unwrap().bounds.height >= 30.);
        for (i, (key, _)) in destinations.iter().enumerate() {
            if i > 0 && height < 200. {
                assert!(ui.input("about-links", Input::Open(u64::try_from(i).unwrap())));
            } else {
                assert!(ui.input(key, Input::Activate));
            }
        }
        let actual: Vec<_> = ui
            .model()
            .actions
            .iter()
            .map(|action| match action {
                Edit::Web(url) => url.as_str(),
                _ => panic!("expected a web action"),
            })
            .collect();
        assert_eq!(actual, destinations.each_ref().map(|(_, url)| url.as_str()));
    }
}

#[test]
fn short_about_keeps_phone_and_license_actions_above_the_scrolling_links() {
    let mut ui = page(true, 220., 182.);
    let list = ui.node("about-links").unwrap().bounds;
    assert!(list.height >= 36. && list.y + list.height <= 182.01);
    assert!(ui.input("about-links", Input::Down));
    assert!(ui.model().actions.is_empty());
    assert!(ui.input("about-links", Input::Activate));
    assert!(ui.input("about-open-mobile", Input::Activate));
    assert!(ui.input("about-open-licenses", Input::Activate));
    let source = format!("https://github.com/{RELEASE_REPO}");
    assert!(matches!(
        ui.model().actions.as_slice(),
        [Edit::Web(url), Edit::Section(SHARING), Edit::OpenLicenses] if url == &source
    ));
}
