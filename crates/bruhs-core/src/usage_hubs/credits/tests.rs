use super::*;
use bruhs_mock_http::{
    matchers::{body_json, body_partial_json, header, method, path},
    Mock, MockServer, ResponseTemplate,
};

const KEY: &str = "mgmt-fixture";
fn refused<T>(result: io::Result<T>) -> io::Error {
    match result {
        Err(error) => error,
        Ok(_) => panic!("expected the redemption to be refused"),
    }
}
fn slot() -> Value {
    json!({"id":"hub-slot-9","provider":"codex","auth_index":"slot-9","id_token":{"chatgpt_account_id":"acct-31"}})
}
fn root(s: &MockServer) -> Url {
    Url::parse(&format!("{}/edge/", s.uri())).unwrap()
}
fn management(s: &MockServer) -> Url {
    root(s).join("v8/management/").unwrap()
}
fn chosen(s: &MockServer) -> ResetCredit {
    ResetCredit {
        expires_at: Some(Timestamp::now() + bruhs_time::Span::days(3)),
        id: "c-near".into(),
        account: "hub-slot-9".into(),
        identity: "acct-31".into(),
        endpoint: management(s).join("requests/api-call").unwrap(),
    }
}
fn proxied(data: Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({"status_code":200,"body":data.to_string()}))
}
async fn listing(s: &MockServer, file: Value, reads: u64) {
    Mock::given(method("GET"))
        .and(path("/edge/v8/management/credentials"))
        .and(header("authorization", "Bearer mgmt-fixture"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"files":[file]})))
        .expect(reads)
        .mount(s)
        .await;
}
async fn consume(s: &MockServer, reply: ResponseTemplate, times: u64) {
    Mock::given(method("POST"))
        .and(path("/edge/v8/management/requests/api-call"))
        .and(body_partial_json(
            json!({"auth_index":"slot-9","method":"POST","url":CONSUME}),
        ))
        .respond_with(reply)
        .up_to_n_times(times)
        .expect(times)
        .mount(s)
        .await;
}
async fn clear(s: &MockServer, calls: u64) {
    Mock::given(method("POST"))
        .and(path("/edge/v8/management/routing/cooldown/reset"))
        .and(body_json(json!({"auth_index":"slot-9"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status":"ok"})))
        .expect(calls)
        .mount(s)
        .await;
}

#[tokio::test]
async fn availability_counts_open_credits_and_offers_the_soonest_to_expire() {
    let s = MockServer::start().await;
    let credit = |id: &str, status: &str, kind: &str, expires: Value| json!({"id":id,"status":status,"reset_type":kind,"granted_at":"2030-01-01T00:00:00Z","expires_at":expires});
    let listed = json!({"available_count":3,"credits":[
        credit("c-far", "available", "codex_rate_limits", json!("2095-02-01T00:00:00Z")),
        credit("c-none", "available", "codex_rate_limits", Value::Null),
        credit("c-near", "available", "codex_rate_limits", json!("2090-02-01T00:00:00+02:00")),
        credit("c-spent", "redeemed", "codex_rate_limits", json!("2096-01-01T00:00:00Z")),
        credit("c-busy", "redeeming", "codex_rate_limits", json!("2096-01-01T00:00:00Z")),
        credit("c-other", "available", "something_else", json!("2096-01-01T00:00:00Z")),
        credit("c-gone", "available", "codex_rate_limits", json!("2021-01-01T00:00:00Z")),
        credit("c-bad", "available", "codex_rate_limits", json!("next week")),
        credit("", "available", "codex_rate_limits", json!("2096-01-01T00:00:00Z")),
    ]});
    Mock::given(method("POST"))
        .and(path("/edge/v8/management/requests/api-call"))
        .and(body_partial_json(
            json!({"url":CREDITS,"method":"GET","header":{"ChatGPT-Account-Id":"acct-31"}}),
        ))
        .respond_with(proxied(listed))
        .expect(1)
        .mount(&s)
        .await;
    let bank = available(
        &client().unwrap(),
        &management(&s).join("requests/api-call").unwrap(),
        KEY,
        &slot(),
    )
    .await
    .unwrap();
    assert_eq!(bank.count, 3);
    let next = bank.next.unwrap();
    assert_eq!(
        (next.id.as_str(), next.identity.as_str()),
        ("c-near", "acct-31")
    );
    assert_eq!(next.expires_at.map(|at| at.as_secs()), Some(3_789_583_200));
    assert_eq!(s.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_credit_that_never_expires_is_offered_when_no_other_one_is_open() {
    let s = MockServer::start().await;
    let listed = json!({"credits":[
        {"id":"c-forever","status":"available","reset_type":"codex_rate_limits","expires_at":null},
        {"id":"c-used","status":"redeemed","reset_type":"codex_rate_limits","expires_at":"2096-01-01T00:00:00Z"},
    ]});
    Mock::given(method("POST"))
        .and(path("/edge/v8/management/requests/api-call"))
        .respond_with(proxied(listed))
        .expect(1)
        .mount(&s)
        .await;
    let bank = available(
        &client().unwrap(),
        &management(&s).join("requests/api-call").unwrap(),
        KEY,
        &slot(),
    )
    .await
    .unwrap();
    assert_eq!(bank.count, 1);
    let next = bank
        .next
        .expect("a never-expiring credit can still be spent");
    assert_eq!(next.id, "c-forever");
    assert_eq!(next.expires_at, None);
}

#[tokio::test]
async fn hub_routing_is_cleared_whenever_chatgpt_reports_open_limits() {
    for (code, message, cleared) in [
        ("reset", RESET, true),
        ("already_redeemed", ALREADY_USED, true),
        ("nothing_to_reset", NOT_LIMITED, true),
        ("no_credit", NO_CREDIT, false),
    ] {
        let s = MockServer::start().await;
        listing(&s, slot(), 1).await;
        consume(&s, proxied(json!({"code":code,"windows_reset":2})), 1).await;
        clear(&s, u64::from(cleared)).await;
        let receipt = redeem_at(&client().unwrap(), &root(&s), KEY, &chosen(&s))
            .await
            .unwrap();
        assert_eq!(receipt.message, message, "{code}");
        assert!(!receipt.cooldown_warning);
    }
}

#[tokio::test]
async fn a_retry_sends_the_same_request_id_and_warns_when_the_hub_keeps_its_cooldown() {
    let s = MockServer::start().await;
    listing(&s, slot(), 2).await;
    consume(&s, ResponseTemplate::new(504), 1).await;
    consume(&s, proxied(json!({"code":"reset"})), 1).await;
    Mock::given(method("POST"))
        .and(path("/edge/v8/management/routing/cooldown/reset"))
        .respond_with(ResponseTemplate::new(500))
        .expect(1)
        .mount(&s)
        .await;
    let (c, m, http) = (chosen(&s), root(&s), client().unwrap());
    let error = refused(redeem_at(&http, &m, KEY, &c).await);
    assert_eq!(error.to_string(), UNCONFIRMED);
    let receipt = redeem_at(&http, &m, KEY, &c).await.unwrap();
    assert!(receipt.cooldown_warning);
    let ids = s
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().ends_with("api-call"))
        .map(|r| {
            serde_json::from_slice::<Value>(&r.body).unwrap()["data"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1]);
    assert!(ids[0].contains("\"credit_id\":\"c-near\""));
    assert!(ids[0].contains(&format!(
        "\"redeem_request_id\":\"{}\"",
        redeem_request_id(&c)
    )));
}

#[test]
fn the_redeem_request_id_is_pinned_so_a_namespace_change_is_deliberate() {
    let credit = ResetCredit {
        expires_at: None,
        id: "credit".into(),
        account: "hub-slot".into(),
        identity: "identity".into(),
        endpoint: Url::parse("http://hub.test/v0/management/api-call").unwrap(),
    };
    assert_eq!(
        redeem_request_id(&credit).to_string(),
        "fe31b417-b720-57a4-80b6-983719cdf855"
    );
}

#[tokio::test]
async fn a_changed_account_or_another_hub_cannot_spend_the_shown_credit() {
    for (field, value) in [
        ("disabled", json!(true)),
        ("provider", json!("claude")),
        ("id_token", json!({"chatgpt_account_id":"acct-99"})),
        ("id", json!("hub-slot-10")),
    ] {
        let s = MockServer::start().await;
        let mut changed = slot();
        changed[field] = value;
        listing(&s, changed, 1).await;
        let other = MockServer::start().await;
        let (c, http) = (chosen(&s), client().unwrap());
        let wrong_hub = refused(redeem_at(&http, &root(&other), KEY, &c).await);
        assert_eq!(wrong_hub.kind(), io::ErrorKind::InvalidInput);
        assert!(other.received_requests().await.unwrap().is_empty());
        let changed = refused(redeem_at(&http, &root(&s), KEY, &c).await);
        assert_eq!(changed.kind(), io::ErrorKind::InvalidInput, "{field}");
        assert_eq!(s.received_requests().await.unwrap().len(), 1);
    }
}

#[test]
fn uuid_v5_matches_rfc_9562() {
    // RFC 9562 Appendix A.4: v5 of "www.example.com" in the DNS namespace.
    let dns = Uuid::parse_str("6ba7b810-9dad-11d1-80b4-00c04fd430c8").unwrap();
    assert_eq!(
        super::rfc9562_name_based_sha1_uuid(&dns, b"www.example.com").to_string(),
        "2ed6657d-e927-568b-95e1-2665a8aea6a2"
    );
}

#[tokio::test]
async fn a_hub_from_before_v8_redeems_through_v0_and_a_credit_listed_on_v0_still_spends() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/edge/v8/management/credentials"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/edge/v0/management/auth-files"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"files":[slot()]})))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/edge/v0/management/api-call"))
        .respond_with(proxied(json!({"code":"reset"})))
        .expect(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(path("/edge/v0/management/reset-quota"))
        .and(body_json(json!({"auth_index":"slot-9"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status":"ok"})))
        .expect(1)
        .mount(&s)
        .await;
    let credit = ResetCredit {
        endpoint: root(&s).join("v0/management/api-call").unwrap(),
        ..chosen(&s)
    };
    let receipt = redeem_at(&client().unwrap(), &root(&s), KEY, &credit)
        .await
        .unwrap();
    assert_eq!(receipt.message, RESET);
    assert!(!receipt.cooldown_warning);
}
