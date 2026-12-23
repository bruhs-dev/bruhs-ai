use super::*;
use crate::alerts::{Mode, Preferences};
use peel::Alert;

fn alerting(prefs: Preferences) -> (Session<Sidebar>, Log) {
    let (mut model, log) = test_model(None);
    model.set_alert_preferences(prefs);
    (Session::new(model, 1280., 740.), log)
}

fn finish(ui: &mut Session<Sidebar>, log: &Log, turn: usize, event: Event) {
    log.borrow()[turn].borrow_mut().send(event);
    ui.poll_local(|| {});
}

fn approval(id: &str) -> Event {
    Event::Permission(Permission::new(
        id.into(),
        "Read",
        &serde_json::json!({"file_path": "a.txt"}),
        |_| std::future::ready(true),
    ))
}

fn notice(ui: &Session<Sidebar>) -> Option<String> {
    let node = ui.node(crate::alerts::NOTICE)?;
    Some(node.control.name().to_owned())
}

#[test]
fn alerts_stay_quiet_with_the_desktop_defaults() {
    let (mut ui, log) = alerting(Preferences::default());
    send(&mut ui, "first");
    assert!(ui.input("new", Input::Activate));
    finish(&mut ui, &log, 0, Event::Done);
    assert!(ui.take_alerts().is_empty());
    assert!(ui.take_announcements().is_empty());
    assert!(notice(&ui).is_none());
}

#[test]
fn an_active_window_shows_other_threads_in_app_and_plays_the_sound() {
    let (mut ui, log) = alerting(Preferences {
        mode: Mode::Sound,
        in_app: true,
    });
    send(&mut ui, "first");
    let first = ui.model().current.clone();
    finish(&mut ui, &log, 0, approval("read"));
    let sound = Alert {
        sound: true,
        ..Alert::default()
    };
    assert_eq!(ui.take_alerts(), std::slice::from_ref(&sound));
    assert!(
        notice(&ui).is_none(),
        "the thread being read gets no in-app notice"
    );
    assert!(ui.input("new", Input::Activate));
    finish(&mut ui, &log, 0, Event::Done);
    assert_eq!(ui.take_alerts(), [sound]);
    let message = notice(&ui).expect("in-app notice");
    assert!(message.starts_with("Thread completed: "), "{message}");
    assert_eq!(ui.take_announcements(), [message]);
    assert!(ui.input(crate::alerts::OPEN, Input::Activate));
    assert_eq!(ui.model().current, first);
    assert!(notice(&ui).is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn opening_the_thread_clears_its_notice_and_dismiss_keeps_the_page() {
    let (mut ui, log) = alerting(Preferences {
        mode: Mode::Off,
        in_app: true,
    });
    send(&mut ui, "first");
    let first = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("new", Input::Activate));
    let second = ui.model().current.clone();
    finish(&mut ui, &log, 0, Event::Failed("boom".into()));
    assert!(ui.take_alerts().is_empty());
    assert!(notice(&ui).is_some_and(|m| m.starts_with("Thread failed: ")));
    assert!(ui.input(crate::alerts::DISMISS, Input::Activate));
    assert!(notice(&ui).is_none());
    assert_eq!(ui.model().current, second);
    send(&mut ui, "second");
    ui.dispatch(Action::Open(first));
    finish(&mut ui, &log, 1, approval("second"));
    assert!(notice(&ui).is_some_and(|m| m.starts_with("Approval needed: ")));
    let key = ui.model().threads[&second].key;
    ui.dispatch(Action::Open(key));
    assert!(notice(&ui).is_none());
}

#[test]
fn an_inactive_window_posts_banners_with_the_chosen_sound_once_per_request() {
    let (mut ui, log) = alerting(Preferences {
        mode: Mode::NotificationsAndSound,
        in_app: true,
    });
    send(&mut ui, "first");
    let id = ui.model().current.clone();
    let title = ui.model().threads[&id].title.clone();
    ui.set_active(false);
    finish(&mut ui, &log, 0, approval("read"));
    finish(&mut ui, &log, 0, approval("read"));
    finish(&mut ui, &log, 0, Event::Failed("boom".into()));
    let banner = |reason: &str| Alert {
        title: reason.into(),
        body: title.clone(),
        banner: true,
        sound: true,
        target: Some(id.clone()),
    };
    assert_eq!(
        ui.take_alerts(),
        [banner("Approval needed"), banner("Thread failed")]
    );
    assert!(ui.take_announcements().is_empty());
    assert!(notice(&ui).is_none());
}

#[test]
fn questions_ask_for_input_and_notifications_only_skip_the_sound() {
    let (mut ui, log) = alerting(Preferences {
        mode: Mode::Notifications,
        in_app: false,
    });
    send(&mut ui, "first");
    ui.set_active(false);
    let question = Permission::question(
        "ask".into(),
        serde_json::json!({"questions":[{"question":"What?","options":[{"label":"A"}]}]}),
        |_| std::future::ready(true),
    )
    .unwrap();
    finish(&mut ui, &log, 0, Event::Permission(question));
    let alerts = ui.take_alerts();
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].title, "Input needed");
    assert!(alerts[0].banner && !alerts[0].sound);
    ui.set_active(true);
    finish(&mut ui, &log, 0, Event::Done);
    assert!(
        ui.take_alerts().is_empty(),
        "no sound in Notifications mode"
    );
}

#[test]
fn clicking_a_banner_opens_its_thread_and_closes_settings() {
    let (mut ui, log) = alerting(Preferences {
        mode: Mode::Notifications,
        in_app: true,
    });
    send(&mut ui, "first");
    let first = ui.model().current.clone();
    assert!(ui.input("new", Input::Activate));
    let second = ui.model().current.clone();
    assert_ne!(first, second);
    assert!(ui.input("settings", Input::Activate));
    ui.set_active(false);
    finish(&mut ui, &log, 0, Event::Done);
    let alerts = ui.take_alerts();
    assert_eq!(alerts.len(), 1);
    let target = alerts[0]
        .target
        .clone()
        .expect("the banner names its thread");
    assert_eq!(target, first);
    assert!(!ui.activate_alert("missing-thread"));
    assert_eq!(ui.model().current, second);
    assert!(
        ui.model().dock.open(),
        "an unknown target leaves settings open"
    );
    ui.set_active(true);
    assert!(ui.activate_alert(&target));
    assert_eq!(ui.model().current, first);
    assert!(!ui.model().dock.open());
    assert!(ui.node("settings-close").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(notice(&ui).is_none());
}

#[test]
fn stale_in_app_notification_clicks_cannot_open_or_dismiss_the_replacement_thread() {
    let (mut ui, log) = alerting(Preferences {
        mode: Mode::Off,
        in_app: true,
    });
    send(&mut ui, "first");
    assert!(ui.input("new", Input::Activate));
    send(&mut ui, "second");
    let target = ui.model().current.clone();
    assert!(ui.input("new", Input::Activate));
    let reading = ui.model().current.clone();
    finish(&mut ui, &log, 0, Event::Done);
    let click = |key| {
        let peel::Control::Button { action, .. } = &ui.node(key).expect("notice action").control
        else {
            panic!("expected button")
        };
        action.clone()
    };
    let open = click(crate::alerts::OPEN);
    let dismiss = click(crate::alerts::DISMISS);
    finish(&mut ui, &log, 1, Event::Done);
    let replacement = notice(&ui).expect("replacement notice");
    ui.dispatch(open);
    ui.dispatch(dismiss);
    assert!(
        ui.model().current == reading && notice(&ui) == Some(replacement),
        "A delayed click acted on a different thread notification"
    );
    assert!(ui.input(crate::alerts::OPEN, Input::Activate));
    assert_eq!(ui.model().current, target);
    assert!(ui.take_alerts().is_empty());
}
