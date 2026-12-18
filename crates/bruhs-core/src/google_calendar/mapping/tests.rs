use super::*;
use crate::google_calendar::client::{
    RawAttendee, RawConferenceData, RawConferenceSolution, RawEntryPoint, RawEvent, RawEventTime,
};

fn fixture(id: &str) -> RawEvent {
    RawEvent {
        id: id.into(),
        status: Some("confirmed".into()),
        summary: Some("Sync".into()),
        description: None,
        location: None,
        html_link: Some("https://calendar.google.com/event?eid=x".into()),
        recurring_event_id: None,
        start: Some(RawEventTime {
            date_time: Some("2026-05-15T09:00:00-07:00".into()),
            date: None,
        }),
        end: Some(RawEventTime {
            date_time: Some("2026-05-15T10:00:00-07:00".into()),
            date: None,
        }),
        attendees: vec![],
        organizer: None,
        conference_data: None,
    }
}

#[test]
fn cancelled_event_classifies_as_delete() {
    let raw = RawEvent {
        id: "evt-1".into(),
        status: Some("cancelled".into()),
        ..fixture("evt-1")
    };
    let got = classify(&raw, None, 1_700_000_000_000).unwrap();
    assert_eq!(
        got,
        ClassifiedEvent::Delete {
            google_event_id: "evt-1".into()
        }
    );
}

#[test]
fn confirmed_event_classifies_as_upsert_with_source_google() {
    let raw = fixture("evt-1");
    let got = classify(&raw, Some("cal-local"), 1_700_000_000_000).unwrap();
    match got {
        ClassifiedEvent::Upsert(ev) => {
            assert_eq!(ev.google_event_id.as_deref(), Some("evt-1"));
            assert_eq!(ev.source, EventSource::Google);
            assert_eq!(ev.calendar_id.as_deref(), Some("cal-local"));
            assert_eq!(ev.title, "Sync");
            assert!(!ev.all_day);
            assert_eq!(
                ev.html_link.as_deref(),
                Some("https://calendar.google.com/event?eid=x")
            );
        }
        other => panic!("expected Upsert, got {other:?}"),
    }
}

#[test]
fn all_day_event_via_date_field() {
    let raw = RawEvent {
        start: Some(RawEventTime {
            date_time: None,
            date: Some("2026-05-15".into()),
        }),
        end: Some(RawEventTime {
            date_time: None,
            date: Some("2026-05-16".into()),
        }),
        ..fixture("evt-day")
    };
    let got = classify(&raw, None, 1_700_000_000_000).unwrap();
    match got {
        ClassifiedEvent::Upsert(ev) => {
            assert!(ev.all_day);
        }
        _ => panic!("expected upsert"),
    }
}

#[test]
fn malformed_event_returns_error() {
    let raw = RawEvent {
        start: None,
        ..fixture("evt-bad")
    };
    let err = classify(&raw, None, 1_700_000_000_000).unwrap_err();
    assert_eq!(err, ClassifyError::NoStart("evt-bad".into()));
    assert_eq!(err.to_string(), "event evt-bad has no start");
}

#[test]
fn attendees_response_status_maps() {
    let raw = RawEvent {
        attendees: vec![
            RawAttendee {
                email: Some("a@b.c".into()),
                display_name: None,
                response_status: Some("accepted".into()),
                organizer: false,
                self_: true,
                optional: false,
            },
            RawAttendee {
                email: Some("d@e.f".into()),
                display_name: None,
                response_status: Some("declined".into()),
                organizer: false,
                self_: false,
                optional: true,
            },
        ],
        ..fixture("evt-1")
    };
    let got = classify(&raw, None, 1_700_000_000_000).unwrap();
    let ev = match got {
        ClassifiedEvent::Upsert(ev) => ev,
        _ => panic!(),
    };
    assert_eq!(ev.attendees.len(), 2);
    assert_eq!(ev.attendees[0].response_status, AttendeeResponse::Accepted);
    assert!(ev.attendees[0].self_);
    assert_eq!(ev.attendees[1].response_status, AttendeeResponse::Declined);
    assert!(ev.attendees[1].optional);
}

#[test]
fn conference_data_meet_extracted() {
    let raw = RawEvent {
        conference_data: Some(RawConferenceData {
            conference_solution: Some(RawConferenceSolution {
                name: Some("Google Meet".into()),
            }),
            entry_points: vec![RawEntryPoint {
                entry_point_type: Some("video".into()),
                uri: Some("https://meet.google.com/abc-def-ghi".into()),
            }],
        }),
        ..fixture("evt-1")
    };
    let got = classify(&raw, None, 1_700_000_000_000).unwrap();
    let ev = match got {
        ClassifiedEvent::Upsert(ev) => ev,
        _ => panic!(),
    };
    let cf = ev.conferencing.unwrap();
    assert_eq!(cf.provider, "google_meet");
    assert!(cf.url.contains("meet.google.com"));
}
