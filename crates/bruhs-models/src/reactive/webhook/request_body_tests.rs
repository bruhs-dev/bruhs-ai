use super::*;
use serde_json::json;

#[test]
fn credential_names_are_masked_wherever_they_appear_and_token_counts_stay_visible() {
    for visible in [
        "input_tokens",
        "output_tokens",
        "tokens_used",
        "maxTokens",
        "cache_read_input_tokens",
        "author",
        "keyboard",
        "session_count",
        "monkey",
        "tokenizer",
        "token_count",
        "tokenCount",
        "total_tokens",
        "cache_creation_input_tokens",
        "max_output_tokens",
    ] {
        assert!(!sensitive_webhook_field(visible), "{visible}");
    }
    for masked in [
        "access_token",
        "refreshToken",
        "x-api-key",
        "Authorization",
        "proxy-authorization",
        "apiKey",
        "APIKey",
        "api_key",
        "apikey",
        "x-csrftoken",
        "accesstoken",
        "client_secret",
        "clientSecret",
        "password",
        "new_password",
        "passwd",
        "set-cookie",
        "Cookie",
        "x-hub-signature-256",
        "stripe-signature",
        "credentials",
        "private_key",
        "privateKey",
        "session_id",
        "sessionId",
        "key",
        "auth",
        "session",
        "x-auth",
        "token",
        "tokens",
        "refresh_tokens",
        "id_tokens",
        "read_token",
        "api_keys",
        "apiKeys",
        "private_keys",
        "clientsecrets",
        "secretkey",
        "SECRETKEY",
        "tokenid",
        "apikeyvalue",
        "passwordconfirmation",
        "auth_header",
    ] {
        assert!(sensitive_webhook_field(masked), "{masked}");
    }
    let body = json!({"usage":{"input_tokens":12,"output_tokens":34}});
    let request = WebhookMetadata::default();
    let rendered = render_webhook_prompt(
        "{{body.usage.input_tokens}} {{body.usage.output_tokens}} {{headers.x-api-key}}",
        &body,
        &request,
        crate::Uuid::nil(),
    )
    .unwrap();
    assert!(
        rendered.text.ends_with(r#"["12","34",null]"#),
        "{}",
        rendered.text
    );
}

#[test]
fn body_filters_and_templates_resolve_the_same_form_and_wildcard_paths() {
    let mut request = WebhookMetadata {
        raw_body: Some(b"?state=held&state=ready+now".to_vec()),
        ..Default::default()
    };
    request.headers.insert(
        "content-type".into(),
        vec!["application/x-www-form-urlencoded".into()],
    );
    let payload = request.payload().unwrap();
    let check = |path: &str, test, body: &Value, request: &WebhookMetadata| {
        WebhookFilter {
            path: path.into(),
            test,
        }
        .matches(body, request)
    };
    assert_eq!(payload, json!({"state":"ready now"}));
    assert!(check(
        "body",
        WebhookTest::StartsWith("?state=held".into()),
        &payload,
        &request
    ));
    assert!(check(
        "body.state",
        WebhookTest::Equals("ready now".into()),
        &payload,
        &request
    ));
    request.headers.clear();
    request.raw_body =
        Some(br#"{"rows":[{"label":"a"},null],"empty":[null],"absent":null}"#.to_vec());
    let payload = request.payload().unwrap();
    for path in ["body.rows[].label", "body.rows.[].label"] {
        assert!(check(
            path,
            WebhookTest::Equals("a".into()),
            &payload,
            &request
        ));
    }
    assert!(check(
        "body.rows.length",
        WebhookTest::Equals("2".into()),
        &payload,
        &request
    ));
    assert!(!check(
        "body.rows.00.label",
        WebhookTest::Exists,
        &payload,
        &request
    ));
    assert!(!check(
        "body.absent",
        WebhookTest::Exists,
        &payload,
        &request
    ));
    assert!(!check(
        "body.empty[]",
        WebhookTest::Exists,
        &payload,
        &request
    ));
    assert!(check(
        "body.empty[]",
        WebhookTest::NotEquals("skip".into()),
        &payload,
        &request
    ));
    request.raw_body = Some(b"{unfinished".to_vec());
    assert_eq!(request.payload(), Some(json!("{unfinished")));
}
