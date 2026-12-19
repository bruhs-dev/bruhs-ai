use super::*;

#[test]
fn appview_meetings_as_str() {
    assert_eq!(AppView::Meetings.as_str(), "meetings");
}

#[test]
fn appview_meetings_roundtrip() {
    let v = AppView::Meetings;
    let json = serde_json::to_string(&v).unwrap();
    let back: AppView = serde_json::from_str(&json).unwrap();
    assert_eq!(v, back);
}

#[test]
fn appview_meeting_detail_roundtrip() {
    let v = AppView::MeetingDetail {
        meeting_id: "abc-123".into(),
    };
    let json = serde_json::to_string(&v).unwrap();
    let back: AppView = serde_json::from_str(&json).unwrap();
    assert_eq!(v, back);
}

#[test]
fn appview_search_as_str() {
    assert_eq!(AppView::Search.as_str(), "search");
}

#[test]
fn appview_inbox_routes_have_stable_names() {
    assert_eq!(AppView::Inbox.as_str(), "inbox");
    assert_eq!(
        AppView::ConversationDetail {
            conversation_id: "conversation-1".to_string(),
        }
        .as_str(),
        "conversation_detail"
    );
}

#[test]
fn appview_settings_as_str() {
    assert_eq!(AppView::Settings.as_str(), "settings");
}

#[test]
fn every_view_reads_back_from_its_route() {
    let views = [
        AppView::Inbox,
        AppView::Knowledge,
        AppView::Chat,
        AppView::Tasks,
        AppView::Calendar,
        AppView::Life,
        AppView::LinkedProjectThread {
            host: crate::Uuid::nil(),
            thread: crate::ids::ThreadId::try_from("linked-conversation").unwrap(),
        },
        AppView::LinkedTaskThread {
            host: crate::Uuid::nil(),
            task: "reviews/daily".into(),
            thread: crate::ids::ThreadId::try_from("host-review").unwrap(),
        },
        AppView::Automations,
        AppView::Crew,
        AppView::Workbench,
        AppView::Whiteboards { board_id: None },
        AppView::Whiteboards {
            board_id: Some("0f8fad5b-d9cb-469f-a165-70867728950e".into()),
        },
        AppView::Meetings,
        AppView::People,
        AppView::Usage,
        AppView::Settings,
        AppView::MeetingDetail {
            meeting_id: "m-1".into(),
        },
        AppView::MeetingNoteDetail {
            note_id: "note 1/ä".into(),
        },
        AppView::DocumentDetail {
            document_id: "d-1".into(),
        },
        AppView::ConversationDetail {
            conversation_id: "c-1".into(),
        },
        AppView::Booking {
            slug: "intro".into(),
        },
        AppView::ClipDetail {
            clip_id: "clip-1".into(),
        },
        AppView::Search,
        AppView::Terminal,
        AppView::Bruh {
            agent_id: "bruh 1/ä".into(),
        },
        AppView::Room {
            room_id: "room 1/ä".into(),
        },
    ];
    for view in views {
        assert_eq!(AppView::from_route(&view.route()), Some(view.clone()));
        assert_eq!(
            AppView::from_route(&format!("#{}", view.route())),
            Some(view)
        );
    }
    assert_eq!(
        AppView::MeetingNoteDetail {
            note_id: "note 1/ä".into()
        }
        .route(),
        "/meeting-notes/note%201%2F%C3%A4"
    );
    assert_eq!(
        AppView::Bruh {
            agent_id: "b1".into()
        }
        .route(),
        "/bruhs/b1"
    );
    assert_eq!(AppView::from_route("/bruhs/"), None);
    assert_eq!(
        AppView::Room {
            room_id: "r1".into()
        }
        .route(),
        "/rooms/r1"
    );
    assert_eq!(AppView::from_route("/rooms/"), None);
}

#[test]
fn crew_and_linked_pages_belong_to_their_apps() {
    for view in [
        AppView::Bruh {
            agent_id: "b1".into(),
        },
        AppView::Room {
            room_id: "r1".into(),
        },
    ] {
        assert_eq!(view.app_destination(), AppView::Crew);
    }
    assert_eq!(
        AppView::LinkedProjectThread {
            host: crate::Uuid::nil(),
            thread: crate::ids::ThreadId::try_from("t").unwrap(),
        }
        .app_destination(),
        AppView::Chat
    );
    assert_eq!(AppView::from_route("/crew"), Some(AppView::Crew));
}

#[test]
fn unknown_or_invalid_routes_name_no_view() {
    assert_eq!(AppView::from_route("#thread/abc"), Some(AppView::Chat));
    assert_eq!(AppView::from_route("#thread/"), None);
    assert_eq!(AppView::from_route("/whiteboards/not-a-uuid"), None);
    assert_eq!(AppView::from_route("/meeting-notes/%20"), None);
    assert_eq!(AppView::from_route("/inbox/"), None);
    assert_eq!(AppView::from_route("today"), None);
    assert_eq!(AppView::from_route("/nowhere"), None);
}
