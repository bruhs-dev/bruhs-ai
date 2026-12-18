use super::*;
use crate::meetings::MeetingRecords;
use crate::meetings::SqliteMeetingStore;

#[tokio::test]
async fn test_create_thread() {
    let state = AppState::new();

    let thread = state.create_thread("My Thread").await;
    assert_eq!(thread.title, "My Thread");
    assert!(thread.project_path.is_none() && thread.meeting_id.is_none());

    let threads = state.get_threads().await;
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].id, thread.id);
    assert_eq!(state.thread(&thread.id).await, Some(thread));
}

#[tokio::test]
async fn threads_list_oldest_first() {
    let state = AppState::new();
    let mut created = Vec::new();
    for title in ["a", "b", "c"] {
        created.push(state.create_thread(title).await);
    }
    let mut expected = created.clone();
    expected.sort_by(|a, b| (a.created_at, a.id.as_str()).cmp(&(b.created_at, b.id.as_str())));
    assert_eq!(state.get_threads().await, expected);
}

/// The JSON the server returns for a thread keeps the shape the old core
/// `Thread` had: integer times, `null` project fields, optional fields
/// omitted when unset.
#[tokio::test]
async fn thread_json_keeps_the_old_shape() {
    let state = AppState::new();
    let thread = state.create_thread("x").await;
    let json = serde_json::to_value(&thread).unwrap();
    let object = json.as_object().unwrap();
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "created_at",
            "id",
            "project_name",
            "project_path",
            "title",
            "updated_at"
        ]
    );
    assert!(json["created_at"].is_i64() && json["project_path"].is_null());
    let old = r#"{"id":"t-1","title":"x","project_path":null,"project_name":null,"created_at":1,"updated_at":2,"system_prompt":"p","meeting_id":"m-1"}"#;
    let back: Thread = serde_json::from_str(old).unwrap();
    assert_eq!(back.meeting_id.as_ref().map(MeetingId::as_str), Some("m-1"));
}

#[tokio::test]
async fn create_thread_for_meeting_links_meeting() {
    let state = AppState::new();
    let m = Meeting::new("Standup", 0.0);
    let mid = MeetingId::try_from(m.id.clone()).unwrap();
    state.meetings().create_meeting(m).await.unwrap();

    let thread = state.create_thread_for_meeting(&mid).await.unwrap();
    assert_eq!(thread.meeting_id.as_ref(), Some(&mid));
    assert!(thread
        .system_prompt
        .as_ref()
        .is_some_and(|prompt| prompt.contains("Standup")));

    let updated = state
        .meetings()
        .get_meeting(mid.as_str())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.thread_id.as_deref(), Some(thread.id.as_str()));

    let threads = state.get_threads().await;
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].id, thread.id);
}

#[tokio::test]
async fn create_thread_for_meeting_missing_returns_error() {
    let state = AppState::new();
    let err = state
        .create_thread_for_meeting(&MeetingId::try_from("ghost-id").unwrap())
        .await
        .unwrap_err();
    assert!(matches!(err, CreateThreadError::MeetingNotFound(_)));
    assert!(err.to_string().contains("ghost-id"));
}

/// When linking the meeting fails, no thread may be left behind.
#[tokio::test]
async fn a_failed_meeting_link_leaves_no_orphan_thread() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("meetings.sqlite3");
    let store = SqliteMeetingStore::open(&path).await.unwrap();
    let meeting = store
        .create_meeting(Meeting::new("Standup", 0.0))
        .await
        .unwrap();
    // Make every later meeting write fail.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse_meeting_writes BEFORE UPDATE ON meetings \
                 BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();
    let state = AppState::builder().meetings(Arc::new(store)).build();

    let mid = MeetingId::try_from(meeting.id).unwrap();
    let err = state.create_thread_for_meeting(&mid).await.unwrap_err();
    assert!(matches!(err, CreateThreadError::MeetingStore(_)), "{err}");
    assert!(state.get_threads().await.is_empty());
}

#[test]
fn meeting_prompt_lists_summary_and_transcript() {
    let mut meeting = Meeting::new("Standup", 0.0);
    meeting.summary = Some(bruhs_models::MeetingSummary {
        tldr: "Shipped it".into(),
        action_items: Vec::new(),
        decisions: vec!["Ship Friday".into()],
        topics: Vec::new(),
        generated_by: String::new(),
        generated_at: 0,
    });
    let prompt = build_meeting_chat_prompt(&meeting, &[]);
    assert!(prompt.contains("Meeting: Standup\n"));
    assert!(prompt.contains("\n## Summary\nShipped it\n"));
    assert!(prompt.contains("\n## Decisions\n- Ship Friday\n"));
    assert!(prompt.ends_with("\n## Transcript\n"));
}
