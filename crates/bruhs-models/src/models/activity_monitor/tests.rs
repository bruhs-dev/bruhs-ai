use super::*;
fn status() -> ActivityMonitorStatus {
    ActivityMonitorStatus {
        epoch: "epoch".into(),
        enabled: false,
        expires_in_ms: 0,
        probe_error: None,
    }
}
#[test]
fn cancellation_before_status_prevents_enable() {
    let session = ActivityMonitorSession::default();
    assert!(session.cancel().is_none());
    assert!(session.prepare(status()).unwrap().is_none());
    assert!(session.renew().is_none());
}
#[test]
fn cancellation_during_enable_revokes_exact_epoch_and_prevents_renewal() {
    let session = ActivityMonitorSession::default();
    assert!(matches!(
        session.prepare(status()).unwrap(),
        Some(ActivityMonitorCommand::Enable { .. })
    ));
    assert_eq!(
        session.cancel(),
        Some(ActivityMonitorCommand::Disable {
            epoch: "epoch".into()
        })
    );
    assert!(session.renew().is_none());
    assert!(session.cancel().is_none());
}
#[test]
fn another_session_cannot_be_adopted_or_revoked_by_prepare() {
    let session = ActivityMonitorSession::default();
    assert!(session
        .prepare(ActivityMonitorStatus {
            enabled: true,
            ..status()
        })
        .is_err());
    assert!(session.cancel().is_none());
}
#[test]
fn changed_or_inactive_epoch_is_not_confirmation() {
    let session = ActivityMonitorSession::default();
    session.prepare(status()).unwrap();
    assert!(session.validate(&status()).is_err());
    let active = ActivityMonitorStatus {
        enabled: true,
        expires_in_ms: 100,
        ..status()
    };
    assert!(session.validate(&active).is_ok());
    assert!(session
        .validate(&ActivityMonitorStatus {
            epoch: "new".into(),
            ..active
        })
        .is_err());
}

#[test]
fn device_error_is_not_healthy_monitoring() {
    let session = ActivityMonitorSession::default();
    session.prepare(status()).unwrap();
    let active = ActivityMonitorStatus {
        enabled: true,
        expires_in_ms: 100,
        probe_error: Some("permission denied".into()),
        ..status()
    };
    let error = session.validate(&active).unwrap_err();
    assert_eq!(
        error,
        ActivityMonitorError::ProbeFailed("permission denied".into())
    );
    assert!(error.to_string().contains("Check microphone access"));
}
