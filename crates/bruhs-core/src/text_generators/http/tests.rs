use super::*;
use bruhs_mock_http::{
    matchers::{body_partial_json, header, method, path, query_param},
    Mock, MockServer, ResponseTemplate,
};
fn fixture(url: String, preset: Preset) -> Generator {
    Generator {
        id: Uuid::new_v4(),
        revision: 0,
        preset,
        label: String::new(),
        url,
        enabled: true,
        models: vec![],
        key: None,
        reference: None,
    }
}
#[tokio::test]
async fn anthropic_paginates_with_auth_and_accepts_attached_images() {
    let server = MockServer::start().await;
    let row = fixture(server.uri(), Preset::Anthropic);
    let authenticated = || {
        Mock::given(header("x-api-key", "fixture-key"))
            .and(header("anthropic-version", "2023-06-01"))
    };
    authenticated()
        .and(method("GET"))
        .and(path("/models"))
        .and(query_param("after_id", "a"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"data":[{"id":"b","display_name":"Beta"}],"has_more":false})),
        )
        .expect(1)
        .mount(&server)
        .await;
    authenticated()
        .and(method("GET"))
        .and(path("/models"))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"data":[{"id":"a","display_name":"Alpha"}],"last_id":"a","has_more":true}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    let result = models(&row, Some("fixture-key")).await.unwrap();
    assert_eq!(
        result.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["Alpha", "Beta"]
    );
    authenticated().and(method("POST")).and(path("/messages")).and(body_partial_json(json!({
            "system":"Name this image","model":"b","messages":[{"role":"user","content":[{"type":"text","text":"Diagram"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"AQI="}}]}]
        }))).respond_with(ResponseTemplate::new(200).set_body_json(json!({"content":[{"type":"text","text":"A "},{"type":"text","text":"diagram"}]}))).expect(1).mount(&server).await;
    let image = NamingImage {
        mime: "image/png",
        bytes: vec![1, 2],
    };
    assert_eq!(
        generate(
            &row,
            Some("fixture-key"),
            "b",
            "Name this image",
            "Diagram",
            &[image]
        )
        .await
        .unwrap(),
        "A diagram"
    );
}
#[tokio::test]
async fn bearer_probe_reports_authentication_failure_and_refuses_redirects() {
    let origin = MockServer::start().await;
    let target = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&target)
        .await;
    let row = fixture(origin.uri(), Preset::OpenRouter);
    Mock::given(header("authorization", "Bearer invalid"))
        .respond_with(ResponseTemplate::new(401))
        .expect(1)
        .mount(&origin)
        .await;
    Mock::given(header("authorization", "Bearer secret"))
        .respond_with(ResponseTemplate::new(307).insert_header("location", target.uri()))
        .expect(1)
        .mount(&origin)
        .await;
    assert!(models(&row, Some("invalid"))
        .await
        .unwrap_err()
        .contains("API key"));
    assert!(models(&row, Some("secret"))
        .await
        .unwrap_err()
        .contains("307"));
}
