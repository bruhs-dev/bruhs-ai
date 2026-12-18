use super::super::{classify, validate_path, AppCall, APP_METHODS};
use super::*;

#[test]
fn the_catalog_lists_the_six_apps_with_fixed_hosts() {
    let ids: Vec<_> = CONNECTORS.iter().map(|c| c.id).collect();
    assert_eq!(
        ids,
        ["github", "linear", "stripe", "cloudflare", "slack", "figma"]
    );
    for (id, host) in [
        ("notion", "api.notion.com"),
        ("airtable", "api.airtable.com"),
        ("todoist", "api.todoist.com"),
        ("trello", "api.trello.com"),
        ("clickup", "api.clickup.com"),
        ("hubspot", "api.hubapi.com"),
        ("jira", "acme.atlassian.net"),
        ("shopify", "acme.myshopify.com"),
    ] {
        assert!(connector(id).is_none(), "{id}");
        assert!(!host_declared(host), "{host}");
        assert!(super::super::app_logo_svg(id).is_none(), "{id}");
    }
    for host in [
        "evil.com",
        "a.b.atlassian.net",
        "atlassian.net",
        "api.github.com.evil.com",
        "localhost",
    ] {
        assert!(!host_declared(host), "{host}");
    }
    assert!(CONNECTORS.iter().all(|c| c.guide.len() <= 800
        && c.token_help_url.starts_with("https://")
        && !c.scopes_hint.contains(" - ")
        && c.params.iter().any(|p| p.id == "token")));
    // Ruling A replaced `get_is_read` with allowlists: a Slack GET may
    // post, a GitHub GET of a listed endpoint is a read.
    let get = |app: &str, path: &str| {
        let call = AppCall {
            app: app.into(),
            account: None,
            method: "GET".into(),
            path: path.into(),
            query: BTreeMap::new(),
            body: None,
        };
        classify(connector(app).unwrap(), &call)
    };
    assert_eq!(
        get("slack", "/api/chat.postMessage"),
        Ok(AppAction::SendAsOwner)
    );
    assert_eq!(get("github", "/user"), Ok(AppAction::Read));
}

#[test]
fn each_row_matches_its_app_docs() {
    // Checked against each app's public API docs on 2026-11-19 (D3).
    let row = |id: &str| connector(id).unwrap();
    let hosts: Vec<_> = CONNECTORS.iter().map(|c| (c.id, c.host)).collect();
    assert_eq!(
        hosts[..2],
        [("github", "api.github.com"), ("linear", "api.linear.app"),]
    );
    assert_eq!(row("slack").host, "slack.com");
    assert_eq!(row("linear").auth, AppAuth::Header("Authorization"));
    assert_eq!(row("figma").auth, AppAuth::Header("X-Figma-Token"));
    assert_eq!(
        row("github").headers[1],
        ("X-GitHub-Api-Version", "2022-11-28")
    );
    assert_eq!(row("slack").test.ok, Some("/ok"));
    // The tenant each label names (ruling A Task 8 I2, M7). The
    // workspace pointers follow each app's docs; Task 19's live checks
    // confirm them.
    let tenants: Vec<_> = CONNECTORS
        .iter()
        .filter(|c| c.test.tenant != AccountTenant::None)
        .map(|c| (c.id, c.test.tenant))
        .collect();
    assert_eq!(
        tenants,
        [
            (
                "linear",
                AccountTenant::Workspace("/data/viewer/organization/urlKey")
            ),
            ("slack", AccountTenant::Workspace("/team")),
        ]
    );
    let unstable: Vec<_> = CONNECTORS
        .iter()
        .filter(|c| !c.test.stable_account)
        .map(|c| c.id)
        .collect();
    assert_eq!(unstable, ["cloudflare"]);
    assert_eq!(row("linear").test.method, "POST");
    assert!(row("figma")
        .token_help_url
        .starts_with("https://developers.figma.com/"));
    assert!(row("figma").scopes_hint.contains("current_user:read"));
    assert!(row("github")
        .scopes_hint
        .contains("separate from the GitHub sign-in"));
}

#[test]
fn every_allowlist_is_well_formed_and_passes_its_own_test_call() {
    for c in &CONNECTORS {
        assert_eq!(
            c.unlisted,
            format!("Bruhs can't call that endpoint of {} yet.", c.name)
        );
        assert!(!c.endpoints.is_empty() || c.graphql.is_some(), "{}", c.id);
        for endpoint in c.endpoints {
            assert!(!endpoint.methods.is_empty(), "{} {}", c.id, endpoint.path);
            assert!(
                endpoint.methods.iter().all(|m| APP_METHODS.contains(m)),
                "{} {}",
                c.id,
                endpoint.path
            );
            // A pattern with its wildcards filled in is a valid path.
            let filled = endpoint.path.replace("**", "x").replace('*', "x");
            assert!(validate_path(&filled).is_ok(), "{} {}", c.id, endpoint.path);
        }
        // The test call is itself an allowed read.
        let call = AppCall {
            app: c.id.into(),
            account: None,
            method: c.test.method.into(),
            path: c.test.path.into(),
            query: BTreeMap::new(),
            body: c.test.body.map(|body| serde_json::from_str(body).unwrap()),
        };
        assert_eq!(classify(c, &call), Ok(AppAction::Read), "{}", c.id);
    }
}

#[test]
fn each_app_asks_for_the_values_its_accounts_need() {
    for c in &CONNECTORS {
        assert_eq!(c.params, [TOKEN]);
        assert!(host_declared(c.host));
    }
    assert_eq!(
        base_url(connector("stripe").unwrap(), &BTreeMap::new()),
        Ok("https://api.stripe.com".into())
    );

    assert_eq!(validate_param(&TOKEN, ""), Err(ENTER_TOKEN));
    assert_eq!(
        validate_param(&TOKEN, " ghp_abcdefgh\n"),
        Ok("ghp_abcdefgh".into())
    );
    assert_eq!(validate_param(&TOKEN, "short"), Err(TOKEN_SHAPE));
    assert_eq!(validate_param(&TOKEN, "abcd\nefgh"), Err(TOKEN_SHAPE));
    assert_eq!(validate_param(&TOKEN, "abcd\tefgh"), Err(TOKEN_SHAPE));
    assert_eq!(validate_param(&TOKEN, "abcd efgh"), Err(TOKEN_SHAPE));
    assert_eq!(validate_param(&TOKEN, "abcdéfghij"), Err(TOKEN_SHAPE));
    for value in ["abcd\"efgh", "abcdefgh\", oauth_token=\"x", "abcd\\efgh"] {
        assert_eq!(validate_param(&TOKEN, value), Err(TOKEN_SHAPE), "{value}");
    }
    assert_eq!(
        validate_param(&TOKEN, &"x".repeat(4096)).map(|t| t.len()),
        Ok(4096)
    );
    assert_eq!(validate_param(&TOKEN, &"x".repeat(4097)), Err(TOKEN_SHAPE));
    // M1: the copy names the minimum.
    assert!(TOKEN_SHAPE.contains("8 characters"));
    assert!(host_declared("API.GITHUB.COM"));
    assert_eq!(USER_AGENT, "bruhs-ai");
}
