use super::*;
use bruhs_mock_http::{
    matchers::{header, method, path},
    Mock, MockServer, ResponseTemplate,
};
use serde_json::json;

#[tokio::test]
async fn price_destinations_exclude_history_only_and_legacy_links() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let file = root.path().join("desktop.json");
    let id = bruhs_models::Uuid::new_v4();
    let legacy = json!({"name":"Legacy","credential":bruhs_models::Uuid::new_v4(),
            "destination":{"Https":"https://legacy.invalid"}});
    let reader = json!({"name":"Reader","credential":bruhs_models::Uuid::new_v4(),
            "usage_history":true,"destination":{"Https":"https://reader.invalid"}});
    let writer = json!({"name":"Studio","credential":id,"usage_history":true,
            "edit_usage_prices":true,"destination":{"Https":"https://studio.invalid"}});
    std::fs::write(
        &file,
        json!({"project_links":{"hosts":[legacy,reader,writer]}}).to_string(),
    )
    .unwrap();
    let destinations = price_destinations(Some(&file)).await.unwrap();
    assert_eq!(
        destinations,
        vec![PriceDestination {
            id,
            name: "Studio".into(),
            destination: Destination::Https("https://studio.invalid".into()),
        }]
    );
    let relinked = json!({"name":"Studio","credential":id,"usage_history":true,
            "edit_usage_prices":true,"destination":{"Https":"https://replacement.invalid"}});
    std::fs::write(
        &file,
        json!({"project_links":{"hosts":[relinked]}}).to_string(),
    )
    .unwrap();
    assert_eq!(
        save_model_prices(&file, &destinations[0], None, &[])
            .await
            .unwrap_err(),
        "The environment link changed. Reopen Model prices to use the current link."
    );
}

#[cfg(unix)]
#[tokio::test]
async fn linked_usage_ignores_unshared_and_legacy_links_and_names_disconnected_hosts() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let file = root.path().join("desktop.json");
    let id = bruhs_models::Uuid::new_v4();
    let legacy =
        json!({"name":"Legacy","credential":id,"destination":{"Https":"https://legacy.invalid"}});
    let mut disabled = legacy.clone();
    disabled["usage"] = false.into();
    let ssh = json!({"name":"Studio","credential":id,"usage":true,
            "destination":{"Ssh":{"profile":id,"host":"studio","ssh_port":22,"remote_port":45000}}});
    std::fs::write(
        &file,
        json!({"project_links":{"hosts":[legacy,disabled,ssh]}}).to_string(),
    )
    .unwrap();
    let reports = reports(Some(file), None).await.unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].name, "Studio");
    assert_eq!(
        reports[0].accounts.as_ref().err().unwrap(),
        "Reconnect Studio in Environments."
    );
}

#[tokio::test]
async fn linked_usage_rejects_oversized_responses_and_discards_remote_error_bodies() {
    let server = MockServer::start().await;
    for (status, body, expected) in [
        (200, " ".repeat(1024 * 1024 + 1), "too large"),
        (
            403,
            "private remote diagnostic".into(),
            "Usage access was denied",
        ),
        (200, "not a quota report".into(), "unreadable"),
    ] {
        let mock = Mock::given(method("GET"))
            .and(path("/api/projects/usage"))
            .and(header("authorization", "Bearer fixture"))
            .respond_with(ResponseTemplate::new(status).set_body_string(body))
            .expect(1)
            .mount_as_scoped(&server)
            .await;
        let error = read(
            connection::client(None).unwrap(),
            server.uri().parse().unwrap(),
            "fixture",
        )
        .await
        .err()
        .expect("invalid reports fail");
        assert!(error.contains(expected));
        assert!(!error.contains("private remote diagnostic"));
        drop(mock);
    }
}
