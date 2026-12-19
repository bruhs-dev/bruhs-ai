use super::server_client::{ServerClient, ServerError};
use bruhs_models::logic::rich_response::widget_state_key;
use bruhs_peel::chat::{ExportHost, ExportRequest, WidgetSource};
use tokio::runtime::Handle;

pub(super) struct Host {
    pub(super) runtime: Handle,
}

impl ExportHost for Host {
    fn export_reply(&self, request: &ExportRequest) -> Result<(), String> {
        let client = ServerClient::workbench_client();
        self.runtime
            .block_on(export(&client, request))
            .map_err(|error| error.to_string())
    }
}

async fn export(client: &ServerClient, request: &ExportRequest) -> Result<(), ServerError> {
    let mut keys = Vec::new();
    if request.include_state {
        for widget in &request.widgets {
            let html = match &widget.source {
                WidgetSource::Html(html) => html.clone(),
                WidgetSource::Artifact(id) => client.rich_artifact(id).await?.html,
            };
            keys.push(widget_state_key(&widget.scope, &html));
        }
    }
    client
        .export_rich_reply(
            &request.markdown,
            &request.project,
            &keys,
            request.include_state,
            request.include_remote,
            &request.path,
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use bruhs_mock_http::{
        matchers::{body_json, method, path},
        Mock, MockServer, ResponseTemplate,
    };
    use bruhs_peel::chat::ExportWidget;

    const ID: &str = "00000000-0000-4000-8000-000000000000";

    fn request(dir: &std::path::Path, include_state: bool) -> ExportRequest {
        ExportRequest {
            markdown: "Answer".into(),
            project: "/root".into(),
            widgets: vec![
                ExportWidget {
                    scope: "t/1/1/1".into(),
                    source: WidgetSource::Html("<p>one</p>".into()),
                },
                ExportWidget {
                    scope: format!("t/1/1/0/artifact/{ID}"),
                    source: WidgetSource::Artifact(ID.into()),
                },
            ],
            include_state,
            include_remote: true,
            path: dir.join("response.zip"),
        }
    }

    #[tokio::test]
    async fn export_saves_the_bundle_with_gpui_widget_keys() {
        let host = MockServer::start().await;
        let client = ServerClient::new(host.uri(), host.uri()).unwrap();
        Mock::given(method("GET"))
            .and(path(format!("/api/agent/artifacts/{ID}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                serde_json::json!({"id": ID, "title": "Counter", "html": "<b>two</b>"}),
            ))
            .expect(1)
            .mount(&host)
            .await;
        let keys = [
            widget_state_key("t/1/1/1", "<p>one</p>"),
            widget_state_key(&format!("t/1/1/0/artifact/{ID}"), "<b>two</b>"),
        ];
        Mock::given(method("POST"))
            .and(path("/api/agent/rich-response/export"))
            .and(body_json(serde_json::json!({
                "markdown": "Answer",
                "project": "/root",
                "state_keys": keys,
                "include_state": true,
                "include_remote": true,
            })))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"PK zip".to_vec()))
            .expect(1)
            .mount(&host)
            .await;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let request = request(dir.path(), true);
        export(&client, &request).await.unwrap();
        assert_eq!(std::fs::read(&request.path).unwrap(), b"PK zip");
    }

    #[tokio::test]
    async fn export_without_widget_values_reads_no_artifact_and_reports_failures() {
        let host = MockServer::start().await;
        let client = ServerClient::new(host.uri(), host.uri()).unwrap();
        Mock::given(method("POST"))
            .and(path("/api/agent/rich-response/export"))
            .and(body_json(serde_json::json!({
                "markdown": "Answer",
                "project": "/root",
                "state_keys": [],
                "include_state": false,
                "include_remote": true,
            })))
            .respond_with(ResponseTemplate::new(502))
            .expect(1)
            .mount(&host)
            .await;
        let dir = bruhs_os::temp::tempdir().unwrap();
        let request = request(dir.path(), false);
        assert!(export(&client, &request).await.is_err());
        assert!(!request.path.exists(), "a failed export leaves no file");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
