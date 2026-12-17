use candidate::{
    locally_edited, meetings_hub::MeetingsHub, scheduling::SchedulingConflict, CalendarEvent,
};

fn event(id: u32, title: &str, updated_at: i64) -> CalendarEvent {
    CalendarEvent {
        id,
        calendar_id: id + 10,
        title: title.into(),
        notes: Some(title.into()),
        start_at_ms: 10,
        end_at_ms: 20,
        created_at: 7,
        updated_at,
    }
}

fn hub() -> MeetingsHub {
    MeetingsHub {
        google_events: vec![event(1, "Other", 88), event(2, "Local", 110)],
        completed_syncs: [(11, 33), (12, 100)].into(),
        search_revision: 6,
    }
}

fn incoming(stamp: i64) -> SchedulingConflict {
    let mut remote = event(2, "Remote", stamp);
    remote.start_at_ms = 30;
    remote.end_at_ms = 40;
    remote.notes = None;
    SchedulingConflict::detected(&remote)
}

#[no_mangle]
pub extern "C" fn unfinished_sync() -> bool {
    let mut h = hub();
    h.accept_remote_event(&incoming(120), 150);
    let current = &h.google_events[1];
    current.updated_at == 100 && !locally_edited(current, 100) && h.completed_syncs[&12] == 100
}

#[no_mangle]
pub extern "C" fn provider_stamp() -> bool {
    let mut h = hub();
    h.accept_remote_event(&incoming(71), 200);
    if h.google_events[1].updated_at != 71 {
        return false;
    }
    h.completed_syncs.clear();
    h.accept_remote_event(&incoming(125), 201);
    h.google_events[1].updated_at == 125
}

#[no_mangle]
pub extern "C" fn legacy_conflict() -> bool {
    let mut h = hub();
    let mut conflict = incoming(125);
    conflict.remote = None;
    h.accept_remote_event(&conflict, 151);
    if h.google_events[1].updated_at != 100 {
        return false;
    }
    h.completed_syncs.clear();
    h.accept_remote_event(&conflict, 152);
    h.google_events[1].updated_at == 7 && h.google_events[1].title == "Local"
}

#[no_mangle]
pub extern "C" fn refresh_search() -> bool {
    let mut h = hub();
    h.accept_remote_event(&incoming(95), 180);
    h.search_revision == 7
}

#[no_mangle]
pub extern "C" fn apply_fields() -> bool {
    let mut h = hub();
    h.accept_remote_event(&incoming(120), 151);
    let e = &h.google_events[1];
    h.google_events[0] == event(1, "Other", 88)
        && e.title == "Remote"
        && e.notes.is_none()
        && e.start_at_ms == 30
        && e.end_at_ms == 40
        && e.created_at == 7
}

#[no_mangle]
pub extern "C" fn unknown_event() -> bool {
    let mut h = hub();
    let before = h.google_events.clone();
    h.accept_remote_event(&SchedulingConflict::detected(&event(99, "Unknown", 50)), 80);
    h.search_revision == 6 && h.google_events == before
}
