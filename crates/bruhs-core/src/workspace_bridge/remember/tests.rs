use super::*;
#[tokio::test]
async fn restarts_rotate_credentials_and_disable_retires_the_config() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let dir = root.path().join("profile");
    assert!(BridgeSession::start_remembered(&dir, true).is_err());
    let (session, _rx) = BridgeSession::start_remembered(&dir, false).unwrap();
    assert!(BridgeSession::start_remembered(&dir, true).is_err());
    let path = session.connection_path().to_owned();
    let client = BridgeClient::from_file(&path).unwrap();
    drop(session);
    assert!(!path.exists());
    let (session, mut rx) = BridgeSession::start_remembered(&dir, true).unwrap();
    assert_eq!(session.connection_path(), path);
    assert_ne!(
        BridgeClient::from_file(&path).unwrap().connection.token,
        client.connection.token
    );
    let call = client.call(BridgeRequest::ReadMeetingNotes {
        query: String::new(),
        offset: 0,
    });
    let (result, ()) = tokio::join!(call, async {
        rx.recv()
            .await
            .unwrap()
            .respond
            .send(BridgeResponse::Ok(serde_json::json!({})))
            .unwrap();
    });
    assert!(matches!(result, Ok(BridgeResponse::Ok(_))));
    session.forget().unwrap();
    drop(session);
    assert!(!BridgeSession::remembered(&dir));
    let (new, _) = BridgeSession::start_remembered(&dir, false).unwrap();
    assert_ne!(new.connection_path(), path);
    assert!(BridgeClient::from_file(&path).is_err());
}
