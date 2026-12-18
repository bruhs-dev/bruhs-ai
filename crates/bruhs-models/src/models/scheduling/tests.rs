use super::*;
use crate::EventSource;

fn event(id: &str, start: i64, end: i64) -> CalendarEvent {
    CalendarEvent {
        id: id.to_string(),
        title: "Busy".to_string(),
        start_at_ms: EpochMs::saturating_from_i64(start).as_f64(),
        end_at_ms: EpochMs::saturating_from_i64(end).as_f64(),
        all_day: false,
        color: None,
        notes: None,
        created_at: 1,
        updated_at: 1,
        source: EventSource::Local,
        google_event_id: None,
        calendar_id: None,
        attendees: Vec::new(),
        organizer: None,
        location: None,
        conferencing: None,
        recurring_event_id: None,
        html_link: None,
    }
}

#[test]
fn slot_selection_respects_availability_and_conflicts() {
    let monday = 4 * DAY_MS;
    let busy = event(
        "busy",
        monday + 9 * 60 * MINUTE_MS,
        monday + 10 * 60 * MINUTE_MS,
    );
    let slot = SchedulingPreferences::default()
        .first_available_slot(&[busy], monday + 8 * 60 * MINUTE_MS, monday + DAY_MS, 30, 0)
        .expect("a later workday slot should exist");
    assert_eq!(slot.0, monday + 10 * 60 * MINUTE_MS);
}

/// US Pacific for late 2026: PDT until 2026-11-01 09:00 UTC, then PST.
fn pacific_fall_2026(instant: i64) -> i32 {
    // 2026-11-01T09:00:00Z
    if instant < 1_793_523_600_000 {
        -7 * 60
    } else {
        -8 * 60
    }
}

#[test]
fn slot_search_keeps_working_hours_across_daylight_saving_end() {
    // Friday 2026-10-30 09:00 PDT through Monday 2026-11-02 23:00 PST,
    // with Friday fully booked: the first opening is Monday 09:00 PST.
    let friday_nine = 1_793_376_000_000; // 2026-10-30T16:00:00Z
    let monday_nine_pst = 1_793_638_800_000; // 2026-11-02T17:00:00Z
    let busy = event("friday", friday_nine, friday_nine + 8 * 60 * MINUTE_MS);
    let preferences = SchedulingPreferences::default();
    let slot = preferences
        .first_available_slot_in_zone(
            std::slice::from_ref(&busy),
            friday_nine,
            monday_nine_pst + 14 * 60 * MINUTE_MS,
            30,
            pacific_fall_2026,
        )
        .expect("Monday has working hours");
    assert_eq!(slot.0, monday_nine_pst);
    // The fixed offset captured on Friday reads Monday 08:00 PST as 09:00.
    let fixed = preferences
        .first_available_slot(
            &[busy],
            friday_nine,
            monday_nine_pst + 14 * 60 * MINUTE_MS,
            30,
            -7 * 60,
        )
        .unwrap();
    assert_eq!(fixed.0, monday_nine_pst - 60 * MINUTE_MS);
}

#[test]
fn conflict_resolution_preserves_local_copy_when_requested() {
    let mut prefs = SchedulingPreferences::default();
    prefs.conflicts.push(SchedulingConflict {
        id: "conflict".into(),
        event_id: "event".into(),
        event_title: "Review".into(),
        local_start_at_ms: 10.0,
        local_end_at_ms: 20.0,
        remote_start_at_ms: 30.0,
        remote_end_at_ms: 40.0,
        detected_at_ms: 5,
        resolution: None,
        remote: None,
    });
    let mut events = vec![event("event", 10, 20)];
    assert!(prefs.resolve_conflict(
        "conflict",
        ConflictResolution::DuplicateLocal,
        &mut events,
        50
    ));
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].start_at_ms, 30.0);
    assert_eq!(events[1].start_at_ms, 10.0);
}

/// Conflicts are detected on title and notes too, so accepting the
/// remote version must apply them, not only the times.
#[test]
fn accepting_remote_applies_the_remote_title_and_notes() {
    let mut local = event("event", 10, 20);
    local.title = "Local title".into();
    local.notes = Some("local notes".into());
    let mut remote = event("event", 30, 40);
    remote.title = "Remote title".into();
    remote.notes = None;
    let mut prefs = SchedulingPreferences::default();
    prefs
        .conflicts
        .push(SchedulingConflict::detected(&local, &remote, 5));
    let conflict_id = prefs.conflicts[0].id.clone();
    let mut events = vec![local];
    assert!(prefs.resolve_conflict(
        &conflict_id,
        ConflictResolution::AcceptRemote,
        &mut events,
        50
    ));
    assert_eq!(events[0].title, "Remote title");
    assert_eq!(events[0].notes, None);
    assert_eq!(events[0].start_at_ms, 30.0);
    assert_eq!(events[0].end_at_ms, 40.0);
}

/// A conflict saved before remote text was recorded keeps local text.
#[test]
fn a_legacy_conflict_without_remote_text_keeps_the_local_title() {
    let legacy: SchedulingConflict = serde_json::from_value(serde_json::json!({
        "id": "c", "event_id": "event", "event_title": "Review",
        "local_start_at_ms": 10.0, "local_end_at_ms": 20.0,
        "remote_start_at_ms": 30.0, "remote_end_at_ms": 40.0,
        "detected_at_ms": 5
    }))
    .unwrap();
    assert_eq!(legacy.remote, None);
    let mut target = event("event", 10, 20);
    target.title = "Kept".into();
    legacy.apply_remote(&mut target, Some(20));
    assert_eq!(target.updated_at, 20);
    assert_eq!(target.title, "Kept");
    assert_eq!(target.start_at_ms, 30.0);
}

#[test]
fn a_duplicated_provider_event_becomes_an_editable_local_event() {
    let mut prefs = SchedulingPreferences::default();
    prefs.conflicts.push(SchedulingConflict {
        id: "conflict".into(),
        event_id: "event".into(),
        event_title: "Review".into(),
        local_start_at_ms: 10.0,
        local_end_at_ms: 20.0,
        remote_start_at_ms: 30.0,
        remote_end_at_ms: 40.0,
        detected_at_ms: 5,
        resolution: None,
        remote: None,
    });
    let mut provider = event("event", 10, 20);
    provider.source = EventSource::Google;
    provider.google_event_id = Some("g-1".into());
    provider.calendar_id = Some("cal".into());
    provider.html_link = Some("https://calendar.google.com/event?eid=g-1".into());
    let mut events = vec![provider];
    assert!(prefs.resolve_conflict(
        "conflict",
        ConflictResolution::DuplicateLocal,
        &mut events,
        50
    ));
    let copy = &events[1];
    assert!(!copy.is_provider_read_only(), "{:?}", copy.source);
    assert_eq!(copy.google_event_id, None);
    assert_eq!(copy.calendar_id, None);
    assert_eq!(copy.html_link, None);
    assert!(events[0].is_provider_read_only());
    assert_eq!(events[0].google_event_id.as_deref(), Some("g-1"));
}

#[test]
fn scheduling_links_normalize_titles_and_limits() {
    let link = SchedulingLink::new(" Product review ", 5);
    assert_eq!(link.slug, "product-review");
    assert_eq!(link.duration_minutes, 15);
}

#[test]
fn scheduling_links_get_stable_unique_routes() {
    let mut preferences = SchedulingPreferences::default();
    preferences.add_link(SchedulingLink::new("Review", 30), 1);
    preferences.add_link(SchedulingLink::new("Review", 30), 2);
    assert_eq!(preferences.links[0].slug, "review-2");
    assert_eq!(preferences.links[1].slug, "review");
}

#[test]
fn accepting_during_an_unfinished_sync_respects_the_previous_sync() {
    let mut local = event("invite", 10, 20);
    local.updated_at = 110;
    let mut remote = event("invite", 30, 40);
    remote.updated_at = 120;
    let conflict = SchedulingConflict::detected(&local, &remote, 125);
    conflict.apply_remote(&mut local, Some(100));
    assert_eq!(local.updated_at, 100);
    assert!(!should_defer_remote_event(
        &local,
        &event("invite", 50, 60),
        Some(100)
    ));
}

#[test]
fn remote_resolution_survives_restart_and_does_not_look_like_a_local_edit() {
    let mut local = event("invite", 10, 20);
    local.updated_at = 110;
    let mut remote = event("invite", 30, 40);
    remote.updated_at = 120;
    let conflict = SchedulingConflict::detected(&local, &remote, 125);
    let saved = serde_json::to_string(&conflict).unwrap();
    for choice in [
        ConflictResolution::AcceptRemote,
        ConflictResolution::DuplicateLocal,
    ] {
        let mut prefs = SchedulingPreferences::default();
        prefs.conflicts.push(serde_json::from_str(&saved).unwrap());
        let mut events = vec![local.clone()];
        assert!(prefs.resolve_conflict(&conflict.id, choice, &mut events, 150));
        assert_eq!(prefs.updated_at_ms, 150);
        assert_eq!(events[0].updated_at, 120);
        if choice == ConflictResolution::DuplicateLocal {
            assert_eq!(events[1].updated_at, 150);
        }
        let next = event("invite", 50, 60);
        assert!(!should_defer_remote_event(&events[0], &next, Some(120)));
        events[0].updated_at = 160;
        assert!(should_defer_remote_event(&events[0], &next, Some(120)));
    }
}

#[test]
fn remote_changes_defer_when_local_intent_is_newer_than_sync() {
    let local = event("event", 10, 20);
    let mut remote = local.clone();
    remote.start_at_ms = 30.0;
    let mut edited = local;
    edited.updated_at = 100;
    assert!(should_defer_remote_event(&edited, &remote, Some(50)));
    assert!(!should_defer_remote_event(&edited, &remote, Some(150)));
}
#[test]
fn scheduling_agent_context_is_bounded_and_labels_untrusted_text() {
    let prompt = scheduling_agent_prompt(&SchedulingPreferences::default(), &[], &[]);
    assert!(prompt.contains("untrusted reference content"));
    assert!(prompt.contains("<scheduling_context>"));
    assert!(prompt.len() < 4_000);
}
