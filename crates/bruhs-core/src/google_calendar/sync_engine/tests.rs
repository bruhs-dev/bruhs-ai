use super::*;
use bruhs_models::CalendarSyncEvent;

fn engine() -> SyncEngine {
    SyncEngine::new(
        TokenStore::in_memory(),
        CalendarFiles::at(std::env::temp_dir().join("bruhs-unused")),
    )
}

#[tokio::test]
async fn subscribe_then_emit_receives() {
    let engine = engine();
    let mut rx = engine.subscribe();
    assert!(engine.emit(CalendarSyncEvent::SyncStarted {
        at_ms: 1.0,
        account: None,
    }));
    let got = rx.recv().await.unwrap();
    assert!(matches!(got, CalendarSyncEvent::SyncStarted { .. }));
}

#[tokio::test]
async fn emit_with_no_subscribers_reports_undelivered() {
    let engine = engine();
    assert!(!engine.emit(CalendarSyncEvent::Disconnected { account: None }));
}

#[tokio::test]
async fn force_sync_signals_handle() {
    let engine = engine();
    engine.force_sync();
    engine.force.notified().await;
}
