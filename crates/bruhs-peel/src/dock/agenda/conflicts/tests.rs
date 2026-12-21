use super::*;
use peel::{Input, Session};

fn invitation(id: &str, title: &str, stamp: i64) -> CalendarEvent {
    serde_json::from_value(serde_json::json!({
        "id":id,"title":title,"calendar_id":"primary","source":"google",
        "google_event_id":id,"start_at_ms":100000,"end_at_ms":200000,
        "all_day":false,"created_at":0,"updated_at":stamp
    }))
    .expect("synthetic invitation")
}

fn model() -> Sidebar {
    let mut model = Sidebar::fixture();
    model.dock.page = Page::Calendar;
    let mut account = GoogleCalendarSyncState::connected(Some("garden@example.test".into()));
    account.last_synced_at = Some(100);
    model.dock.inbox.google = vec![account];
    let agenda = &mut model.dock.agenda;
    for id in ["first", "second"] {
        agenda.receive_invitation(&[], &model.dock.inbox.google, invitation(id, id, 110));
        agenda.receive_invitation(
            &[],
            &model.dock.inbox.google,
            invitation(id, "New title", 120),
        );
    }
    agenda.project_provider(&[], &model.dock.inbox.google);
    agenda.refresh(false, &[]);
    model
}

#[test]
fn review_next_invalidates_prior_actions_and_restores_focus() {
    let mut ui = Session::with_scroll_areas(model(), 1280., 980.);
    assert!(ui.input("agenda-new", Input::Down));
    assert_eq!(ui.take_focus(), Some("calendar-conflict-local-0"));
    assert!(ui.input("calendar-conflict-local-0", Input::Down));
    assert_eq!(ui.take_focus(), Some("calendar-conflict-remote-0"));
    let key = "calendar-conflict-remote-0";
    let peel::Control::Button { action, .. } = &ui.node(key).expect("review control").control
    else {
        panic!("remote button")
    };
    let first = action.clone();
    assert!(ui.input("calendar-conflict-next", Input::Activate));
    assert_eq!(ui.take_focus(), Some("calendar-conflict-local-0"));
    ui.dispatch(first);
    assert!(ui
        .model()
        .dock
        .agenda
        .preferences
        .conflicts
        .iter()
        .all(|c| c.resolution.is_none()));
    assert!(ui.input(key, Input::Activate));
    assert_eq!(ui.take_focus(), Some("calendar-conflict-local-0"));
    let invitations = &ui.model().dock.agenda.google_events;
    assert_eq!(invitations[0].title, "first");
    assert_eq!(invitations[1].title, "New title");
    assert!(ui.input("calendar-conflict-local-0", Input::Activate));
    assert_eq!(ui.take_focus(), Some("ask-agent-about-schedule"));
    assert!(ui.node(key).is_none());
}

#[test]
fn hidden_duplicate_or_replaced_invitation_has_no_action() {
    let mut model = model();
    let a = &mut model.dock.agenda;
    let invitations = Arc::make_mut(&mut a.google_events);
    invitations.push(invitation("first", "Wrong source", 115));
    invitations[1].title = "Changed".into();
    assert!(a.reviews(&[], &[]).is_empty());
    Arc::make_mut(&mut a.google_events).clear();
    a.remove_orphaned_conflicts();
    assert!(a.preferences.conflicts.is_empty());
    let mut hidden = Calendar::new_google("primary", "Private", true);
    hidden.id = "primary".into();
    hidden.sync_enabled = false;
    a.receive_invitation(
        &[],
        &model.dock.inbox.google,
        invitation("first", "New event", 150),
    );
    assert!(a.preferences.conflicts.is_empty());
    a.receive_invitation(
        &[],
        &model.dock.inbox.google,
        invitation("first", "Edited", 160),
    );
    assert_eq!(a.preferences.conflicts.len(), 1);
    assert!(a.reviews(&[hidden], &[]).is_empty());
}

#[test]
fn keep_both_preserves_edited_notes_and_explains_an_empty_copy() {
    for notes in [
        None,
        Some(""),
        Some("   "),
        Some("  Plant 60 seedlings.\nWater after planting.\n"),
    ] {
        let mut original = model();
        Arc::make_mut(&mut original.dock.agenda.google_events)[0].notes = notes.map(str::to_owned);
        let mut ui = Session::with_scroll_areas(original, 1280., 980.);
        assert!(ui.input("calendar-conflict-both-0", Input::Activate));
        let a = &ui.model().dock.agenda;
        let expected = notes
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Preserved during remote calendar conflict");
        assert_eq!(
            a.events
                .last()
                .expect("editable local copy")
                .notes
                .as_deref(),
            Some(expected)
        );
        assert_eq!(a.google_events[0].notes, None);
    }
}
