use super::*;
use bruhs_mock_http::{
    matchers::{body_json, method, path, query_param},
    Mock, MockServer, ResponseTemplate,
};
use bruhs_models::logic::rich_response::MAX_WIDGET_STATE_BYTES;
use serde_json::json;

const ID: &str = "abcdef12-0000-4000-8000-000000000000";
const HTML: &str = "<button>Counter</button>\n";
const STATE: &str = "/api/agent/rich-response/state";

async fn fixture() -> (MockServer, ServerClient) {
    let server = MockServer::start().await;
    let client = ServerClient::new(server.uri(), server.uri()).expect("mock client");
    (server, client)
}

fn inline() -> ExportWidget {
    ExportWidget {
        scope: "thread/100/2/1".into(),
        source: WidgetSource::Html(HTML.into()),
    }
}

fn artifact(id: &str) -> ExportWidget {
    ExportWidget {
        scope: format!("thread/100/2/0/artifact/{id}"),
        source: WidgetSource::Artifact(id.into()),
    }
}

async fn serve_artifact(server: &MockServer, returned_id: &str) {
    Mock::given(method("GET"))
        .and(path(format!("/api/agent/artifacts/{ID}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": returned_id, "title": "Counter", "html": HTML
        })))
        .expect(1)
        .mount(server)
        .await;
}

#[tokio::test]
async fn inline_and_artifact_state_use_the_exact_html_and_export_scope() {
    let (server, client) = fixture().await;
    serve_artifact(&server, ID).await;
    for (widget, count) in [(inline(), 1), (artifact(ID), 2)] {
        let key = widget_state_key(&widget.scope, HTML);
        Mock::given(method("GET"))
            .and(path(STATE))
            .and(query_param("key", &key))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"custom": count})))
            .expect(1)
            .mount(&server)
            .await;
        let (html, mut state) = load(&client, &widget).await.expect("load widget");
        assert_eq!(html, HTML);
        assert_eq!(state.custom, count);
        state.custom = json!(count + 1);
        Mock::given(method("PUT"))
            .and(path(STATE))
            .and(query_param("key", &key))
            .and(body_json(&state))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        save(&client, &key, &state).await.expect("save state");
    }
    assert_eq!(
        server
            .received_requests()
            .await
            .expect("record requests")
            .len(),
        5
    );
}

#[tokio::test]
async fn invalid_ids_never_reach_the_server_and_mismatches_never_read_state() {
    let (server, client) = fixture().await;
    for id in ["../state", &ID.to_uppercase()] {
        assert!(matches!(
            load(&client, &artifact(id)).await,
            Err(ServerError::Invalid(_))
        ));
    }
    assert!(server
        .received_requests()
        .await
        .expect("record requests")
        .is_empty());
    serve_artifact(&server, "00000000-0000-4000-8000-000000000001").await;
    assert!(matches!(
        load(&client, &artifact(ID)).await,
        Err(ServerError::Invalid(_))
    ));
    assert_eq!(
        server
            .received_requests()
            .await
            .expect("record requests")
            .len(),
        1
    );
}

#[tokio::test]
async fn empty_and_oversized_html_never_read_state() {
    let (server, client) = fixture().await;
    for html in [
        " \n".into(),
        "x".repeat(usize::try_from(MAX_FILE_BYTES).expect("size limit") + 1),
    ] {
        let widget = ExportWidget {
            source: WidgetSource::Html(html),
            ..inline()
        };
        assert!(matches!(
            load(&client, &widget).await,
            Err(ServerError::Invalid(_))
        ));
    }
    assert!(server
        .received_requests()
        .await
        .expect("record requests")
        .is_empty());
}

#[tokio::test]
async fn invalid_keys_and_invalid_state_never_write_or_reach_the_viewer() {
    let (server, client) = fixture().await;
    let widget = inline();
    let key = widget_state_key(&widget.scope, HTML);
    for invalid in ["short", &"A".repeat(64), &"g".repeat(64)] {
        assert!(matches!(
            save(&client, invalid, &WidgetState::default()).await,
            Err(ServerError::Invalid(_))
        ));
    }
    let nonfinite = WidgetState {
        scroll_y: f64::NAN,
        ..Default::default()
    };
    let oversized = WidgetState {
        custom: json!("x".repeat(MAX_WIDGET_STATE_BYTES)),
        ..Default::default()
    };
    for state in [&nonfinite, &oversized] {
        assert!(matches!(
            save(&client, &key, state).await,
            Err(ServerError::Invalid(_))
        ));
    }
    assert!(server
        .received_requests()
        .await
        .expect("record requests")
        .is_empty());
    Mock::given(method("GET"))
        .and(path(STATE))
        .and(query_param("key", key))
        .respond_with(ResponseTemplate::new(200).set_body_json(oversized))
        .expect(1)
        .mount(&server)
        .await;
    assert!(matches!(
        load(&client, &widget).await,
        Err(ServerError::Invalid(_))
    ));
}

#[tokio::test]
async fn failed_reads_and_writes_are_reported_without_the_response_body() {
    let (server, client) = fixture().await;
    let widget = inline();
    let key = widget_state_key(&widget.scope, HTML);
    Mock::given(path(STATE))
        .and(query_param("key", &key))
        .respond_with(ResponseTemplate::new(502).set_body_string("private details"))
        .expect(2)
        .mount(&server)
        .await;
    let read = load(&client, &widget).await.unwrap_err();
    let write = save(&client, &key, &WidgetState::default())
        .await
        .unwrap_err();
    for error in [read, write] {
        assert!(error.to_string().contains("502"));
        assert!(!error.to_string().contains("private details"));
    }
}
