use super::*;
use bruhs_core::google_calendar::{
    cursor::CalendarFiles, tokens::TokenStore, GoogleCalendarHandle,
};
use bruhs_models::{Calendar, EventSource};
use futures_util::StreamExt;

/// A lagged subscriber has lost events for good unless the engine
/// replays them; it used to get a bogus `Disconnected` instead.
#[tokio::test]
async fn lagged_subscriber_requests_a_full_resync() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    let files = CalendarFiles::at(tmp.path());
    files
        .merge_calendars(|_| {
            vec![Calendar {
                id: "one".into(),
                source: EventSource::Google,
                provider_id: Some("one".into()),
                name: "One".into(),
                color: None,
                sync_enabled: false,
                primary: false,
                last_synced_at: None,
                account: None,
            }]
        })
        .await
        .unwrap();
    let app = AppState::builder()
        .google_calendar(Arc::new(GoogleCalendarHandle::new(
            None,
            TokenStore::in_memory(),
            files,
        )))
        .build();
    let state = Arc::new(app);

    let mut stream = std::pin::pin!(event_stream(state.clone()));
    // Handshake frame; the receiver is now subscribed.
    assert!(stream.next().await.is_some());
    // Overflow the 256-event broadcast buffer without reading.
    for i in 0..300 {
        state
            .google_calendar()
            .patch_calendar("one", i % 2 == 0)
            .await
            .unwrap();
    }
    assert!(!state.google_calendar().full_sync_pending());
    // The next read hits the lag and asks for a replay, then keeps
    // streaming the events that are still buffered.
    assert!(stream.next().await.is_some());
    assert!(state.google_calendar().full_sync_pending());
}
