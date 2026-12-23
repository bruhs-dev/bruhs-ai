mod protocol;
mod vault;

#[tokio::test]
async fn session_reports_a_different_paired_device_as_an_identity_conflict() {
    use bruhs_mobile_client::{
        client::HostClient,
        host::{Authority, Host},
        transport::{Transport, WireRequest, WireResponse},
        ClientResult, FailureKind,
    };
    use bruhs_models::{mobile::*, Uuid};

    struct Fixture(u16, MobileSessionInfo);
    impl Transport for Fixture {
        async fn send(&self, request: WireRequest) -> ClientResult<WireResponse> {
            assert_eq!(request.method, reqwest::Method::GET);
            assert_eq!(request.url.path(), "/api/mobile/session");
            Ok(WireResponse {
                status: self.0.try_into().unwrap(),
                body: serde_json::to_vec(&self.1).unwrap(),
            })
        }
    }

    let saved = Host {
        id: Uuid::from_u128(1),
        name: "Laptop".into(),
        origin: "https://computer.invalid".into(),
        authority: Authority::Desktop,
        token: "fixture".into(),
        expires_at_ms: None,
        pin: None,
        addresses: Vec::new(),
        peer: None,
    };
    let mut response = MobileSessionInfo {
        next_sequence: 1,
        last_command: None,
        device: MobileDevice {
            id: saved.id,
            name: "Phone".into(),
            scopes: [MobileScope::Read].into(),
            expires_at_ms: i64::MAX,
            last_seen_ms: None,
            revoked: false,
        },
    };
    let client = |code, info| HostClient::new(saved.clone(), Fixture(code, info), false).unwrap();
    assert_eq!(
        client(200, response.clone()).session().await.unwrap(),
        response
    );
    assert_eq!(
        client(503, response.clone())
            .session()
            .await
            .unwrap_err()
            .kind,
        FailureKind::Invalid
    );
    response.device.id = Uuid::nil();
    assert_eq!(
        client(200, response.clone())
            .session()
            .await
            .unwrap_err()
            .kind,
        FailureKind::Invalid
    );
    response.device.id = Uuid::from_u128(2);
    assert_eq!(
        client(200, response).session().await.unwrap_err().kind,
        FailureKind::Conflict,
        "session treated a different paired device as a transient failure"
    );
}
