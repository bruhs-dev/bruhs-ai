use super::*;
use serde_json::json;

#[test]
fn request_templates_resolve_each_placeholder_and_skip_incomplete_keys() {
    let request = WebhookMetadata {
        headers: [("delivery-id".into(), vec!["abc".into()])].into(),
        query: [("lane".into(), vec!["alpha".into(), "beta".into()])].into(),
        raw_body: Some("{ \"id\": 1 }".into()),
        ..Default::default()
    };
    let body = json!({"id":1,"items":[{"id":2},{},{"id":3}],"empty":""});
    let key = |t| webhook_key_hash(t, &body, &request);
    let hash = |s: &str| Some(Sha256::digest(s.as_bytes()).to_vec());
    assert_eq!(
        key("{{headers.Delivery-ID}}/{{ query.lane }}/{{body.id}}"),
        hash("abc/alpha/1")
    );
    assert_eq!(key("{{body.items[].id}}"), hash("[\n  2,\n  3\n]"));
    assert_eq!(key("{{body}}"), hash("{ \"id\": 1 }"));
    for template in [
        "fixed",
        "{{body.absent}}",
        "prefix{{body.empty}}",
        "{{request.part}}",
        "{{body.id",
        "{{unknown}}",
    ] {
        assert_eq!(key(template), None, "{template}");
    }
    assert!(WebhookDedupe {
        replay_key: "constant".into(),
        ..Default::default()
    }
    .validate()
    .is_err());
}

#[test]
fn collapse_wait_accepts_one_second_to_one_hour_and_every_earlier_value() {
    let check = |n| {
        WebhookDedupe {
            collapse_wait_seconds: Some(n),
            ..Default::default()
        }
        .validate()
    };
    for n in [1, 9, 10, DEFAULT_COLLAPSE_WAIT_SECONDS, 3599, 3600] {
        assert_eq!(check(n), Ok(()), "{n}");
    }
    for n in [0, 3601, u32::MAX] {
        assert_eq!(check(n), Err(COLLAPSE_WAIT_ERROR.to_owned()), "{n}");
    }
    assert!(COLLAPSE_WAIT_ERROR.contains(&format!(
        "{COLLAPSE_WAIT_MIN_SECONDS} to {COLLAPSE_WAIT_MAX_SECONDS} "
    )));
    let saved: WebhookDedupe = serde_json::from_str(
            r#"{"replay_key":"{{body.id}}","coalesce_key":"{{body.group}}","coalesce_window_seconds":10}"#,
        )
        .unwrap();
    assert_eq!(saved.validate(), Ok(()));
    assert_eq!(saved.collapse_wait_seconds, Some(10));
    assert_eq!(saved.collapse_key, "{{body.group}}");
    let written = serde_json::to_value(&saved).unwrap();
    assert_eq!(written["coalesce_key"], "{{body.group}}");
    assert_eq!(written["coalesce_window_seconds"], 10);
}

#[test]
fn run_once_window_covers_sender_retries_and_the_relay_hold() {
    let stripe_dashboard_resend_days = 15;
    let relay_mailbox_hold_days = 1;
    assert_eq!(
        RUN_ONCE_DAYS,
        stripe_dashboard_resend_days + relay_mailbox_hold_days
    );
    assert_eq!(RUN_ONCE_MS, i64::from(RUN_ONCE_DAYS) * 86_400_000);
    let error = WebhookDedupe {
        collapse_key: "constant".into(),
        ..Default::default()
    }
    .validate()
    .unwrap_err();
    assert!(error.starts_with("Write the collapse key"), "{error}");
}
