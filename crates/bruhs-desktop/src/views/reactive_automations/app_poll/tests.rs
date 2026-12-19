use super::{ask_before_kind, starts_when_options, Editor, ReactiveAutomations};
use crate::theme;
use bruhs_models::apps::{
    AppAccount, AppQuery, AppsListing, PollWatch, APP_POLL_ACCOUNT_GONE, FROM_NEWER_SOURCE,
    REPO_SHAPE, STARTS_WHEN_APP,
};
use bruhs_models::crew::{APPS_PROTOCOL, VAULT_PROTOCOL};
use bruhs_models::reactive::{
    AutomationSetup, BusyPolicy, EventSource, ReactiveAgent, ReactiveSnapshot, SourceKind,
    Subscription,
};
use bruhs_models::secrets::SavedCredentialState;
use bruhs_models::vault::CredentialScope;
use gpui::{AppContext as _, Entity, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn listing() -> AppsListing {
    AppsListing {
        accounts: vec![AppAccount {
            id: "v1-g".into(),
            app: "github".into(),
            name: "GitHub octo".into(),
            account: "octo".into(),
            scope: CredentialScope::Global,
            state: SavedCredentialState::Saved,
            attention: None,
        }],
        protocol: APPS_PROTOCOL,
        ..AppsListing::default()
    }
}

fn agent() -> ReactiveAgent {
    ReactiveAgent {
        id: "a".into(),
        name: "Ada".into(),
        instructions: "Triage.".into(),
        memory: String::new(),
        model: "claude-sonnet-4-6".into(),
        project_path: "/tmp".into(),
        enabled: true,
    }
}

/// A complete routine around `source`, as a saved one would be.
fn setup_with(source: EventSource) -> AutomationSetup {
    AutomationSetup {
        agent: agent(),
        subscription: Subscription {
            id: "sub".into(),
            source_id: source.id.clone(),
            agent_id: "a".into(),
            instructions: "Look.".into(),
            enabled: true,
            auto_run: true,
            debounce_ms: 0,
            throttle_ms: 0,
            on_busy: BusyPolicy::Queue,
            webhook_filters: Vec::new(),
            webhook_prompt: None,
            webhook_security: Default::default(),
            webhook_dedupe: Default::default(),
            task_title: None,
            task_conversation: Default::default(),
            task_checkout: Default::default(),
        },
        source,
    }
}

fn open(
    cx: &mut gpui::TestAppContext,
    protocol: u32,
) -> (Entity<ReactiveAutomations>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(2400.0)));
    let panel = holder.borrow().clone().unwrap();
    panel.update(cx, |panel, cx| {
        panel.loaded = true;
        panel.set_snapshot(
            ReactiveSnapshot {
                agents: vec![agent()],
                protocol,
                ..ReactiveSnapshot::default()
            },
            cx,
        );
    });
    (panel, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

fn type_poll(
    panel: &Entity<ReactiveAutomations>,
    cx: &mut VisualTestContext,
    repo: &str,
    minutes: &str,
) {
    panel.update_in(cx, |panel, window, cx| {
        let Some(Editor::Automation(editor)) = &mut panel.editor else {
            panic!("automation editor");
        };
        let (repo_input, minutes_input) = editor.poll_mut().inputs_for_test();
        repo_input.update(cx, |input, cx| input.set_value(repo, window, cx));
        minutes_input.update(cx, |input, cx| input.set_value(minutes, window, cx));
    });
}

/// The editor's form as it stands, and the source it reviewed.
fn reviewed(
    panel: &Entity<ReactiveAutomations>,
    cx: &mut VisualTestContext,
) -> (
    bruhs_models::apps::AppPollForm,
    Option<AutomationSetup>,
    Option<String>,
) {
    panel.update(cx, |panel, cx| {
        let error = panel.error.clone();
        let Some(Editor::Automation(editor)) = &mut panel.editor else {
            panic!("automation editor");
        };
        (editor.poll_mut().form(cx), editor.review().cloned(), error)
    })
}

/// D20: New GitHub issues, an account, `o/r` and 5 minutes build one
/// App source; opening it again shows the same fields; a malformed
/// repository is refused before anything is sent.
#[gpui::test]
fn the_app_source_round_trips_its_form(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, APPS_PROTOCOL);
    // A routine on Ada's page: her agent goes as saved.
    panel.update_in(cx, |panel, window, cx| {
        panel.open_routine(None, "a", window, cx)
    });
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.poll_apps_requests_for_test()),
        vec!["GET /api/apps".to_string()]
    );
    panel.update(cx, |panel, cx| {
        panel.answer_poll_apps_for_test(Ok(listing()), cx)
    });
    let app_kind: &'static str = Box::leak(format!("reactive-{STARTS_WHEN_APP}").into());
    click(cx, app_kind);
    for selector in [
        "desktop-app-poll-watch",
        "desktop-app-poll-account",
        "desktop-app-poll-repo",
        "desktop-app-poll-minutes",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    assert!(cx.debug_bounds("desktop-app-poll-off").is_none());
    click(cx, "desktop-app-poll-watch-github_pulls");
    click(cx, "desktop-app-poll-watch-github_issues");
    click(cx, "desktop-app-poll-account-v1-g");
    type_poll(&panel, cx, "o/r", "5");
    click(cx, "reactive-Review automation");
    let (form, review, error) = reviewed(&panel, cx);
    assert_eq!(error, None);
    assert_eq!(
        (form.watch, form.account.as_str()),
        (PollWatch::GithubIssues, "v1-g")
    );
    let app = SourceKind::AppPoll {
        app: "github".into(),
        account: "v1-g".into(),
        query: AppQuery::GithubIssues { repo: "o/r".into() },
        poll_ms: 300_000,
    };
    let setup = review.expect("reviewed");
    assert_eq!(setup.source.kind, app);
    // Opening it again shows the same fields.
    panel.update_in(cx, |panel, window, cx| {
        panel.open_routine(Some(setup.clone()), "a", window, cx)
    });
    let (form, review, _) = reviewed(&panel, cx);
    assert_eq!(review, None);
    assert_eq!(
        (
            form.watch,
            form.account.as_str(),
            form.repo.as_str(),
            form.minutes.as_str()
        ),
        (PollWatch::GithubIssues, "v1-g", "o/r", "5")
    );
    type_poll(&panel, cx, "o", "5");
    click(cx, "reactive-Review automation");
    let (_, review, error) = reviewed(&panel, cx);
    assert_eq!(review, None);
    assert_eq!(error.as_deref(), Some(REPO_SHAPE));
    // A gone account is refused too, and nothing was ever sent.
    type_poll(&panel, cx, "o/r", "5");
    panel.update(cx, |panel, cx| {
        panel.answer_poll_apps_for_test(Ok(AppsListing::default()), cx)
    });
    click(cx, "reactive-Review automation");
    let (_, review, error) = reviewed(&panel, cx);
    assert_eq!(review, None);
    assert_eq!(error.as_deref(), Some(APP_POLL_ACCOUNT_GONE));
    panel.read_with(cx, |panel, _| assert!(panel.sent_for_test().is_empty()));
}

/// D10: an older service keeps an existing App routine on screen, off
/// with its reason, and refuses to save it.
#[gpui::test]
fn an_older_service_shows_an_app_routine_off(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, VAULT_PROTOCOL);
    let setup = setup_with(EventSource {
        id: "s".into(),
        name: "Issues".into(),
        enabled: true,
        kind: SourceKind::AppPoll {
            app: "github".into(),
            account: "v1-g".into(),
            query: AppQuery::GithubIssues { repo: "o/r".into() },
            poll_ms: 300_000,
        },
    });
    panel.update_in(cx, |panel, window, cx| {
        panel.open_automation(Some(setup), window, cx)
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-app-poll-off").is_some());
    click(cx, "reactive-Review automation");
    let (_, review, error) = reviewed(&panel, cx);
    assert_eq!(review, None);
    assert_eq!(
        error.as_deref(),
        bruhs_models::crew::apps_reason(Some(VAULT_PROTOCOL))
    );
}

/// Ruling A Task 5: a newer Bruhs' source changes type only after
/// Change type, and Keep leaves it as it is; its row has no Pause or
/// Enable, and it is never saved.
#[gpui::test]
fn a_newer_source_asks_before_its_type_changes(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, APPS_PROTOCOL);
    let other = EventSource {
        id: "s".into(),
        name: "Later".into(),
        enabled: true,
        kind: SourceKind::Other,
    };
    panel.update_in(cx, |panel, window, cx| {
        let mut snapshot = ReactiveSnapshot {
            protocol: APPS_PROTOCOL,
            ..ReactiveSnapshot::default()
        };
        snapshot.sources.push(other.clone());
        panel.set_snapshot(snapshot, cx);
        panel.advanced_open = true;
        panel.open_source(Some(other.clone()), window, cx);
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("reactive-Other").is_some());
    assert!(cx.debug_bounds("reactive-Pause").is_none());
    assert!(cx.debug_bounds("reactive-Delete source").is_some());
    click(cx, "reactive-Folder");
    let kind = |panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext| {
        panel.read_with(cx, |panel, _| match &panel.editor {
            Some(Editor::Source(editor)) => (editor.kind, editor.change_type),
            _ => panic!("source editor"),
        })
    };
    assert_eq!(kind(&panel, cx), ("other", Some("folder")));
    assert!(cx.debug_bounds("desktop-newer-source-confirm").is_some());
    click(cx, "desktop-newer-source-keep");
    assert_eq!(kind(&panel, cx), ("other", None));
    assert!(cx.debug_bounds("desktop-newer-source-confirm").is_none());
    click(cx, "reactive-Save source");
    panel.read_with(cx, |panel, _| assert!(panel.sent_for_test().is_empty()));
    click(cx, "reactive-Folder");
    click(cx, "desktop-newer-source-change");
    assert_eq!(kind(&panel, cx), ("folder", None));
    // The routine editor asks too.
    panel.update_in(cx, |panel, window, cx| {
        panel.open_automation(Some(setup_with(other.clone())), window, cx);
        let Some(Editor::Automation(editor)) = &mut panel.editor else {
            panic!("automation editor");
        };
        assert!(ask_before_kind(editor.source_mut(), "folder"));
        assert_eq!(editor.source_mut().kind, "other");
        assert!(!ask_before_kind(editor.source_mut(), "other"));
    });
    click(cx, "reactive-Review automation");
    let error = panel.read_with(cx, |panel, _| panel.error.clone());
    assert_eq!(error.as_deref(), Some(FROM_NEWER_SOURCE));
}

/// D10: the App source is offered only where the service keeps one; a
/// routine that has one still shows it, as does a newer Bruhs' source.
#[test]
fn starts_when_offers_the_app_source_only_when_the_service_keeps_one() {
    let values = |apps, current| {
        starts_when_options(apps, current)
            .into_iter()
            .map(|(value, _)| value)
            .collect::<Vec<_>>()
    };
    assert!(!values(false, "folder").contains(&"app_poll"));
    assert!(values(true, "folder").contains(&"app_poll"));
    assert!(values(false, "app_poll").contains(&"app_poll"));
    assert!(!values(true, "folder").contains(&"other"));
    assert_eq!(values(true, "other").last(), Some(&"other"));
    assert_eq!(
        super::source_type_options("other").last(),
        Some(&("other", "Other"))
    );
    assert_eq!(super::source_type_options("folder").len(), 9);
}
