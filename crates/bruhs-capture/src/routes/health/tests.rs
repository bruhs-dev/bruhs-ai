use super::*;

#[tokio::test]
async fn health_names_the_daemon_and_its_build() {
    let Json(reply) = health().await;
    assert!(reply.ok);
    assert_eq!(reply.app, "bruhs-capture");
    assert_eq!(reply.build, env!("BRUHS_BUILD_COMMIT"));
}

#[tokio::test]
async fn status_reports_the_cached_permission() {
    let (_root, mut state) = crate::state::isolated_state();
    state.permission =
        crate::capture::PermissionCache::new(|| crate::capture::PermissionStatus::NotDetermined);
    let Json(reply) = status(State(Arc::new(state))).await;
    assert!(!reply.recording);
    assert_eq!(reply.system_audio_permission, "not_determined");
}
