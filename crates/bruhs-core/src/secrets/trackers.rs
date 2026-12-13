//! Purpose-bound tracker reads. Saved tokens never leave this credential boundary.
use super::SecretStore;
use crate::delivery::{DeliveryError, DeliveryResult};
use bruhs_models::{
    api_client::PAYLOAD_BYTES,
    delivery::{Issue, TrackerConfig, TrackerProvider},
};
use serde_json::{json, Value};
use zeroize::Zeroizing;

impl SecretStore {
    pub(crate) async fn read_tracker_issue(
        &self,
        client: &reqwest::Client,
        project: &str,
        config: &TrackerConfig,
        credential_name: &str,
        key: &str,
    ) -> DeliveryResult<Issue> {
        if config.provider != TrackerProvider::Linear {
            return Err(DeliveryError::Invalid(
                "This issue tracker is no longer supported.".into(),
            ));
        }
        let token = self.find(project, credential_name).await.map_err(|_| DeliveryError::Storage("Could not unlock this project's tracker credential. Unlock the OS keychain and retry.".into()))?.filter(|token| !token.is_empty()).ok_or_else(|| DeliveryError::Invalid("Save the tracker API token in this project's Delivery → Issue tracker settings.".into()))?;
        let authorization = Zeroizing::new(if config.oauth {
            format!("Bearer {}", token.as_str())
        } else {
            token.to_string()
        });
        let mut header = reqwest::header::HeaderValue::from_str(&authorization).map_err(|_| DeliveryError::Invalid("The saved tracker token is not a valid HTTP credential. Replace it in Settings, Vault.".into()))?;
        header.set_sensitive(true);
        let request = client.post(format!("{}/graphql",config.origin)).json(&json!({"query":"query BruhsIssue($id: String!) { issue(id: $id) { identifier title description url number } }","variables":{"id":key}}))
            .header(reqwest::header::AUTHORIZATION, header)
            .header(reqwest::header::ACCEPT, "application/json");
        let response = request.send().await.map_err(|_| DeliveryError::Command("The tracker could not be reached. Check its origin, TLS certificate, sign-in and network connection.".into()))?;
        let value = tracker_json(response, &token, &authorization).await?;
        decode_issue(key, &value)
    }
}
async fn tracker_json(
    mut response: reqwest::Response,
    token: &str,
    authorization: &str,
) -> DeliveryResult<Value> {
    if !response.status().is_success() {
        return Err(DeliveryError::Command(format!("The tracker returned HTTP {}. Check the saved account's issue-read permission and issue identifier.",response.status().as_u16())));
    }
    // Reuse the local API client's bounded JSON allocation; never return a truncated issue.
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| {
        DeliveryError::Command("The tracker response was interrupted. Retry the issue read.".into())
    })? {
        if bytes.len().saturating_add(chunk.len()) > PAYLOAD_BYTES {
            return Err(DeliveryError::Command("The issue exceeds the local API client's 32 KiB response budget. Shorten its description or open it in the tracker.".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    let mut text = Zeroizing::new(
        String::from_utf8(bytes.to_vec())
            .map_err(|_| DeliveryError::Command("The tracker returned non-UTF-8 JSON.".into()))?,
    );
    // A hostile or misconfigured tracker must not reflect credentials into an issue receipt.
    let escaped = serde_json::to_string(token)
        .map_err(|_| DeliveryError::Command("Could not decode the tracker response.".into()))?;
    for pattern in [
        token.to_owned(),
        authorization.to_owned(),
        escaped[1..escaped.len() - 1].to_owned(),
        bruhs_models::base64::STANDARD.encode(token.as_bytes()),
        url::form_urlencoded::byte_serialize(token.as_bytes()).collect(),
    ] {
        *text = text.replace(&pattern, "[redacted]");
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| DeliveryError::Command("The tracker returned invalid JSON.".into()))?;
    Ok(value)
}
fn decode_issue(key: &str, value: &Value) -> DeliveryResult<Issue> {
    let missing = || {
        DeliveryError::Command("The tracker returned no readable issue. Check the identifier and the account's issue-read permission.".into())
    };
    if value
        .get("errors")
        .and_then(Value::as_array)
        .is_some_and(|errors| !errors.is_empty())
    {
        return Err(DeliveryError::Command("Linear reported a GraphQL error. Check issue access and the saved API token; partial data was discarded.".into()));
    }
    let issue = &value["data"]["issue"];
    if issue["identifier"].as_str() != Some(key) {
        return Err(missing());
    }
    Ok(Issue {
        number: issue["number"].as_u64().ok_or_else(missing)?,
        title: format!("{key}: {}", issue["title"].as_str().ok_or_else(missing)?),
        body: issue["description"].as_str().unwrap_or_default().into(),
        url: issue["url"].as_str().ok_or_else(missing)?.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    async fn fixture(body: Value) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let count = socket.read(&mut buffer).await.unwrap();
                assert!(count > 0);
                bytes.extend_from_slice(&buffer[..count]);
                if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&bytes[..end]);
                    let length = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if bytes.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            let body = body.to_string();
            socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).as_bytes()).await.unwrap();
            String::from_utf8(bytes).unwrap()
        });
        (format!("http://{address}"), task)
    }

    #[tokio::test]
    async fn linear_http_contract_uses_graphql_variables_and_redacts_reflected_credentials() {
        let token = "fixture-key-do-not-export";
        let (origin, request) = fixture(json!({"data":{"issue":{"identifier":"ENG-42","number":42,"title":"Read an issue","description":format!("Reflected {token}"),"url":"https://linear.app/team/issue/ENG-42/read"}}})).await;
        let store = SecretStore::in_memory();
        store
            .save("/fixture", "linear", Zeroizing::new(token.into()))
            .await
            .unwrap();
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let config = TrackerConfig {
            provider: TrackerProvider::Linear,
            origin,
            email: String::new(),
            oauth: false,
        };
        let issue = store
            .read_tracker_issue(&client, "/fixture", &config, "linear", "ENG-42")
            .await
            .unwrap();
        assert_eq!(issue.body, "Reflected [redacted]");
        let request = request.await.unwrap();
        assert!(request.starts_with("POST /graphql HTTP/1.1"));
        assert!(request
            .to_ascii_lowercase()
            .contains(&format!("authorization: {token}")));
        let json: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(json["variables"]["id"], "ENG-42");
        assert!(!serde_json::to_string(&issue).unwrap().contains(token));
    }

    #[test]
    fn linear_graphql_errors_are_not_silently_dropped() {
        assert!(decode_issue(
            "ENG-42",
            &json!({"data":{"issue":{}},"errors":[{"message":"denied"}]})
        )
        .is_err());
    }
}
