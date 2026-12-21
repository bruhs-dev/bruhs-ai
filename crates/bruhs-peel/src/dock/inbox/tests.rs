use super::*;
use bruhs_models::connections::ConnectionState;
use peel::{Input, Session};
use std::{cell::RefCell, rc::Rc};

fn account(owner: &str) -> GoogleCalendarSyncState {
    GoogleCalendarSyncState::connected(Some(format!("{owner}@example.test"))).with_account(owner)
}
fn mail(provider: InboxProvider, id: &str) -> ServiceConnection {
    ServiceConnection {
        provider: provider.mail(),
        id: Some(id.into()),
        account: Some(format!("{id}@example.test")),
        state: ConnectionState::Connected,
        scopes: vec![],
        configured: true,
        mailbox_id: None,
    }
}
fn settings(service: InboxService) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(service);
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-inbox", Input::Activate));
    ui.poll_local(|| {});
    ui
}
fn manage(service: InboxService) -> Session<Sidebar> {
    let mut ui = settings(service);
    if let Some(first) = ui
        .node("inbox-overview")
        .and_then(|node| match &node.control {
            peel::Control::List { rows, .. } => rows.items().first(),
            _ => None,
        })
    {
        assert!(ui.input("inbox-overview", Input::Open(first.id)));
    }
    ui
}
fn access_listing() -> bruhs_models::apps::AppsListing {
    use bruhs_models::apps::{AppMailbox, AppsBruh, AppsListing};
    AppsListing {
        protocol: bruhs_models::crew::CREW_PROTOCOL,
        mailboxes: ["a", "b"]
            .map(|owner| AppMailbox {
                mailbox_id: format!("box-{owner}"),
                provider: InboxProvider::Google.mail(),
                account: format!("{owner}@example.test"),
            })
            .to_vec(),
        bruhs: ["ash", "cody"]
            .map(|name| AppsBruh {
                name: name.into(),
                agent_id: name.into(),
                mail: vec![if name == "ash" { "box-a" } else { "box-b" }.into()],
                apps: vec!["not-a-mailbox".into()],
                unavailable: (name == "cody").then(|| "unavailable".into()),
                look: Default::default(),
            })
            .to_vec(),
        ..Default::default()
    }
}

fn access_data() -> InboxData {
    InboxData {
        mail: Some(vec![connected_mail("a"), connected_mail("b")]),
        apps: Some(access_listing()),
        google: Some((vec![account("a")], vec![])),
        ..Default::default()
    }
}

fn access_row(ui: &Session<Sidebar>, name: &str) -> Item {
    let peel::Control::List { rows, .. } = &ui.node("inbox-bruhs").unwrap().control else {
        panic!("no access list")
    };
    rows.items()
        .iter()
        .find(|i| &*i.label == name)
        .unwrap()
        .clone()
}

#[test]
fn inbox_overview_exposes_all_accounts_and_rejects_stale_switches() {
    let requests = Rc::new(RefCell::new(vec![]));
    let calls = requests.clone();
    let mut ui = settings(InboxService::new(move |request| {
        calls.borrow_mut().push(request.clone());
        async move {
            let mut data = access_data();
            let (states, calendars) = data.google.as_mut().unwrap();
            states.push(account("b"));
            for id in ["a", "b"] {
                let mut c = Calendar::new_google(id, "Team", true);
                c.account = Some(id.into());
                calendars.push(c);
            }
            if let InboxRequest::Pause { account, paused } = request {
                assert_eq!(account, "b");
                states[1].paused = paused;
            }
            data
        }
    }));
    let rows = |ui: &Session<Sidebar>| {
        let node = ui
            .node("inbox-overview")
            .expect("all accounts must be reachable in one list");
        let peel::Control::List { rows, .. } = &node.control else {
            panic!("accounts")
        };
        rows.clone()
    };
    let first = rows(&ui);
    let items = first.items();
    assert_eq!(items.len(), 10);
    assert_eq!(&*items[0].label, "a@example.test");
    assert_eq!(&*items[5].label, "b@example.test");
    assert_eq!(&*items[6].label, "Mail");
    assert!(items[7].label.contains("cody"));
    assert_eq!(&*items[8].label, "Calendar");
    assert_eq!(items[8].checked, Some(true));
    assert_eq!(&*items[9].label, "Team");
    assert!(ui.input("inbox-overview", Input::Check(items[8].id, false)));
    ui.poll_local(|| {});
    let next = rows(&ui);
    assert_eq!(next.items().len(), 9);
    assert_eq!(next.items()[3].checked, Some(true));
    assert_eq!(next.items()[8].checked, Some(false));
    assert_eq!(
        ui.node("inbox-overview").unwrap().selected,
        Some(next.items()[8].id)
    );
    assert!(!ui.input("inbox-overview", Input::Check(items[3].id, false)));
    assert_eq!(
        *requests.borrow(),
        [
            InboxRequest::List,
            InboxRequest::Pause {
                account: "b".into(),
                paused: true
            }
        ]
    );
}

#[test]
fn inbox_overview_inline_grants_follow_the_mailbox_and_agent_after_reorder() {
    let mut ui = settings(InboxService::new(|request| async move {
        let mut data = access_data();
        if request != InboxRequest::List {
            assert_eq!(
                request,
                InboxRequest::SetMailboxAccess {
                    mailbox_id: "box-b".into(),
                    agent_id: "ash".into(),
                    granted: true,
                }
            );
            let agents = &mut data.apps.as_mut().unwrap().bruhs;
            agents[0].mail.push("box-b".into());
            agents.reverse();
        }
        data
    }));
    let rows = |ui: &Session<Sidebar>| {
        let node = ui
            .node("inbox-overview")
            .expect("access must expand inside the account list");
        let peel::Control::List { rows, .. } = &node.control else {
            panic!("accounts")
        };
        rows.clone()
    };
    let initial = rows(&ui);
    assert!(ui.input("inbox-overview", Input::Open(initial.items()[6].id)));
    let expanded = rows(&ui);
    assert_eq!(expanded.items().len(), 10);
    let ash = &expanded.items()[7];
    assert_eq!(ash.check_label.as_deref(), Some("ash: b@example.test"));
    assert_eq!(ash.checked, Some(false));
    assert!(ui.input("inbox-overview", Input::Check(ash.id, true)));
    assert_eq!(rows(&ui).items()[7].checked, Some(true));
    ui.poll_local(|| {});
    let next = rows(&ui);
    assert_eq!(next.items()[8].checked, Some(true));
    assert_eq!(
        ui.node("inbox-overview").unwrap().selected,
        Some(next.items()[8].id)
    );
    assert!(!ui.input("inbox-overview", Input::Check(ash.id, false)));
    assert!(ui.input("inbox-overview", Input::Open(next.items()[6].id)));
    assert_eq!(rows(&ui).items().len(), initial.items().len());
    assert!(ui.input(
        "inbox-overview",
        Input::Check(rows(&ui).items()[5].id, false)
    ));
    assert!(ui.input("inbox-keep", Input::Activate));
    assert_eq!(ui.take_focus(), Some("inbox-overview"));
    assert_eq!(
        ui.node("inbox-overview").unwrap().selected,
        Some(rows(&ui).items()[5].id)
    );
}

#[test]
fn inbox_overview_does_not_advertise_grants_from_ambiguous_listings() {
    let mut ui = settings(InboxService::new(|_| async {
        let mut data = access_data();
        data.apps.as_mut().unwrap().bruhs[1].agent_id = "ash".into();
        data
    }));
    let peel::Control::List { rows, .. } = &ui.node("inbox-overview").unwrap().control else {
        panic!("accounts")
    };
    let row = &rows.items()[6];
    assert!(!row.label.contains("cody"), "ambiguous access listing");
    assert!(ui.input("inbox-overview", Input::Open(row.id)));
    assert!(ui.node("inbox-access-reason").is_some());
    assert!(ui.node("inbox-bruhs").is_none());
}

#[test]
fn inbox_overview_empty_accounts_start_either_provider_and_cancel_locally() {
    for (key, expected) in [
        ("inbox-google", InboxProvider::Google),
        ("inbox-microsoft", InboxProvider::Microsoft),
    ] {
        let mut ui = settings(InboxService::new(move |request| async move {
            if request == InboxRequest::List {
                return InboxData::default();
            }
            assert_eq!(
                request,
                InboxRequest::Mail {
                    provider: expected,
                    hint: None,
                    reconnect: None
                }
            );
            std::future::pending().await
        }));
        assert!(ui.input(key, Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(ui.take_focus(), Some("inbox-cancel"));
        assert!(ui.input("inbox-cancel", Input::Activate));
        assert_eq!(ui.take_focus(), Some(key));
    }
}

#[test]
fn inbox_shows_calendar_sync_age_and_identifies_the_primary_calendar() {
    let mut ui = manage(InboxService::new(|_| async {
        let mut data = access_data();
        let (accounts, calendars) = data.google.as_mut().unwrap();
        accounts[0].last_synced_at = Some(bruhs_models::EpochMs::now().as_millis() - 150_000);
        for (name, primary) in [("Home", true), ("Team", false)] {
            let mut calendar = Calendar::new_google(name, name, primary);
            calendar.account = Some("a".into());
            calendars.push(calendar);
        }
        data
    }));
    assert_eq!(
        ui.node("inbox-calendar-status").unwrap().control.name(),
        "Synced 2m ago"
    );
    let peel::Control::List { rows, .. } = &ui.node("inbox-calendars").unwrap().control else {
        panic!("missing calendars")
    };
    assert_eq!(rows.items()[0].trailing.as_deref(), Some("Primary"));
    assert!(rows.items()[1].trailing.is_none());
    let second = ui.model().dock.inbox.row_id(1);
    assert!(ui.input("inbox-accounts", Input::Open(second)));
    assert!(ui.node("inbox-calendar-status").is_none());
}

#[test]
fn inbox_settings_return_to_the_new_calendar_list_after_switching_pages() {
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(InboxService::new(|_| async {
        let mut data = access_data();
        let mut team = Calendar::new_google("team", "Team", true);
        team.account = Some("a".into());
        data.google.as_mut().unwrap().1.push(team);
        data
    }));
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-connect", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("calendar-accounts").is_some());
    assert_eq!(ui.take_focus(), Some("calendar-accounts"));
}

#[test]
fn inbox_settings_search_keeps_focus_when_account_login_finishes() {
    for width in [650., 1280.] {
        let mut ui = manage(InboxService::new(|_| async { access_data() }));
        ui.resize(width, 900.);
        assert!(ui.input("inbox-add", Input::Activate));
        assert!(ui.input("inbox-google", Input::Activate));
        assert_eq!(ui.take_focus(), Some("inbox-cancel"));
        assert!(ui.shortcut(
            peel::Shortcut::character('f', false, false),
            Some("inbox-cancel")
        ));
        assert_eq!(ui.take_focus(), Some("settings-search"));
        assert!(ui.input("settings-search", Input::Edit("chat".into())));
        ui.poll_local(|| {});
        assert_eq!(ui.take_focus(), None);
        assert!(ui.input("settings-search", Input::Activate));
        assert!(ui.node("width-wide").is_some());
    }
}

#[test]
fn inbox_account_and_calendar_lists_stay_reachable_with_a_warning() {
    let mut ui = manage(InboxService::new(|_| async {
        let mut data = access_data();
        let mut team = Calendar::new_google("team", "Team", true);
        team.account = Some("a".into());
        data.google.as_mut().unwrap().1.push(team);
        data
    }));
    ui.dispatch(edit(Edit::Events(Some(Arc::new(CalendarUpdates {
        unreadable: true,
        events: vec![CalendarSyncEvent::StreamOpened],
    })))));
    assert!(ui.node("inbox-error").is_some());
    for (height, min_accounts) in [(900., 60.), (640., 60.), (480., 32.)] {
        ui.resize(800., height);
        for (key, min) in [("inbox-accounts", min_accounts), ("inbox-calendars", 32.)] {
            let bounds = ui.node(key).unwrap().bounds;
            assert!(
                bounds.height >= min && bounds.y + bounds.height <= height,
                "{key} at {height}: {bounds:?}"
            );
        }
    }
}

#[test]
fn a_banner_click_closes_the_inbox_and_its_access_sheet_before_opening_the_thread() {
    let mut ui = manage(InboxService::new(|_| async { access_data() }));
    assert!(ui.input("inbox-access", Input::Activate));
    assert_eq!(ui.take_focus(), Some("inbox-bruhs"));
    let thread = ui.model().current.clone();
    assert!(ui.activate_alert(&thread));
    assert!(!ui.model().dock.overlay_open());
    assert!(ui.node("inbox-bruhs").is_none());
    assert_eq!(ui.model().current, thread);
}

#[test]
fn inbox_mailbox_access_rejects_delayed_clicks_and_restores_the_agent_after_reorder() {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let record = requests.clone();
    let mut ui = manage(InboxService::new(move |request| {
        record.borrow_mut().push(request.clone());
        async move {
            if request == InboxRequest::List {
                return access_data();
            }
            let mut apps = access_listing();
            apps.bruhs[0].mail.push("box-b".into());
            apps.bruhs.reverse();
            InboxData {
                apps: Some(apps),
                ..Default::default()
            }
        }
    }));
    assert!(ui
        .node("inbox-access")
        .unwrap()
        .control
        .name()
        .contains("ash"));
    assert!(ui.input("inbox-access", Input::Activate));
    assert_eq!(ui.take_focus(), Some("inbox-bruhs"));
    let old = access_row(&ui, "ash");
    assert_eq!(old.checked, Some(true));
    assert!(ui.dismiss_dialog());
    let second = ui.model().dock.inbox.account_rows.items()[1].id;
    assert!(ui.input("inbox-accounts", Input::Open(second)));
    assert!(ui
        .node("inbox-access")
        .unwrap()
        .control
        .name()
        .contains("cody"));
    assert!(ui.input("inbox-access", Input::Activate));
    ui.dispatch(edit(Edit::Grant(old.id, Some(false))));
    assert_eq!(requests.borrow().len(), 1);
    let ash = access_row(&ui, "ash");
    assert_eq!(ash.checked, Some(false));
    assert_eq!(
        access_row(&ui, "cody").detail.as_deref(),
        Some(bruhs_models::crew::APPS_NEED_ASK)
    );
    assert!(ui.input("inbox-bruhs", Input::Check(ash.id, true)));
    assert_eq!(access_row(&ui, "ash").checked, Some(true));
    assert!(!ui.input("inbox-bruhs", Input::ToggleCheck));
    let next = access_row(&ui, "cody");
    ui.dispatch(edit(Edit::Grant(next.id, Some(false))));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("inbox-bruhs").unwrap().selected,
        Some(access_row(&ui, "ash").id)
    );
    assert_eq!(ui.take_focus(), Some("inbox-bruhs"));
    assert_eq!(
        *requests.borrow(),
        [
            InboxRequest::List,
            InboxRequest::SetMailboxAccess {
                mailbox_id: "box-b".into(),
                agent_id: "ash".into(),
                granted: true
            }
        ]
    );
}

#[test]
fn inbox_mailbox_access_refusal_rolls_back_and_stays_on_the_original_mailbox() {
    let mut ui = manage(InboxService::new(|request| async move {
        match request {
            InboxRequest::List => access_data(),
            InboxRequest::SetMailboxAccess {
                mailbox_id,
                agent_id,
                granted,
            } => {
                assert_eq!(mailbox_id, "box-a");
                assert_eq!(agent_id, "ash");
                assert!(!granted);
                InboxData {
                    access_error: Some("Not allowed".into()),
                    ..Default::default()
                }
            }
            _ => panic!("unexpected request"),
        }
    }));
    assert!(ui.input("inbox-access", Input::Activate));
    assert!(ui.input("inbox-bruhs", Input::ToggleCheck));
    assert_eq!(access_row(&ui, "ash").checked, Some(false));
    ui.poll_local(|| {});
    assert_eq!(access_row(&ui, "ash").checked, Some(true));
    assert_eq!(
        ui.node("inbox-access-error").unwrap().control.name(),
        "Not allowed"
    );
    assert!(ui.dismiss_dialog());
    let second = ui.model().dock.inbox.account_rows.items()[1].id;
    assert!(ui.input("inbox-accounts", Input::Open(second)));
    assert!(ui.input("inbox-access", Input::Activate));
    assert!(ui.node("inbox-access-error").is_none());
}

#[test]
fn inbox_mailbox_access_survives_calendar_changes_without_a_new_listing() {
    let mut ui = manage(InboxService::new(|request| async move {
        let mut data = access_data();
        if let InboxRequest::Pause { paused, .. } = request {
            data.apps = None;
            data.google.as_mut().unwrap().0[0].paused = paused;
        }
        data
    }));
    assert!(ui.input("inbox-calendar", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("inbox-access", Input::Activate));
    assert_eq!(access_row(&ui, "ash").checked, Some(true));
}

#[test]
fn inbox_mailbox_access_fails_closed_on_old_or_ambiguous_listings() {
    for case in 0..4 {
        let mut ui = manage(InboxService::new(move |request| async move {
            assert_eq!(request, InboxRequest::List);
            let mut data = access_data();
            let apps = data.apps.as_mut().unwrap();
            match case {
                0 => apps.protocol = 0,
                1 => apps.mailboxes.retain(|row| row.mailbox_id != "box-a"),
                2 => apps.bruhs[1].agent_id = "ash".into(),
                _ => apps.mailboxes[0].provider = InboxProvider::Microsoft.mail(),
            }
            data
        }));
        assert!(ui.input("inbox-access", Input::Activate));
        assert!(ui.node("inbox-access-reason").is_some());
        assert!(ui.node("inbox-bruhs").is_none());
        assert_eq!(ui.take_focus(), Some("inbox-refresh"));
    }
}
fn connected_mail(owner: &str) -> ServiceConnection {
    let mut connection = mail(InboxProvider::Google, owner);
    connection.mailbox_id = Some(format!("box-{owner}"));
    connection
}

#[test]
fn inbox_mailbox_access_is_available_only_for_connected_mail() {
    let mut ui = manage(InboxService::new(|_| async {
        let mut expired = connected_mail("b");
        expired.state = ConnectionState::NeedsSignIn;
        InboxData {
            mail: Some(vec![connected_mail("a"), expired]),
            ..Default::default()
        }
    }));
    assert!(ui.input("inbox-access", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("inbox-access"));
    let second = ui.model().dock.inbox.account_rows.items()[1].id;
    assert!(ui.input("inbox-accounts", Input::Open(second)));
    assert!(ui.node("inbox-access").is_none());
}

#[test]
fn inbox_warns_on_missed_updates_even_after_refreshing_account_metadata() {
    let service = InboxService::new(|_| async {
        InboxData {
            google: Some((vec![account("a")], vec![])),
            ..Default::default()
        }
    });
    let mut ui = manage(service);
    assert!(ui.node("inbox-error").is_none());
    let updates = CalendarUpdates {
        unreadable: true,
        events: vec![CalendarSyncEvent::StreamOpened],
    };
    ui.dispatch(edit(Edit::Events(Some(Arc::new(updates)))));
    for _ in 0..2 {
        let warning = ui.node("inbox-error").expect("missing Calendar warning");
        assert!(warning.control.name().contains("out of date"));
        assert_eq!(ui.model().dock.inbox.issue(), Some(warning.control.name()));
        assert!(ui.input("inbox-refresh", Input::Activate));
        ui.poll_local(|| {});
    }
}

#[test]
fn inbox_settings_only_changes_calendars_of_the_chosen_account() {
    let mut ui = manage(InboxService::new(|request| async move {
        let mut shared = Calendar::new_google("id", "Team", true);
        shared.id = "team".into();
        shared.account = Some("a".into());
        let mut work = Calendar::new_google("id", "Work", true);
        work.id = "work".into();
        work.account = Some("b".into());
        match request {
            InboxRequest::List => {}
            InboxRequest::Show { id, enabled } => {
                assert_eq!(id, "work");
                assert!(!enabled);
                work.sync_enabled = false;
            }
            _ => panic!("unexpected action"),
        }
        InboxData {
            google: Some((vec![account("a"), account("b")], vec![shared, work])),
            ..Default::default()
        }
    }));
    let current = |ui: &Session<Sidebar>, title: &str, enabled| {
        let peel::Control::List { rows, .. } = &ui
            .node("inbox-calendars")
            .expect("per-account Calendar switches")
            .control
        else {
            panic!("calendar list")
        };
        let [row] = rows.items() else {
            panic!("another account's calendar was visible")
        };
        assert_eq!(&*row.label, title);
        assert_eq!(row.checked, Some(enabled));
        row.id
    };
    let old = current(&ui, "Team", true);
    let second = ui.model().dock.inbox.row_id(1);
    assert!(ui.input("inbox-accounts", Input::Open(second)));
    let work = current(&ui, "Work", true);
    assert!(!ui.input("inbox-calendars", Input::Check(old, false)));
    assert!(ui.input("inbox-calendars", Input::Check(work, false)));
    ui.poll_local(|| {});
    current(&ui, "Work", false);
    assert!(!ui.input("inbox-calendars", Input::Open(work)));
}

#[test]
fn inbox_keep_mail_returns_to_the_mail_control_and_shows_the_full_consequences() {
    let mut ui = manage(InboxService::new(|_| async move {
        InboxData {
            mail: Some(vec![mail(InboxProvider::Google, "a")]),
            google: Some((vec![account("a")], vec![])),
            ..Default::default()
        }
    }));
    assert!(ui.input("inbox-mail-off", Input::Activate));
    let control = &ui.node("inbox-question").unwrap().control;
    assert_eq!(
        control.name(),
        disconnect_account_confirm("a@example.test", true, false)
    );
    assert!(
        matches!(control,peel::Control::Label{style:Some(style),..} if style.wrap_label),
        "the explanation must wrap"
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("inbox-mail-off"));
    assert!(ui.input("inbox-disconnect", Input::Activate));
    assert_eq!(
        ui.node("inbox-question").unwrap().control.name(),
        disconnect_account_confirm("a@example.test", true, true)
    );
    assert!(ui.input("inbox-keep", Input::Activate));
    assert_eq!(ui.take_focus(), Some("inbox-disconnect"));
}

#[test]
fn inbox_connecting_a_calendar_keeps_the_selected_mail_identity() {
    let mut ui = manage(InboxService::new(|request| async move {
        let calendars = match request {
            InboxRequest::List => vec![],
            InboxRequest::Calendar { hint } => {
                assert_eq!(hint.as_deref(), Some("b@example.test"));
                vec![account("b")]
            }
            _ => panic!("unexpected account action"),
        };
        InboxData {
            mail: Some(vec![
                mail(InboxProvider::Google, "a"),
                mail(InboxProvider::Google, "b"),
            ]),
            google: Some((calendars, vec![])),
            ..Default::default()
        }
    }));
    let id = ui.model().dock.inbox.row_id(1);
    assert!(ui.input("inbox-accounts", Input::Open(id)));
    assert!(ui.input("inbox-calendar", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("inbox-address").unwrap().control.name(),
        "b@example.test"
    );
    assert_eq!(
        ui.node("inbox-calendar").unwrap().control.name(),
        "Pause Calendar"
    );
}

#[test]
fn inbox_disconnect_confirmation_cannot_transfer_to_another_account() {
    let mut ui = manage(InboxService::new(|request| async move {
        assert_eq!(request, InboxRequest::List);
        InboxData {
            google: Some((vec![account("a"), account("b")], vec![])),
            ..Default::default()
        }
    }));
    assert!(ui.input("inbox-disconnect", Input::Activate));
    assert_eq!(ui.take_focus(), Some("inbox-keep"));
    assert!(ui.input("inbox-keep", Input::Activate));
    assert_eq!(ui.take_focus(), Some("inbox-disconnect"));
    assert!(ui.input("inbox-disconnect", Input::Activate));
    ui.dispatch(edit(Edit::Events(Some(Arc::new(CalendarUpdates {
        unreadable: false,
        events: vec![
            CalendarSyncEvent::Disconnected {
                account: Some("a".into()),
            },
            CalendarSyncEvent::SyncStarted {
                at_ms: 1.,
                account: Some("b".into()),
            },
        ],
    })))));
    assert!(
        !ui.input("inbox-confirm", Input::Activate),
        "the old confirmation now targets another account"
    );
    assert_eq!(
        ui.node("inbox-address").unwrap().control.name(),
        "b@example.test"
    );
}

#[test]
fn inbox_sign_in_hint_cancel_reconnect_and_disconnect_are_scoped() {
    let requests = Rc::new(RefCell::new(vec![]));
    let calls = requests.clone();
    let mut ui = manage(InboxService::new(move |request| {
        calls.borrow_mut().push(request.clone());
        async move {
            match request {
                InboxRequest::List => InboxData {
                    mail: Some(vec![
                        mail(InboxProvider::Google, "a"),
                        mail(InboxProvider::Microsoft, "b"),
                    ]),
                    ..Default::default()
                },
                InboxRequest::Disconnect { .. } => InboxData {
                    mail: Some(vec![mail(InboxProvider::Google, "a")]),
                    ..Default::default()
                },
                _ => std::future::pending().await,
            }
        }
    }));
    assert!(ui.input("inbox-calendar", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(ui.take_focus(), Some("inbox-cancel"));
    assert!(ui.input("inbox-cancel", Input::Activate));
    let id = ui.model().dock.inbox.row_id(1);
    assert!(ui.input("inbox-accounts", Input::Open(id)));
    assert!(ui.node("inbox-calendar").is_none());
    assert!(ui.input("inbox-mail", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("inbox-cancel", Input::Activate));
    assert!(ui.input("inbox-disconnect", Input::Activate));
    assert!(ui.input("inbox-confirm", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("inbox-address").unwrap().control.name(),
        "a@example.test"
    );
    assert!(ui.input("inbox-add", Input::Activate));
    assert!(ui.input("inbox-google", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.dismiss_dialog());
    assert_eq!(
        *requests.borrow(),
        vec![
            InboxRequest::List,
            InboxRequest::Calendar {
                hint: Some("a@example.test".into())
            },
            InboxRequest::Mail {
                provider: InboxProvider::Microsoft,
                reconnect: Some("b".into()),
                hint: Some("b@example.test".into())
            },
            InboxRequest::Disconnect {
                provider: InboxProvider::Microsoft,
                mail: Some("b".into()),
                calendar: None
            },
            InboxRequest::Mail {
                provider: InboxProvider::Google,
                reconnect: None,
                hint: None
            }
        ]
    );
}

#[test]
fn inbox_delayed_reconnect_cannot_switch_to_another_account() {
    let requests = Rc::new(RefCell::new(Vec::new()));
    let calls = requests.clone();
    let mut ui = manage(InboxService::new(move |request| {
        calls.borrow_mut().push(request);
        std::future::ready(InboxData {
            mail: Some(vec![
                mail(InboxProvider::Google, "a"),
                mail(InboxProvider::Microsoft, "b"),
            ]),
            ..Default::default()
        })
    }));
    let peel::Control::Button { action, .. } = &ui.node("inbox-mail").unwrap().control else {
        panic!("Expected Reconnect")
    };
    let stale = action.clone();
    let id = ui.model().dock.inbox.row_id(1);
    assert!(ui.input("inbox-accounts", Input::Open(id)));
    ui.dispatch(stale);
    assert!(
        requests.borrow().as_slice() == [InboxRequest::List],
        "Reconnect started for a different account"
    );
    assert!(ui.input("inbox-mail", Input::Activate));
    assert_eq!(
        requests.borrow().last(),
        Some(&InboxRequest::Mail {
            provider: InboxProvider::Microsoft,
            reconnect: Some("b".into()),
            hint: Some("b@example.test".into()),
        })
    );
}

#[test]
fn calendar_sources_compact_drawer_opens_settings_returns_and_keeps_the_date_picker() {
    let mut model = Sidebar::fixture();
    model.dock.page = Page::Calendar;
    model.compact_detail = true;
    let mut ui = Session::with_scroll_areas(model, 580., 510.);
    assert!(ui.input("calendar-rail", Input::Activate));
    assert_eq!(ui.take_focus(), Some("calendar-drawer-close"));
    assert!(
        ui.input("calendar-connect", Input::Activate),
        "Compact calendar panel omitted the connection action"
    );
    assert!(ui.node("inbox-unavailable").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-connect"));
    assert!(ui.node("calendar-unscheduled").is_some());
    let panel = ui
        .scroll_areas()
        .iter()
        .find(|area| area.label == "Calendar and scheduling")
        .expect("scrollable source panel");
    assert!(panel.content_height > panel.viewport.height);
    for key in [
        "mini-next",
        "calendar-connect",
        "calendar-unscheduled",
        "toggle-focus-protection",
    ] {
        let node = ui.node(key).unwrap();
        assert_eq!(node.scroll, Some(panel.key));
        assert!(node.bounds.height >= 16., "{key} clipped");
    }
    let heading = ui.node("mini-month").unwrap().control.name().to_owned();
    assert!(ui.input("mini-next", Input::Activate));
    assert_ne!(ui.node("mini-month").unwrap().control.name(), heading);
    assert!(ui.input("mini-cell-14", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-rail"));
    ui.resize(1280., 900.);
    assert!(ui.node("calendar-connect").is_some());
    assert!(ui.node("calendar-unscheduled").is_some());
}

#[test]
fn calendar_sources_hidden_sidebar_routes_the_correct_calendar_and_rejects_old_rows() {
    let mut model = Sidebar::fixture();
    model.dock.page = Page::Calendar;
    model.visible = false;
    let mut first = Calendar::new_google("orchard", "Orchard", true);
    first.account = Some("a".into());
    let mut second = Calendar::new_google("field", "Field trips", false);
    second.account = Some("b".into());
    model.dock.inbox.google = vec![account("a"), account("b")];
    model.dock.inbox.calendars = vec![second.clone(), first.clone()];
    model.dock.inbox.reindex();
    let calls = Rc::new(RefCell::new(vec![]));
    let seen = calls.clone();
    model.dock.inbox.service = Some(InboxService::new(move |request| {
        let first = first.clone();
        let mut second = second.clone();
        let seen = seen.clone();
        async move {
            let InboxRequest::Show { id, enabled } = request else {
                panic!("Unexpected service operation")
            };
            assert_eq!(id, second.id);
            seen.borrow_mut().push(enabled);
            second.sync_enabled = enabled;
            InboxData {
                google: Some((vec![account("a"), account("b")], vec![second, first])),
                ..Default::default()
            }
        }
    }));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    let rows = |ui: &Session<Sidebar>| {
        let peel::Control::List { rows, .. } = &ui
            .node("calendar-accounts")
            .expect("Hidden sidebar omitted calendar sources from the docked panel")
            .control
        else {
            panic!("calendar list")
        };
        rows.clone()
    };
    let before = rows(&ui);
    assert_eq!(&*before.items()[0].label, "Orchard");
    assert!(ui.node("mini-next").is_some());
    assert!(ui.node("calendar-unscheduled").is_some());
    assert_eq!(
        before.items()[1].check_label.as_deref(),
        Some("Show Field trips")
    );
    assert!(ui.node("agenda-meetings").is_none());
    let id = before.items()[1].id;
    assert!(ui.input("calendar-accounts", Input::Check(id, true)));
    ui.poll_local(|| {});
    assert_eq!(*calls.borrow(), [true]);
    let saved = &ui.model().dock.inbox.sources.calendars;
    assert!(saved[0].sync_enabled && saved[1].sync_enabled);
    assert!(saved.iter().all(|c| c.provider_id.is_none()));
    assert!(!ui.input("calendar-accounts", Input::Check(id, false)));
    ui.resize(660., 500.);
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.input("calendar-accounts", Input::Open(rows(&ui).items()[1].id)));
    ui.poll_local(|| {});
    assert_eq!(*calls.borrow(), [true, false]);
    assert!(!ui.model().dock.inbox.sources.calendars[1].sync_enabled);
    ui.resize(1280., 900.);
    assert!(ui.node("calendar-drawer-close").is_none());
    assert!(ui.node("calendar-accounts").is_some());
}

#[test]
fn calendar_sources_refresh_keeps_the_selected_identity_instead_of_toggling_a_neighbour() {
    for move_before_reply in [false, true] {
        let mut model = Sidebar::fixture();
        model.dock.page = Page::Calendar;
        let mut calendars = Vec::new();
        for name in ["A", "B", "C"] {
            let mut cal = Calendar::new_google(name, name, false);
            cal.id = name.into();
            cal.account = Some("a".into());
            calendars.push(cal);
        }
        model.dock.inbox.google = vec![account("a")];
        model.dock.inbox.calendars = calendars.clone();
        model.dock.inbox.reindex();
        model.dock.inbox.service = Some(InboxService::new(move |request| {
            let mut calendars = calendars.clone();
            async move {
                let InboxRequest::Show { id, enabled } = request else {
                    panic!("Unexpected calendar action")
                };
                assert_eq!(id, "B");
                assert!(enabled);
                calendars[1].sync_enabled = true;
                calendars[0].name = "Z".into();
                InboxData {
                    google: Some((vec![account("a")], calendars)),
                    ..Default::default()
                }
            }
        }));
        let mut ui = Session::with_scroll_areas(model, 1280., 900.);
        let key = "calendar-accounts";
        ui.set_focus(Some(key));
        assert!(ui.input(key, Input::Down));
        assert!(ui.input(key, Input::Activate));
        if move_before_reply {
            assert!(ui.input(key, Input::Down));
        }
        ui.poll_local(|| {});
        let selected = ui.node(key).unwrap().selected.unwrap();
        let inbox = &ui.model().dock.inbox;
        let row = &inbox.calendars[inbox.index(selected).unwrap()];
        assert_eq!(
            row.id,
            if move_before_reply { "C" } else { "B" },
            "A calendar update redirected keyboard selection to a different source"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_conflict_rejects_a_stale_choice_and_hides_paused_sources() {
    let mut model = Sidebar::fixture();
    model.dock.page = Page::Calendar;
    model.visible = false;
    let mut state = account("a");
    state.last_synced_at = Some(100);
    model.dock.inbox.google = vec![state.clone()];
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    let change = |stamp: i64| {
        edit(Edit::Events(Some(Arc::new(CalendarUpdates{
        events:vec![CalendarSyncEvent::EventUpserted{event:Box::new(serde_json::from_value(serde_json::json!({
            "id":"visit","title":format!("Visit {stamp}"),"calendar_id":"primary:a","source":"google",
            "google_event_id":"field","start_at_ms":100000,"end_at_ms":200000,
            "all_day":false,"created_at":0,"updated_at":stamp
        })).unwrap())}],unreadable:false
    }))))
    };
    ui.dispatch(change(110));
    ui.dispatch(change(120));
    let remote = "calendar-conflict-remote-0";
    let button = ui
        .node(remote)
        .expect("Incoming change had no review action");
    let peel::Control::Button { action, .. } = &button.control else {
        panic!("review action")
    };
    let stale = action.clone();
    ui.dispatch(change(130));
    ui.dispatch(stale);
    assert_eq!(ui.model().dock.agenda.google_events[0].title, "Visit 110");
    let current = &ui.model().dock.agenda.preferences.conflicts;
    assert_eq!(current.len(), 1);
    assert_eq!(current[0].remote.as_ref().unwrap().title, "Visit 130");
    let pause = |paused| {
        let mut account = state.clone();
        account.paused = paused;
        edit(Edit::Received(Arc::new(InboxData {
            google: Some((vec![account], vec![])),
            ..Default::default()
        })))
    };
    ui.dispatch(pause(true));
    assert!(ui.node(remote).is_none());
    ui.dispatch(pause(false));
    assert!(ui.input("calendar-conflict-local-0", Input::Activate));
    assert!(ui.node(remote).is_none());
    ui.dispatch(change(130));
    assert!(ui.node(remote).is_none());
    assert_eq!(ui.model().dock.agenda.google_events[0].title, "Visit 110");
    assert_eq!(
        ui.model().dock.agenda.preferences.conflicts[0].resolution,
        Some(bruhs_models::ConflictResolution::KeepLocal)
    );
}
