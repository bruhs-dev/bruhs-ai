use axum::response::IntoResponse;

async fn body(response: impl IntoResponse) -> String {
    let response = response.into_response();
    assert_eq!(
        response.headers()[axum::http::header::CONTENT_TYPE],
        "text/javascript; charset=utf-8"
    );
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("script body");
    String::from_utf8(bytes.to_vec()).expect("UTF-8 script")
}

fn before(script: &str, first: &str, then: &str) -> bool {
    matches!((script.find(first), script.find(then)), (Some(a), Some(b)) if a < b)
}

#[tokio::test]
async fn pools_script_serves_the_maths_usage_pools_test_mjs_tests_first_beside_its_callers() {
    let script = body(super::pools_script().await).await;
    assert!(before(
        &script,
        "var bruhsPoolMath",
        "createPoolAccountPopover("
    ));
    assert!(before(
        &script,
        "var bruhsPoolMath",
        "const math = bruhsPoolMath;"
    ));
    assert!(
        !script.contains("pool-pace"),
        "the three-way pace verdict is gone"
    );
}

#[tokio::test]
async fn prices_script_serves_the_tested_rules_before_the_form() {
    let script = body(super::prices::script().await).await;
    assert!(before(
        &script,
        "var bruhsPriceRules",
        "const rules = bruhsPriceRules;"
    ));
}

#[test]
fn price_form_has_one_input_for_every_tier_and_rate_prices_js_reads() {
    let page = include_str!("../agent_extensions.html");
    for tier in ["standard", "fast"] {
        for rate in ["input", "output", "read", "write"] {
            let name = format!("name=\"{tier}-{rate}\"");
            assert_eq!(page.matches(&name).count(), 1, "{name}");
        }
    }
    for source in ["rates", "alias", "none"] {
        assert!(page.contains(&format!("name=\"source\" value=\"{source}\"")));
    }
    for id in [
        "price-scope",
        "price-targets",
        "price-rates",
        "price-alias-field",
        "price-drop-fast",
        "price-differs",
        "price-revert",
        "price-read",
        "price-results",
    ] {
        assert!(page.contains(&format!("id=\"{id}\"")), "{id}");
    }
}

#[test]
fn usage_page_keeps_scripts_in_served_files_with_no_inline_event_handlers() {
    let page = include_str!("../agent_extensions.html");
    assert!(!page.contains(" onclick="), "inline handler");
    assert!(!page.contains(" oninput="), "inline handler");
}
