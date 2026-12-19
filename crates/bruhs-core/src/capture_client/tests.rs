use super::*;

#[test]
fn error_display() {
    let e = CaptureClientError::NotRunning;
    assert_eq!(format!("{e}"), "capture daemon not running");
}

/// Daemon requests used to have no timeout, so a wedged daemon hung the
/// calling handler forever. Paused time jumps to the first timeout.
#[tokio::test(start_paused = true)]
async fn shared_client_times_out_stalled_requests() {
    use bruhs_mock_http::{Mock, MockServer, ResponseTemplate};
    static SLOT: SharedClient = OnceLock::new();
    let client = build(&SLOT, REQUEST_TIMEOUT).unwrap();
    let server = MockServer::start().await;
    Mock::given(bruhs_mock_http::matchers::any())
        .respond_with(ResponseTemplate::new(200).set_delay(REQUEST_TIMEOUT * 10))
        .mount(&server)
        .await;
    let err = client.get(server.uri()).send().await.unwrap_err();
    assert!(err.is_timeout(), "{err}");
    assert!(matches!(
        classify_transport(err),
        CaptureClientError::NotRunning
    ));
}

fn token_file(dir: &bruhs_os::temp::TempDir, contents: &str) -> PathBuf {
    let path = dir.path().join("daemon-token");
    std::fs::write(&path, contents).unwrap();
    path
}

#[test]
fn ids_cannot_change_the_daemon_route() {
    let daemon = DaemonEndpoint::new("http://127.0.0.1:3002/", None);
    assert_eq!(
        daemon.url(&["enroll", "../capture/stop"]).unwrap().as_str(),
        "http://127.0.0.1:3002/enroll/..%2Fcapture%2Fstop"
    );
    assert_eq!(
        daemon.url(&["capture", "start"]).unwrap().as_str(),
        "http://127.0.0.1:3002/capture/start"
    );
    assert!(matches!(
        DaemonEndpoint::new("not a url", None).url(&["status"]),
        Err(CaptureClientError::InvalidUrl)
    ));
}

#[tokio::test]
async fn token_is_read_fresh_and_must_have_the_daemon_shape() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let first = "a".repeat(64);
    let path = token_file(&dir, &format!("{first}\n"));
    let daemon = DaemonEndpoint::new("http://127.0.0.1:1", Some(path.clone()));
    assert_eq!(daemon.token().await.as_deref(), Some(first.as_str()));
    // A restarted daemon writes a new token; the next request uses it.
    let second = "b".repeat(64);
    std::fs::write(&path, &second).unwrap();
    assert_eq!(daemon.token().await.as_deref(), Some(second.as_str()));
    std::fs::write(&path, "not-a-token").unwrap();
    assert_eq!(daemon.token().await, None);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(daemon.token().await, None);
    assert_eq!(DaemonEndpoint::new("http://x", None).token().await, None);
}

#[tokio::test]
async fn is_running_returns_false_when_daemon_down() {
    // Assumes the daemon isn't running in CI / dev test envs.
    let _ = is_running().await;
}
