use super::*;
use bruhs_mock_http::{
    matchers::{body_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};
use serde_json::json;

const USAGE: &str = "aiserver.v1.DashboardService/GetCurrentPeriodUsage";

#[tokio::test]
async fn api_key_is_exchanged_at_the_endpoint_the_cli_is_pointed_at() {
    let server = MockServer::start().await;
    let relay = endpoint(&format!("{}/relay", server.uri())).unwrap();
    Mock::given(method("POST"))
        .and(path("/relay/auth/exchange_user_api_key"))
        .and(header("authorization", "Bearer key-for-relay"))
        .and(body_json(json!({})))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({"accessToken":"relay-session","refreshToken":"unused-refresh"}),
            ),
        )
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/relay/{USAGE}")))
        .and(header("authorization", "Bearer relay-session"))
        .and(header("connect-protocol-version", "1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "billingCycleStart":"1900000000000","billingCycleEnd":1902592000000_i64,
            "planUsage":{"totalPercentUsed":61,"autoPercentUsed":12.5,"apiPercentUsed":140}
        })))
        .expect(1)
        .mount(&server)
        .await;
    let rows = fetch(
        &super::super::report::client().unwrap(),
        &relay,
        None,
        Some(Zeroizing::new("key-for-relay".into())),
        9,
    )
    .await
    .unwrap();
    assert_eq!(
        rows.iter()
            .map(|w| (
                w.window_id.as_deref().unwrap(),
                w.name.as_str(),
                w.used_percent
            ))
            .collect::<Vec<_>>(),
        [
            ("totalPercentUsed", "Total usage", 61.),
            ("autoPercentUsed", "Auto + Composer", 12.5),
            ("apiPercentUsed", "API", 100.)
        ]
    );
    assert_eq!(rows[2].duration_minutes, Some(30 * 1440));
    assert_eq!(rows[2].resets_at, Some(1_902_592_000));
    assert_eq!(rows[2].observed_at, 9);
}

#[tokio::test]
async fn an_exchange_without_a_session_and_redirects_both_fail_quietly() {
    let server = MockServer::start().await;
    let elsewhere = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/auth/exchange_user_api_key"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"accessToken":" "})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path(format!("/moved/{USAGE}")))
        .and(header("authorization", "Bearer token-wins"))
        .respond_with(ResponseTemplate::new(308).insert_header("Location", elsewhere.uri()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&elsewhere)
        .await;
    let client = super::super::report::client().unwrap();
    let base = endpoint(&server.uri()).unwrap();
    let error = fetch(&client, &base, None, Some(Zeroizing::new("key".into())), 1)
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), UNAVAILABLE);
    let moved = endpoint(&format!("{}/moved/", server.uri())).unwrap();
    let error = fetch(
        &client,
        &moved,
        Some(Zeroizing::new("token-wins".into())),
        Some(Zeroizing::new("never-sent".into())),
        1,
    )
    .await
    .unwrap_err();
    assert_eq!(error.to_string(), UNAVAILABLE);
}

#[test]
fn only_reported_percentages_become_windows() {
    let dashboard: Dashboard = serde_json::from_value(
        json!({"billingCycleEnd":"soon","planUsage":{"autoPercentUsed":0,"totalSpend":900}}),
    )
    .unwrap();
    let rows = dashboard.windows(4);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].window_id.as_deref(), rows[0].name.as_str()),
        (Some("autoPercentUsed"), "Auto + Composer")
    );
    assert_eq!((rows[0].duration_minutes, rows[0].resets_at), (None, None));
    let empty: Dashboard = serde_json::from_value(json!({})).unwrap();
    assert!(empty.windows(4).is_empty());
}
