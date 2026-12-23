use super::*;
use bruhs_mock_http::{
    matchers::{method, path},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::{
    apps::{AppAccount, AppConnect, AppReplace},
    crew::AppGrant,
    secrets::SavedCredentialState,
    vault::CredentialScope,
};

#[tokio::test]
async fn owner_calls_use_the_token_only_in_write_bodies_and_ignore_provider_errors() {
    const TOKEN: &str = "synthetic-plugins-test-value";
    let mock = MockServer::start().await;
    let client = ServerClient::new(mock.uri(), mock.uri()).expect("mock server");
    let account = AppAccount {
        id: "acct".into(),
        app: "github".into(),
        name: "Lab".into(),
        account: "owner".into(),
        state: SavedCredentialState::Saved,
        scope: CredentialScope::Global,
        attention: None,
    };
    for (verb, route, reply) in [
        (
            "POST",
            "/api/apps/accounts",
            ResponseTemplate::new(200).set_body_json(&account),
        ),
        (
            "PUT",
            "/api/apps/accounts/acct",
            ResponseTemplate::new(422).set_body_string(TOKEN),
        ),
        (
            "POST",
            "/api/apps/accounts/acct/test",
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({"ok":false,"message":TOKEN})),
        ),
        ("POST", "/api/reactive/commands", ResponseTemplate::new(200)),
        ("DELETE", "/api/vault/acct", ResponseTemplate::new(200)),
    ] {
        Mock::given(method(verb))
            .and(path(route))
            .respond_with(reply)
            .expect(1)
            .mount(&mock)
            .await;
    }
    let connect = Operation::Connect(AppConnect {
        app: "github".into(),
        name: None,
        scope: CredentialScope::Global,
        params: Default::default(),
        token: TOKEN.into(),
        key: None,
    });
    assert!(matches!(
        apply(&client, &connect).await,
        Ok(Outcome::Changed)
    ));
    let replace = Operation::Replace(
        "acct".into(),
        AppReplace {
            token: TOKEN.into(),
            key: None,
        },
    );
    assert!(matches!(
        apply(&client, &replace).await.map_err(failure),
        Err(Failure::Refused)
    ));
    assert!(matches!(
        apply(&client, &Operation::Test("acct".into())).await,
        Ok(Outcome::Tested(false))
    ));
    let grant = Operation::Grant {
        agent: "hazel".into(),
        grant: AppGrant::Token {
            entry_id: "acct".into(),
        },
        on: true,
    };
    assert!(apply(&client, &grant).await.is_ok());
    assert!(apply(&client, &Operation::Disconnect("acct".into()))
        .await
        .is_ok());
    let requests = mock.received_requests().await.expect("request log");
    assert_eq!(requests.len(), 5);
    for (i, request) in requests.iter().enumerate() {
        assert_eq!(
            String::from_utf8_lossy(&request.body).contains(TOKEN),
            i < 2
        );
    }
    let body: serde_json::Value = serde_json::from_slice(&requests[3].body).expect("grant body");
    assert_eq!(
        body,
        serde_json::json!({"action":"set_app_grant","agent_id":"hazel","granted":true,"grant":{"type":"token","entry_id":"acct"}})
    );
}
