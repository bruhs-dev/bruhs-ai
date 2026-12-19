use super::*;

#[test]
fn legacy_meeting_preferences_keep_models_and_default_to_on_device() {
    let prefs: MeetingPrefs =
        serde_json::from_str(r#"{"whisper_model":"small_en","live_whisper_model":"tiny_en"}"#)
            .unwrap();
    assert_eq!(prefs.whisper_model, WhisperModel::SmallEn);
    assert_eq!(prefs.live_whisper_model, WhisperModel::TinyEn);
    assert_eq!(
        prefs.transcription.provider,
        bruhs_models::TranscriptionProvider::LocalWhisper
    );
}

/// The meetings stream retries for as long as the server is down. A
/// live meeting losing a connection it had is announced once; failed
/// retries, a server that never answered, and an idle hub stay quiet.
#[gpui::test]
fn a_dropped_stream_is_announced_once_and_only_during_a_live_meeting(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext as _;
    let runtime = Arc::new(Runtime::new().unwrap());
    let hub = cx.new(|cx| {
        MeetingsHub::new(
            ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap(),
            runtime,
            MeetingPrefs::default(),
            cx,
        )
    });
    hub.update(cx, |hub, cx| {
        hub.notice = None;
        hub.server_online = false;
        hub.meetings_stream_disconnected(cx);
        assert!(hub.notice.is_none(), "the server never answered");

        hub.server_online = true;
        hub.meetings_stream_disconnected(cx);
        assert!(hub.notice.is_none(), "no meeting is recording");
        assert!(!hub.server_online);

        let meeting = Meeting::new("Standup", EpochMs::now().as_f64());
        hub.live_meeting_id = Some(meeting.id.clone());
        hub.meetings.push(meeting);
        hub.server_online = true;
        hub.meetings_stream_disconnected(cx);
        assert_eq!(
            hub.notice.as_ref().map(|notice| notice.message.as_str()),
            Some(STREAM_DISCONNECTED_NOTICE)
        );

        hub.notice = None;
        hub.meetings_stream_disconnected(cx);
        assert!(hub.notice.is_none(), "a failed retry is not news");

        // The notice stays through the outage and goes when the stream
        // opens again, like web's banner.
        hub.server_online = true;
        hub.meetings_stream_disconnected(cx);
        assert!(hub.notice.is_some());
        // `MeetingEvent::StreamOpened` starts here (then refreshes over
        // the network, which this test cannot run).
        hub.meetings_stream_reopened(cx);
        assert!(hub.notice.is_none(), "reconnecting clears the notice");
    });
}

#[gpui::test]
fn a_server_that_answers_with_an_error_is_not_offline(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    let runtime = Arc::new(Runtime::new().unwrap());
    let hub = cx.new(|cx| {
        MeetingsHub::new(
            ServerClient::new("http://127.0.0.1:9", "http://127.0.0.1:9").unwrap(),
            runtime,
            MeetingPrefs::default(),
            cx,
        )
    });
    hub.update(cx, |hub, _| {
        hub.server_online = false;
        hub.note_request_failure(&ServerError::Status {
            request: "GET /api/meetings".into(),
            code: reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            body: String::new(),
        });
        assert!(hub.server_online);
    });
}

#[test]
fn a_meeting_whose_capture_never_started_is_stopped() {
    let meeting = Meeting::new("Standup", 1_000.0);
    let ended = stopped_locally(meeting, 2_000.0);
    assert_eq!(ended.status, MeetingStatus::Ended);
    assert_eq!(ended.ended_at_ms, Some(2_000.0));
}
use bruhs_models::{AttendeeResponse, EventAttendee};

fn make_event(id: &str, start: f64, end: f64, attendees: usize) -> CalendarEvent {
    CalendarEvent {
        id: id.into(),
        title: "Sync".into(),
        start_at_ms: start,
        end_at_ms: end,
        all_day: false,
        color: None,
        notes: None,
        created_at: 0,
        updated_at: 0,
        source: EventSource::Google,
        google_event_id: Some(id.into()),
        calendar_id: None,
        attendees: (0..attendees)
            .map(|i| EventAttendee {
                email: format!("a{i}@x"),
                display_name: None,
                response_status: AttendeeResponse::NeedsAction,
                organizer: false,
                self_: false,
                optional: false,
            })
            .collect(),
        organizer: None,
        location: None,
        conferencing: None,
        recurring_event_id: None,
        html_link: None,
    }
}

fn settings() -> AutoRecordSettings {
    AutoRecordSettings {
        enabled: true,
        min_attendees: 2,
        stop_delay_secs: 60,
        prompt_before_starting: true,
        audio_driven_enabled: false,
    }
}

#[test]
fn decide_prompts_for_a_live_event_and_idles_when_gated() {
    let events = [make_event("e-1", 100.0, 1000.0, 3)];
    let cfg = settings();
    let none = HashSet::new();
    let base = TickInput {
        now_ms: 500.0,
        settings: &cfg,
        capture_running: true,
        events: &events,
        meetings: &[],
        live_meeting_id: None,
        pending: None,
        suppressed: &none,
        session_skipped: &none,
        in_flight: false,
    };
    assert!(matches!(decide(&base), AutoRecordDecision::Prompt(_)));
    let no_daemon = TickInput {
        capture_running: false,
        ..base
    };
    assert_eq!(decide(&no_daemon), AutoRecordDecision::Idle);
    let mut silent = settings();
    silent.prompt_before_starting = false;
    let auto = TickInput {
        settings: &silent,
        ..base
    };
    assert!(matches!(decide(&auto), AutoRecordDecision::AutoStart(_)));
}

#[test]
fn decide_auto_stops_after_the_event_plus_delay() {
    let events = [make_event("g-1", 0.0, 1000.0, 2)];
    let mut meeting = Meeting::new("Sync", 0.0);
    meeting.calendar_event_id = Some("g-1".into());
    let meetings = [meeting];
    let cfg = settings();
    let none = HashSet::new();
    let input = TickInput {
        now_ms: 61_000.0,
        settings: &cfg,
        capture_running: true,
        events: &events,
        meetings: &meetings,
        live_meeting_id: Some(meetings[0].id.as_str()),
        pending: None,
        suppressed: &none,
        session_skipped: &none,
        in_flight: false,
    };
    assert!(matches!(
        decide(&input),
        AutoRecordDecision::AutoStop { .. }
    ));
    let early = TickInput {
        now_ms: 60_999.0,
        ..input
    };
    assert_eq!(decide(&early), AutoRecordDecision::Idle);
}

#[test]
fn suppressed_and_recorded_events_are_not_candidates() {
    let event = make_event("g-1", 100.0, 1000.0, 3);
    let cfg = settings();
    let mut suppressed = HashSet::new();
    suppressed.insert("g-1".to_string());
    assert!(!is_auto_start_candidate(
        &event,
        500.0,
        &cfg,
        &[],
        &suppressed,
        &HashSet::new()
    ));
    let mut prior = Meeting::new("Sync", 0.0);
    prior.calendar_event_id = Some("g-1".into());
    assert!(!is_auto_start_candidate(
        &event,
        500.0,
        &cfg,
        &[prior],
        &HashSet::new(),
        &HashSet::new()
    ));
    assert!(!is_auto_start_candidate(
        &make_event("g-2", 100.0, 1000.0, 1),
        500.0,
        &cfg,
        &[],
        &HashSet::new(),
        &HashSet::new()
    ));
}

#[test]
fn snippets_centre_the_match_and_stay_on_char_boundaries() {
    let (snippet, s, e) = build_snippet("the quick brown fox jumps", "brown", 4);
    assert_eq!(snippet, "ick brown fox");
    assert_eq!(&snippet[s..e], "brown");
    let (snippet, s, e) = build_snippet("héllo wörld", "wörld", 2);
    assert_eq!(&snippet[s..e], "wörld");
}

fn seg(meeting: &str, text: &str) -> TranscriptSegment {
    TranscriptSegment {
        id: format!("{meeting}-{}", text.len()),
        meeting_id: meeting.into(),
        speaker_id: Some("me".into()),
        start_ms: 0,
        end_ms: 1,
        text: text.into(),
        confidence: 1.0,
        partial: false,
        speaker_confidence: None,
    }
}

#[test]
fn search_is_case_insensitive_grouped_and_capped() {
    let mut map = BTreeMap::new();
    map.insert(
        "m1".to_string(),
        vec![seg("m1", "Ship the Flag"), seg("m1", "no")],
    );
    map.insert("m2".to_string(), vec![seg("m2", "flag day")]);
    let hits = search_segments(&map, "FLAG", 50);
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].meeting_id, "m1");
    assert_eq!(search_segments(&map, "flag", 1).len(), 1);
    assert!(search_segments(&map, "  ", 50).is_empty());
}

#[test]
fn grouping_and_formatting_match_web() {
    let mut a = seg("m", "one");
    a.speaker_id = Some("me".into());
    let mut b = seg("m", "two");
    b.speaker_id = Some("me".into());
    let mut c = seg("m", "three");
    c.speaker_id = Some("them".into());
    let groups = group_by_speaker(&[a, b, c]);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].1.len(), 2);
    assert_eq!(format_duration(3_723_000.0), "1h 2m");
    assert_eq!(format_duration(65_000.0), "1m 5s");
    assert_eq!(format_elapsed(3_723_000.0), "01:02:03");
    assert_eq!(format_elapsed(65_000.0), "01:05");
    assert_eq!(
        summary_preview("First sentence. Second.", 80),
        "First sentence."
    );
    assert_eq!(summary_preview("A very long first sentence", 6), "A very…");
}

#[test]
fn google_event_upsert_replaces_by_google_id() {
    let mut list = vec![make_event("g-1", 0.0, 1.0, 0)];
    let mut updated = make_event("g-1", 5.0, 6.0, 0);
    updated.title = "New".into();
    upsert_google_event(&mut list, &[], updated);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].title, "New");
    upsert_google_event(&mut list, &[], make_event("g-2", 0.0, 1.0, 0));
    assert_eq!(list.len(), 2);
}

fn in_calendar(google_id: &str, calendar: &str) -> CalendarEvent {
    CalendarEvent {
        calendar_id: Some(calendar.into()),
        ..make_event(google_id, 0.0, 1.0, 0)
    }
}

fn account_calendar(id: &str, account: Option<&str>) -> Calendar {
    Calendar {
        id: id.into(),
        account: account.map(str::to_owned),
        ..Calendar::new_google("primary", id, true)
    }
}

/// Two accounts' "primary" calendars with the same invitation keep a
/// copy each; a further account's stand-in calendar id
/// (`primary:{key}`) resolves to that account.
#[test]
fn google_events_are_keyed_by_calendar_within_each_account() {
    let calendars = vec![
        account_calendar("home", None),
        account_calendar("work", Some("aaaaaaaaaaaaaaaa")),
    ];
    let mut list = Vec::new();
    upsert_google_event(&mut list, &calendars, in_calendar("g", "home"));
    upsert_google_event(&mut list, &calendars, in_calendar("g", "work"));
    assert_eq!(list.len(), 2);
    assert_eq!(
        google_account_of_calendar(&calendars, Some("primary:bbbbbbbbbbbbbbbb")),
        "bbbbbbbbbbbbbbbb"
    );
    assert_eq!(
        google_account_of_calendar(&calendars, Some("primary")),
        "default"
    );
    // A copy saved under the work account's stand-in id is replaced by
    // the same account's real calendar, not doubled.
    let mut saved = vec![in_calendar("s", "primary:aaaaaaaaaaaaaaaa")];
    upsert_google_event(&mut saved, &calendars, in_calendar("s", "work"));
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].calendar_id.as_deref(), Some("work"));

    delete_google_event(&mut list, &calendars, "g", Some("work"));
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].calendar_id.as_deref(), Some("home"));
    delete_google_event(&mut list, &calendars, "g", None);
    assert!(list.is_empty());
}

#[test]
fn a_calendar_refresh_replaces_only_its_accounts_calendars() {
    let mut calendars = vec![
        account_calendar("home", None),
        account_calendar("work", Some("aaaaaaaaaaaaaaaa")),
    ];
    merge_google_calendars(
        &mut calendars,
        vec![account_calendar("work-2", None)],
        Some("aaaaaaaaaaaaaaaa"),
    );
    let ids: Vec<(&str, Option<&str>)> = calendars
        .iter()
        .map(|c| (c.id.as_str(), c.account.as_deref()))
        .collect();
    assert_eq!(
        ids,
        vec![("home", None), ("work-2", Some("aaaaaaaaaaaaaaaa"))]
    );
    // An older server's list replaces everything.
    merge_google_calendars(&mut calendars, vec![account_calendar("only", None)], None);
    assert_eq!(calendars.len(), 1);
}

#[test]
fn polling_notices_an_added_account_or_a_new_sync() {
    let state = |account: &str, synced: Option<i64>| GoogleCalendarSyncState {
        last_synced_at: synced,
        ..GoogleCalendarSyncState::connected(None).with_account(account)
    };
    let before = vec![("default".to_owned(), Some(5))];
    assert!(!google_accounts_changed(
        &before,
        &[state("default", Some(5))]
    ));
    assert!(google_accounts_changed(
        &before,
        &[state("default", Some(6))]
    ));
    assert!(google_accounts_changed(
        &before,
        &[state("default", Some(5)), state("aaaaaaaaaaaaaaaa", None)]
    ));
    assert!(google_accounts_changed(&[], &[state("default", None)]));
}
