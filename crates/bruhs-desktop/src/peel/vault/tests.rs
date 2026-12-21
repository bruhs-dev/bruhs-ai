use super::*;
use bruhs_mock_http::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::{
    secrets::SavedCredentialState,
    vault::{CredentialScope, VaultEntry, VaultKind, VaultListing},
};

fn entry() -> VaultEntry {
    VaultEntry {
        id: "fixture-entry".into(),
        name: "Orchard".into(),
        scope: CredentialScope::Global,
        kind: VaultKind::Value,
        state: SavedCredentialState::Saved,
        attention: None,
    }
}

fn client(server: &MockServer) -> ServerClient {
    ServerClient::new(server.uri(), server.uri())
        .expect("local fixture")
        .local_owner_client()
        .expect("literal loopback")
}

#[test]
fn settings_vault_never_echoes_an_untrusted_error_or_credentials() {
    for code in [
        reqwest::StatusCode::BAD_REQUEST,
        reqwest::StatusCode::UNPROCESSABLE_ENTITY,
        reqwest::StatusCode::SERVICE_UNAVAILABLE,
    ] {
        let error = ServerError::Status {
            request: "fixture".into(),
            code,
            body: serde_json::json!({"error":"metadata not on the safe list"}).to_string(),
        };
        assert_eq!(problem(&error, true), Problem::Failed(model::VAULT_FAILED));
    }
    for address in ["https://example.invalid", "http://127.0.0.1:3000/path"] {
        assert!(ServerClient::new(address, address)
            .unwrap()
            .local_owner_client()
            .is_err());
    }
}

#[tokio::test]
async fn settings_vault_requires_owner_access_before_any_action() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/vault"))
        .respond_with(ResponseTemplate::new(403))
        .expect(3)
        .mount(&server)
        .await;
    let client = client(&server);
    for operation in [
        Op::List,
        Op::Check(Box::new(entry())),
        Op::Delete(Box::new(entry())),
    ] {
        assert!(matches!(
            execute(
                &client,
                &VaultRequest {
                    operation,
                    bruh: None
                }
            )
            .await,
            Err(Problem::OwnerOnly)
        ));
    }
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn settings_vault_stale_review_blocks_changes_and_drops_check_details() {
    let server = MockServer::start().await;
    let current = entry();
    let mut stale = current.clone();
    stale.scope = CredentialScope::Project {
        path: "/fictional".into(),
    };
    let listing = VaultListing {
        entries: vec![current.clone()],
        ..Default::default()
    };
    Mock::given(method("GET"))
        .and(path("/api/vault"))
        .respond_with(ResponseTemplate::new(200).set_body_json(listing))
        .expect(4)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/vault/fixture-entry/check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(model::VaultCheck {
            ok: true,
            message: "omitted".into(),
        }))
        .expect(1)
        .mount(&server)
        .await;
    let client = client(&server);
    let update = model::VaultUpdate {
        secret: model::VaultSecretInput::Value { value: None },
    };
    for operation in [
        Op::Update(Box::new(stale.clone()), Box::new(update)),
        Op::Check(Box::new(stale.clone())),
        Op::Delete(Box::new(stale)),
    ] {
        assert!(matches!(
            execute(
                &client,
                &VaultRequest {
                    operation,
                    bruh: None
                }
            )
            .await,
            Err(Problem::Changed)
        ));
    }
    assert!(matches!(
        execute(
            &client,
            &VaultRequest {
                operation: Op::Check(Box::new(current)),
                bruh: None
            }
        )
        .await,
        Ok(Reply::Checked(true))
    ));
    assert_eq!(server.received_requests().await.unwrap().len(), 5);
}
