use super::super::{connector, APP_GITHUB_GRAPHQL_WRITES, CONNECTORS};
use super::*;
use serde_json::json;

fn call(app: &str, method: &str, path: &str, body: Option<Value>) -> AppCall {
    AppCall {
        app: app.into(),
        account: None,
        method: method.into(),
        path: path.into(),
        query: BTreeMap::new(),
        body,
    }
}

fn outcome(
    app: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Result<AppAction, &'static str> {
    classify(connector(app).unwrap(), &call(app, method, path, body))
}

/// The class of an allowlisted call; panics with the refusal otherwise.
fn action(app: &str, method: &str, path: &str, body: Option<Value>) -> AppAction {
    outcome(app, method, path, body)
        .unwrap_or_else(|refusal| panic!("{app} {method} {path}: {refusal}"))
}

#[test]
fn paths_never_leave_the_app() {
    let ok = |path: &str| validate_path(path).is_ok();
    assert!(
        ok("/repos/o/r/issues") && ok("/v1/databases/abc%2D1/query") && ok("/api/chat.postMessage")
    );
    for bad in [
        "repos",
        "//evil.com/x",
        "/a/../b",
        "/a/./b",
        "/a//b",
        "/a?b=1",
        "/a#b",
        "/a\\b",
        "/a b",
        "/%2e%2e/x",
        "/a%2Fb",
        "/a%5cb",
        "/a%3fb",
        "/a%00",
        "/a%4",
        "/@evil.com",
        "/x\u{7f}",
    ] {
        assert!(!ok(bad), "{bad}");
    }
    assert!(!ok(&format!("/{}", "a".repeat(MAX_PATH_BYTES))));
}

#[test]
fn paths_normalize_to_one_form() {
    assert_eq!(
        normalize_path("/v1/databases/abc%2D1/query"),
        Ok("/v1/databases/abc-1/query".into())
    );
    assert_eq!(
        normalize_path("/repos/o/r/pulls/1/%6Derge"),
        Ok("/repos/o/r/pulls/1/merge".into())
    );
    // Other escapes stay escaped, with upper-case hex.
    assert_eq!(
        normalize_path("/files/a%2cb%c3%a9"),
        Ok("/files/a%2Cb%C3%A9".into())
    );
    assert_eq!(normalize_path("/%2e%2E/x"), Err(APP_PATH));
    assert_eq!(normalize_path("/a/%2E"), Err(APP_PATH));
    assert_eq!(normalize_path("/a%2Fb"), Err(APP_PATH_ESCAPE));
    assert_eq!(normalize_path("/a%40b"), Err(APP_PATH_ESCAPE));
    assert_eq!(normalize_path("/a%0A"), Err(APP_PATH_ESCAPE));
    assert_eq!(normalize_path("/a/"), Err(APP_PATH));
    assert_eq!(normalize_path("/"), Err(APP_PATH));
    assert_eq!(normalize_path("/caf\u{e9}"), Err(APP_PATH));
    // Ruling A, I1, M2, M6: matrix parameters, a second decoding and
    // characters a URL builder would escape are refused, raw or escaped.
    for raw in [
        "/a;x/b", "/a/b;", "/a{b}", "/a<b>", "/a|b", "/a^b", "/a\"b", "/a`b",
    ] {
        assert_eq!(normalize_path(raw), Err(APP_PATH), "{raw}");
    }
    for escaped in [
        "/a%3Bx/b",
        "/a%3bx",
        "/repos/o/r/pulls/1/%256Derge",
        "/a%25",
    ] {
        assert_eq!(normalize_path(escaped), Err(APP_PATH_ESCAPE), "{escaped}");
    }
}

#[test]
fn calls_are_bounded_before_they_reach_an_app() {
    let call = |method: &str, body: Option<Value>| AppCall {
        app: "github".into(),
        account: None,
        method: method.into(),
        path: "/v1/pages".into(),
        query: BTreeMap::new(),
        body,
    };
    assert!(validate_call(&call("POST", Some(json!({"a": 1})))).is_ok());
    assert_eq!(validate_call(&call("HEAD", None)), Err(APP_METHOD));
    assert_eq!(validate_call(&call("get", None)), Err(APP_METHOD));
    assert_eq!(
        validate_call(&call("GET", Some(json!({})))),
        Err(APP_GET_BODY)
    );
    assert_eq!(
        validate_call(&call("DELETE", Some(json!({})))),
        Err(APP_GET_BODY)
    );
    assert_eq!(
        validate_call(&call("POST", Some(json!("x".repeat(APP_BODY_MAX_BYTES))))),
        Err(APP_BODY_TOO_LARGE)
    );
    // Stripe reads form fields, so a JSON body would be dropped.
    let mut stripe = call("POST", Some(json!({"email": "a@b.test"})));
    stripe.app = "stripe".into();
    stripe.path = "/v1/customers".into();
    assert_eq!(validate_call(&stripe), Err(APP_QUERY_ONLY));
    stripe.body = None;
    stripe.query.insert("email".into(), json!("a@b.test"));
    assert!(validate_call(&stripe).is_ok());
    let mut many = call("GET", None);
    many.query = (0..51).map(|i| (format!("k{i}"), json!(1))).collect();
    assert_eq!(validate_call(&many), Err(APP_QUERY_TOO_LARGE));
    let mut nested = call("GET", None);
    nested.query.insert("a".into(), json!({"b": 1}));
    assert_eq!(validate_call(&nested), Err(APP_QUERY_VALUES));
    assert!(serde_json::from_value::<AppCall>(
        json!({"app": "github", "method": "GET", "path": "/v1/x", "headers": {}})
    )
    .is_err());

    let mut bad_path = call("GET", None);
    bad_path.path = "x".into();
    assert_eq!(validate_call(&bad_path), Err(APP_PATH));
    let mut long_value = call("GET", None);
    long_value
        .query
        .insert("q".into(), json!("x".repeat(MAX_QUERY_ITEM_BYTES + 1)));
    assert_eq!(validate_call(&long_value), Err(APP_QUERY_VALUES));
    let mut big = call("GET", None);
    big.query = (0..5)
        .map(|i| (format!("k{i}"), json!("x".repeat(1000))))
        .collect();
    assert_eq!(validate_call(&big), Err(APP_QUERY_TOO_LARGE));
    let mut fine = call("GET", None);
    fine.query = BTreeMap::from([
        ("page_size".into(), json!(50)),
        ("archived".into(), json!(false)),
    ]);
    assert!(validate_call(&fine).is_ok());
    // The query can't change the method the gate saw (F4).
    for key in [
        "_method",
        "_METHOD",
        "X-HTTP-Method-Override",
        "method-override",
    ] {
        let mut sneaky = call("GET", None);
        sneaky.query.insert(key.into(), json!("DELETE"));
        assert_eq!(validate_call(&sneaky), Err(APP_QUERY_METHOD), "{key}");
    }
    // A model-written "as" or "host" never parses.
    for field in ["as", "host", "token"] {
        let mut input = json!({"app": "github", "method": "GET", "path": "/v1/x"});
        input[field] = json!("x");
        assert!(serde_json::from_value::<AppCall>(input).is_err(), "{field}");
    }
    // M7: the account a call names is 1 to 64 characters.
    for (account, verdict) in [
        ("ws", Ok(())),
        (&*"é".repeat(MAX_ACCOUNT_CHARS), Ok(())),
        (&*"a".repeat(MAX_ACCOUNT_CHARS + 1), Err(APP_ACCOUNT_SHAPE)),
        ("", Err(APP_ACCOUNT_SHAPE)),
        // Fix round 2: control and bidi characters would show differently
        // on the card than the name the lookup matches.
        ("me\nyou", Err(APP_ACCOUNT_SHAPE)),
        ("me\u{7}", Err(APP_ACCOUNT_SHAPE)),
        ("\u{202e}em", Err(APP_ACCOUNT_SHAPE)),
        ("me\u{2066}x\u{2069}", Err(APP_ACCOUNT_SHAPE)),
        ("me\u{200b}", Err(APP_ACCOUNT_SHAPE)),
        ("Acme Café", Ok(())),
    ] {
        let mut named = call("GET", None);
        named.account = Some(account.to_string());
        assert_eq!(validate_call(&named), verdict, "{account}");
    }
}

#[test]
fn calls_are_classified_by_app_rules() {
    assert_eq!(
        action("github", "GET", "/repos/o/r/issues", None),
        AppAction::Read
    );
    assert_eq!(
        action(
            "github",
            "POST",
            "/repos/o/r/issues/1/comments",
            Some(json!({}))
        ),
        AppAction::SendAsOwner
    );
    assert_eq!(
        action("github", "PUT", "/repos/o/r/pulls/3/merge", None),
        AppAction::Delivery
    );
    assert_eq!(
        action("github", "POST", "/repos/o/r/pulls", Some(json!({}))),
        AppAction::Delivery
    );
    assert_eq!(
        action(
            "github",
            "PUT",
            "/repos/o/r/contents/src/a.rs",
            Some(json!({}))
        ),
        AppAction::Delivery
    );
    assert_eq!(
        action(
            "github",
            "POST",
            "/graphql",
            Some(json!({"query": "{ viewer { login } }"}))
        ),
        AppAction::Read
    );
    // Final review A1 I1: GitHub writes go by REST only.
    assert_eq!(
        outcome(
            "github",
            "POST",
            "/graphql",
            Some(json!({"query": "mutation { mergePullRequest(input: {}) { clientMutationId } }"}))
        ),
        Err(APP_GITHUB_GRAPHQL_WRITES)
    );
    assert_eq!(
        action("slack", "GET", "/api/conversations.history", None),
        AppAction::Read
    );
    assert_eq!(
        action("slack", "POST", "/api/users.info", Some(json!({}))),
        AppAction::Read
    );
    assert_eq!(
        action("slack", "POST", "/api/chat.postMessage", Some(json!({}))),
        AppAction::SendAsOwner
    );
    assert_eq!(
        action("slack", "GET", "/api/chat.postMessage", None),
        AppAction::SendAsOwner
    );
    assert_eq!(
        action("stripe", "POST", "/v1/refunds", Some(json!({}))),
        AppAction::SendAsOwner
    );
    assert_eq!(
        action("stripe", "POST", "/v1/customers", Some(json!({}))),
        AppAction::Write
    );
    assert_eq!(
        action(
            "linear",
            "POST",
            "/graphql",
            Some(json!({"query": "query { viewer { id } }"}))
        ),
        AppAction::Read
    );
    assert_eq!(
        action(
            "linear",
            "POST",
            "/graphql",
            Some(json!({"query": "mutation { issueCreate(input: {}) { success } }"}))
        ),
        AppAction::SendAsOwner
    );
    assert_eq!(
        action(
            "cloudflare",
            "DELETE",
            "/client/v4/zones/z/dns_records/r",
            None
        ),
        AppAction::SendAsOwner
    );
    assert!(
        path_glob("/repos/*/*/contents/**", "/repos/o/r/contents/a/b/c")
            && !path_glob("/repos/*/*/pulls", "/repos/o/r/pulls/1")
    );
    assert!(
        path_glob("/api/*.list", "/api/conversations.list")
            && !path_glob("/api/*.list", "/api/x/y.list")
    );
}

#[test]
fn escapes_and_case_never_dodge_a_rule() {
    // F4: the allowlist sees the path the app routes.
    assert_eq!(
        action("github", "PUT", "/repos/o/r/pulls/1/%6Derge", None),
        AppAction::Delivery
    );
    assert_eq!(
        action("github", "PUT", "/REPOS/o/r/PULLS/1/MERGE", None),
        AppAction::Delivery
    );
    assert_eq!(
        action("stripe", "POST", "/v1/re%66unds", Some(json!({}))),
        AppAction::SendAsOwner
    );
    let mutation = json!({"query": "mutation { updateRef(input: {}) { clientMutationId } }"});
    assert_eq!(
        outcome("github", "POST", "/graph%71l", Some(mutation)),
        Err(APP_GITHUB_GRAPHQL_WRITES)
    );
    // I2: methods match in any case, so a lower-case one can't slip by.
    assert_eq!(
        action("github", "put", "/repos/o/r/pulls/1/merge", None),
        AppAction::Delivery
    );
    assert_eq!(
        action("slack", "get", "/api/chat.postMessage", None),
        AppAction::SendAsOwner
    );
    assert!(outcome("github", "post", "/user/keys", Some(json!({}))).is_err());
    assert_eq!(
        outcome("github", "HEAD", "/user", None),
        Err(connector("github").unwrap().unlisted)
    );
    // A path that doesn't normalize is refused with its reason.
    assert_eq!(outcome("github", "GET", "/%2e%2E/x", None), Err(APP_PATH));
    assert_eq!(
        outcome("github", "POST", "/repos;x/o/r/issues", Some(json!({}))),
        Err(APP_PATH)
    );
    // Globs: `**` takes any number of segments, literals ignore case.
    assert!(
        path_glob("/a/**", "/a")
            && path_glob("/a/**/z", "/a/b/c/z")
            && !path_glob("/a/**/z", "/a/b/c")
    );
    assert!(
        path_glob("/api/*.LIST", "/api/users.list")
            && !path_glob("/api/*.list", "/api/users.listx")
    );
    assert!(path_glob("/*/*-*", "/x/a-b-c") && !path_glob("/x", "/x/y"));
}

#[test]
fn graphql_takes_its_document_only_from_a_post_body() {
    let with_query = |app: &str, path: &str, key: &str, value: Value| {
        let mut call = call(
            app,
            "POST",
            path,
            Some(json!({"query": "{ viewer { login } }"})),
        );
        call.query.insert(key.into(), value);
        classify(connector(app).unwrap(), &call)
    };
    // C2: a mutation, operation name or variables in the URL query never ride along.
    for (app, path) in [("github", "/graphql"), ("linear", "/graphql")] {
        assert_eq!(
            with_query(app, path, "query", json!("mutation { a }")),
            Err(APP_GRAPHQL_SHAPE),
            "{app}"
        );
        assert_eq!(
            with_query(app, path, "operationName", json!("B")),
            Err(APP_GRAPHQL_SHAPE),
            "{app}"
        );
        assert_eq!(
            with_query(app, path, "variables", json!("{}")),
            Err(APP_GRAPHQL_SHAPE),
            "{app}"
        );
        // F5, now refused outright: no other method reaches GraphQL.
        for method in ["GET", "PUT", "PATCH", "DELETE"] {
            assert_eq!(
                outcome(app, method, path, None),
                Err(APP_GRAPHQL_SHAPE),
                "{app} {method}"
            );
        }
        // No body, or one that isn't readable, is never a read.
        assert_eq!(
            outcome(app, "POST", path, None),
            Err(APP_GRAPHQL_SHAPE),
            "{app}"
        );
        assert_ne!(
            outcome(app, "POST", path, Some(json!({"query": "{ a "}))),
            Ok(AppAction::Read),
            "{app}"
        );
    }
    assert_eq!(
        outcome(
            "github",
            "POST",
            "/graphql",
            Some(json!({"query": "subscription { a }"}))
        ),
        Err(APP_GITHUB_GRAPHQL_WRITES)
    );
}

/// Final review A1 I1: a GitHub mutation would be Delivery, which runs
/// without a card for a bruh with Can deliver but not Send as me, so a
/// comment or approval sent over GraphQL would skip the card REST gets.
#[test]
fn github_graphql_takes_queries_only() {
    for document in [
            "mutation { addComment(input: {subjectId: \"I_1\", body: \"fixed\"}) { clientMutationId } }",
            "mutation { a: addPullRequestReview(input: {event: APPROVE}) { clientMutationId } }",
            "mutation { createSponsorship(input: {}) { clientMutationId } }",
            "query A { viewer { login } } mutation B { createIssue(input: {}) { clientMutationId } }",
            "subscription { a }",
            "{ a ",
        ] {
            assert_eq!(
                outcome("github", "POST", "/graphql", Some(json!({"query": document}))),
                Err(APP_GITHUB_GRAPHQL_WRITES),
                "{document}"
            );
        }
    assert_eq!(
        action(
            "github",
            "POST",
            "/graphql",
            Some(json!({"query": "query { viewer { login } }"}))
        ),
        AppAction::Read
    );
}

/// Final review A1 I2: a GraphQL field is selected only by its literal
/// name, so an alias or a fragment can't hide one the rule refuses, in
/// a mutation or a query.
#[test]
fn graphql_never_names_a_credential_field() {
    for (app, path, document) in [
            ("linear", "/graphql", "mutation { w: webhookCreate(input: {url: \"https://x.test\"}) { success } }"),
            ("linear", "/graphql", "mutation { ...U } fragment U on Mutation { webhookUpdate(id: \"1\", input: {}) { success } }"),
            ("linear", "/graphql", "{ ...W } fragment W on Query { hooks: webhooks { nodes { s: secret } } }"),
            ("linear", "/graphql", "{ w: webhook(id: \"1\") { id } }"),
            ("linear", "/graphql", "mutation { apiKeyCreate(input: {}) { success } }"),
            ("linear", "/graphql", "mutation { oauthClientRotateSecret(id: \"1\") { success } }"),
        ] {
            assert_eq!(
                outcome(app, "POST", path, Some(json!({"query": document}))),
                Err(APP_CREDENTIAL_REFUSED),
                "{app} {document}"
            );
        }
    // Names inside strings and comments aren't fields; other calls go on.
    for (app, path, document, class) in [
        (
            "linear",
            "/graphql",
            "{ issues(filter: {title: {contains: \"webhook secret\"}}) { nodes { id } } }",
            AppAction::Read,
        ),
        (
            "linear",
            "/graphql",
            "mutation { issueCreate(input: {title: \"x\"}) { success } }",
            AppAction::SendAsOwner,
        ),
    ] {
        assert_eq!(
            outcome(app, "POST", path, Some(json!({"query": document}))),
            Ok(class),
            "{app} {document}"
        );
    }
}

/// Final review A1 M2: a stored-document key would make the app run a
/// document the classifier never read, so the body holds the document,
/// its variables and its operation name only.
#[test]
fn graphql_bodies_hold_only_the_document() {
    for (app, path) in [("github", "/graphql"), ("linear", "/graphql")] {
        for body in [
            json!({"query": "{ a }", "doc_id": "1"}),
            json!({"query": "{ a }", "documentId": "1"}),
            json!({"query": "{ a }", "id": "1"}),
            json!({"query": "{ a }", "queryId": "1"}),
            json!({"query": "{ a }", "extensions": {"persistedQuery": {"sha256Hash": "x"}}}),
            json!({"doc_id": "1"}),
            json!({"query": 5}),
            json!([{"query": "{ a }"}]),
            json!("{ a }"),
            // An unterminated string can't be read, so nothing in it is checked.
            json!({"query": "{ a(s: \"x }"}),
        ] {
            assert_eq!(
                outcome(app, "POST", path, Some(body.clone())),
                Err(APP_GRAPHQL_SHAPE),
                "{app} {body}"
            );
        }
        assert_eq!(
            outcome(
                app,
                "POST",
                path,
                Some(json!({
                    "query": "query Q($n: Int) { a(n: $n) }",
                    "variables": {"n": 1},
                    "operationName": "Q"
                }))
            ),
            Ok(AppAction::Read),
            "{app}"
        );
    }
}

#[test]
fn allowed_money_and_send_actions_are_sent_as_the_owner() {
    for (app, method, path) in [
        ("stripe", "POST", "/v1/charges"),
        ("stripe", "POST", "/v1/payment_intents"),
        ("stripe", "POST", "/v1/payment_intents/pi_1/confirm"),
        ("stripe", "POST", "/v1/payment_intents/pi_1/capture"),
        ("stripe", "POST", "/v1/charges/ch_1/capture"),
        ("stripe", "POST", "/v1/subscriptions"),
        ("stripe", "POST", "/v1/subscriptions/sub_1"),
        ("stripe", "DELETE", "/v1/subscriptions/sub_1"),
        ("stripe", "POST", "/v1/invoices/in_1/send"),
        ("stripe", "POST", "/v1/invoices/in_1/pay"),
        ("stripe", "POST", "/v1/invoices/in_1/finalize"),
        ("stripe", "POST", "/v1/invoices/in_1/void"),
        ("stripe", "POST", "/v1/transfers"),
        ("stripe", "POST", "/v1/transfers/tr_1/reversals"),
        ("stripe", "POST", "/v1/credit_notes"),
        ("stripe", "POST", "/v1/payouts"),
        ("figma", "POST", "/v1/files/f/comments"),
        ("figma", "POST", "/v1/files/f/comments/1/reactions"),
        ("github", "POST", "/repos/o/r/issues"),
        ("github", "PATCH", "/repos/o/r/issues/1"),
        ("github", "POST", "/repos/o/r/pulls/1/reviews"),
        ("slack", "POST", "/api/chat.update"),
        ("slack", "POST", "/api/reactions.add"),
    ] {
        assert_eq!(
            action(app, method, path, Some(json!({}))),
            AppAction::SendAsOwner,
            "{app} {method} {path}"
        );
    }
    for (method, path) in [
        ("PUT", "/repos/o/r/pulls/1/update-branch"),
        ("POST", "/repos/o/r/git/refs"),
        ("PATCH", "/repos/o/r/git/refs/heads/main"),
    ] {
        assert_eq!(
            action("github", method, path, Some(json!({}))),
            AppAction::Delivery,
            "{method} {path}"
        );
    }
    for (app, method, path, class) in [
        // N1: invoices and invoice items can charge or email a customer.
        ("stripe", "POST", "/v1/invoices", AppAction::SendAsOwner),
        (
            "stripe",
            "POST",
            "/v1/invoices/in_1",
            AppAction::SendAsOwner,
        ),
        ("stripe", "POST", "/v1/invoiceitems", AppAction::SendAsOwner),
        ("stripe", "POST", "/v1/customers/cus_1", AppAction::Write),
        ("stripe", "POST", "/v1/products/prod_1", AppAction::Write),
        (
            "cloudflare",
            "POST",
            "/client/v4/zones/z/dns_records",
            AppAction::SendAsOwner,
        ),
        ("figma", "GET", "/v1/files/f/nodes", AppAction::Read),
    ] {
        assert_eq!(
            action(app, method, path, Some(json!({}))),
            class,
            "{app} {method} {path}"
        );
    }
    // N1: a bruh can't set a Stripe customer's balance, in the query
    // (where Stripe parameters go) or the body, in any case or nesting.
    let stripe = connector("stripe").unwrap();
    for path in ["/v1/customers", "/v1/customers/cus_1"] {
        for key in ["balance", "BALANCE", "balance[x]"] {
            let mut in_query = call("stripe", "POST", path, None);
            in_query.query.insert(key.into(), json!(500));
            assert_eq!(
                classify(stripe, &in_query),
                Err(APP_FIELD_REFUSED),
                "{path} {key}"
            );
            let in_body = call(
                "stripe",
                "POST",
                path,
                Some(Value::Object(serde_json::Map::from_iter([(
                    key.to_string(),
                    json!(500),
                )]))),
            );
            assert_eq!(
                classify(stripe, &in_body),
                Err(APP_FIELD_REFUSED),
                "{path} {key}"
            );
        }
        let mut fine = call("stripe", "POST", path, None);
        fine.query.insert("name".into(), json!("Ann"));
        fine.query.insert("balance_note".into(), json!("x"));
        assert_eq!(classify(stripe, &fine), Ok(AppAction::Write), "{path}");
    }
    // Nothing unlisted is ever a read, or anything else.
    for connector in &CONNECTORS {
        for method in APP_METHODS {
            let refused = classify(
                connector,
                &call(connector.id, method, "/no/such/endpoint", None),
            );
            assert_eq!(
                refused,
                Err(connector.unlisted),
                "{} {method}",
                connector.id
            );
        }
    }
}

/// Final review A1 M3 and M4: a post can't show as someone else, and a
/// write that would notify people or redirect mail asks like a send.
#[test]
fn sends_never_speak_as_someone_else_and_writes_never_notify() {
    let with_key = |app: &str, method: &str, path: &str, key: &str, in_query: bool| {
        let mut call = call(app, method, path, None);
        if in_query {
            call.query.insert(key.into(), json!("x"));
        } else {
            call.body = Some(Value::Object(serde_json::Map::from_iter([(
                key.to_string(),
                json!("x"),
            )])));
        }
        classify(connector(app).unwrap(), &call)
    };
    for path in [
        "/api/chat.postMessage",
        "/api/chat.update",
        "/api/chat.scheduleMessage",
    ] {
        for key in ["username", "icon_url", "icon_emoji", "as_user", "USERNAME"] {
            assert_eq!(
                with_key("slack", "POST", path, key, false),
                Err(APP_FIELD_REFUSED),
                "{path} {key}"
            );
            assert_eq!(
                with_key("slack", "GET", path, key, true),
                Err(APP_FIELD_REFUSED),
                "{path} {key}"
            );
        }
        assert_eq!(
            with_key("slack", "POST", path, "text", false),
            Ok(AppAction::SendAsOwner),
            "{path}"
        );
    }
    assert_eq!(
        with_key("stripe", "POST", "/v1/customers/cus_1", "email", true),
        Err(APP_FIELD_REFUSED)
    );
    // A new Stripe customer may have an email; nothing is sent to it yet.
    assert_eq!(
        with_key("stripe", "POST", "/v1/customers", "email", true),
        Ok(AppAction::Write)
    );
    // A DNS change can capture the owner's mail and password resets.
    for (method, path) in [
        ("POST", "/client/v4/zones/z/dns_records"),
        ("PUT", "/client/v4/zones/z/dns_records/r"),
        ("PATCH", "/client/v4/zones/z/dns_records/r"),
        ("DELETE", "/client/v4/zones/z/dns_records/r"),
    ] {
        let body = (method != "DELETE").then(|| json!({}));
        assert_eq!(
            action("cloudflare", method, path, body),
            AppAction::SendAsOwner,
            "{method} {path}"
        );
    }
}

/// Endpoints that alias an allowlisted one, make, read or change a
/// credential, key or webhook, or move money, code or access in ways
/// the catalog doesn't name yet (F6, review C1, C3, I3, I4). Each must be
/// refused; the allowlist refuses them by construction.
const REFUSED: &[(&str, &str, &str)] = &[
    // C1: GitHub's id aliases.
    ("github", "PUT", "/repositories/1/pulls/1/merge"),
    ("github", "PUT", "/repositories/1/contents/a.rs"),
    ("github", "GET", "/repositories/1/issues"),
    ("github", "POST", "/repositories/1/keys"),
    ("github", "POST", "/repositories/1/hooks"),
    ("github", "PUT", "/repositories/1/actions/secrets/X"),
    ("github", "PUT", "/repositories/1/environments/p/secrets/X"),
    ("github", "POST", "/organizations/1/hooks"),
    (
        "github",
        "POST",
        "/organizations/1/actions/runners/registration-token",
    ),
    // F6 (a): GitHub keys, hooks, secrets and runner tokens.
    ("github", "POST", "/user/keys"),
    ("github", "POST", "/user/gpg_keys"),
    ("github", "POST", "/user/ssh_signing_keys"),
    ("github", "POST", "/repos/o/r/keys"),
    ("github", "POST", "/repos/o/r/hooks"),
    ("github", "GET", "/repos/o/r/hooks"),
    ("github", "PATCH", "/repos/o/r/hooks/1/config"),
    ("github", "POST", "/orgs/o/hooks"),
    ("github", "PATCH", "/orgs/o/hooks/1"),
    ("github", "PUT", "/repos/o/r/actions/secrets/X"),
    ("github", "PUT", "/orgs/o/actions/secrets/X"),
    ("github", "PUT", "/repos/o/r/environments/prod/secrets/X"),
    ("github", "PUT", "/repos/o/r/dependabot/secrets/X"),
    ("github", "PUT", "/orgs/o/dependabot/secrets/X"),
    ("github", "PUT", "/user/codespaces/secrets/X"),
    (
        "github",
        "POST",
        "/repos/o/r/actions/runners/registration-token",
    ),
    (
        "github",
        "POST",
        "/orgs/o/actions/runners/registration-token",
    ),
    ("github", "POST", "/repos/o/r/actions/runners/remove-token"),
    (
        "github",
        "POST",
        "/repos/o/r/actions/runners/generate-jitconfig",
    ),
    // I3: GitHub.
    ("github", "PUT", "/repos/o/r/codespaces/secrets/X"),
    ("github", "PUT", "/orgs/o/codespaces/secrets/X"),
    ("github", "POST", "/app-manifests/c/conversions"),
    ("github", "POST", "/orgs/o/personal-access-token-requests"),
    ("github", "POST", "/orgs/o/personal-access-tokens/1"),
    ("github", "POST", "/orgs/o/private-registries"),
    ("github", "PUT", "/orgs/o/private-registries/r"),
    (
        "github",
        "POST",
        "/enterprises/e/actions/runners/registration-token",
    ),
    (
        "github",
        "POST",
        "/enterprises/e/actions/runners/remove-token",
    ),
    (
        "github",
        "POST",
        "/enterprises/e/actions/runners/generate-jitconfig",
    ),
    ("github", "PUT", "/repos/o/r/actions/oidc/customization/sub"),
    // F6 (b) and I4: GitHub access, code and run changes not named yet.
    ("github", "PUT", "/repos/o/r/collaborators/eve"),
    ("github", "PATCH", "/repos/o/r"),
    ("github", "DELETE", "/repos/o/r"),
    ("github", "POST", "/repos/o/r/transfer"),
    ("github", "POST", "/repos/o/r/dispatches"),
    (
        "github",
        "POST",
        "/repos/o/r/actions/workflows/ci.yml/dispatches",
    ),
    ("github", "POST", "/repos/o/r/merges"),
    ("github", "DELETE", "/repos/o/r/contents/a.rs"),
    ("github", "DELETE", "/repos/o/r/git/refs/heads/main"),
    ("github", "POST", "/repos/o/r/merge-upstream"),
    ("github", "POST", "/repos/o/r/branches/main/rename"),
    ("github", "POST", "/repos/o/r/releases"),
    ("github", "PUT", "/repos/o/r/branches/main/protection"),
    (
        "github",
        "POST",
        "/repos/o/r/branches/main/protection/enforce_admins",
    ),
    (
        "github",
        "DELETE",
        "/repos/o/r/branches/main/protection/required_signatures",
    ),
    ("github", "POST", "/repos/o/r/deployments"),
    ("github", "POST", "/repos/o/r/actions/runs/1/rerun"),
    (
        "github",
        "POST",
        "/repos/o/r/actions/runs/1/rerun-failed-jobs",
    ),
    ("github", "POST", "/repos/o/r/actions/runs/1/approve"),
    ("github", "PUT", "/orgs/o/memberships/eve"),
    ("github", "PUT", "/orgs/o/teams/t/repos/o/r"),
    ("github", "PUT", "/orgs/o/outside_collaborators/eve"),
    ("github", "PATCH", "/repos/o/r/invitations/1"),
    ("github", "GET", "/repos/o/r/tarball/main"),
    ("github", "GET", "/repos/o/r/actions/runs/1/logs"),
    // F6 (a) and I3: Cloudflare.
    ("cloudflare", "POST", "/client/v4/user/tokens"),
    ("cloudflare", "PUT", "/client/v4/user/tokens/t"),
    ("cloudflare", "PUT", "/client/v4/user/tokens/t/value"),
    ("cloudflare", "POST", "/client/v4/accounts/a/tokens"),
    ("cloudflare", "PUT", "/client/v4/accounts/a/tokens/t"),
    ("cloudflare", "PUT", "/client/v4/accounts/a/tokens/t/value"),
    (
        "cloudflare",
        "POST",
        "/client/v4/accounts/a/alerting/v3/destinations/webhooks",
    ),
    (
        "cloudflare",
        "POST",
        "/client/v4/accounts/a/access/service_tokens",
    ),
    (
        "cloudflare",
        "POST",
        "/client/v4/accounts/a/access/service_tokens/t/rotate",
    ),
    (
        "cloudflare",
        "POST",
        "/client/v4/accounts/a/access/service_tokens/t/refresh",
    ),
    (
        "cloudflare",
        "POST",
        "/client/v4/zones/z/access/service_tokens",
    ),
    (
        "cloudflare",
        "GET",
        "/client/v4/accounts/a/cfd_tunnel/t/token",
    ),
    (
        "cloudflare",
        "PUT",
        "/client/v4/accounts/a/workers/scripts/s/secrets",
    ),
    ("cloudflare", "PUT", "/client/v4/accounts/a/stream/webhook"),
    ("cloudflare", "POST", "/client/v4/accounts/a/logpush/jobs"),
    ("cloudflare", "POST", "/client/v4/zones/z/logpush/jobs"),
    // F6 (a), I3 and I4: Stripe.
    ("stripe", "POST", "/v1/webhook_endpoints"),
    ("stripe", "POST", "/v1/webhook_endpoints/we_1"),
    ("stripe", "POST", "/v1/ephemeral_keys"),
    ("stripe", "POST", "/v1/apps/secrets"),
    ("stripe", "GET", "/v1/apps/secrets/find"),
    ("stripe", "POST", "/v1/terminal/connection_tokens"),
    ("stripe", "POST", "/v1/accounts/acct_1/login_links"),
    ("stripe", "POST", "/v1/account_links"),
    ("stripe", "POST", "/v1/account_sessions"),
    ("stripe", "POST", "/v1/billing_portal/sessions"),
    ("stripe", "POST", "/v2/core/event_destinations"),
    ("stripe", "GET", "/v1/issuing/cards/ic_1"),
    ("stripe", "POST", "/v1/charges/ch_1/refund"),
    ("stripe", "POST", "/v1/charges/ch_1/refunds"),
    ("stripe", "POST", "/v1/topups"),
    ("stripe", "POST", "/v1/treasury/outbound_payments"),
    ("stripe", "POST", "/v1/treasury/outbound_transfers"),
    ("stripe", "POST", "/v1/payouts/po_1/reverse"),
    ("stripe", "POST", "/v1/application_fees/fee_1/refund"),
    ("stripe", "POST", "/v1/application_fees/fee_1/refunds"),
    ("stripe", "POST", "/v1/subscription_items"),
    ("stripe", "DELETE", "/v1/subscription_items/si_1"),
    ("stripe", "POST", "/v1/subscription_schedules"),
    (
        "stripe",
        "POST",
        "/v1/subscription_schedules/sub_sched_1/release",
    ),
    ("stripe", "POST", "/v1/quotes/qt_1/accept"),
    (
        "stripe",
        "POST",
        "/v1/payment_intents/pi_1/increment_authorization",
    ),
    // F6 (a) and I3: Slack.
    ("slack", "POST", "/api/apps.connections.open"),
    ("slack", "GET", "/api/apps.manifest.export"),
    ("slack", "GET", "/api/apps.permissions.list"),
    ("slack", "POST", "/api/oauth.v2.access"),
    ("slack", "POST", "/api/openid.connect.token"),
    ("slack", "POST", "/api/auth.revoke"),
    ("slack", "POST", "/api/tooling.tokens.rotate"),
    ("slack", "POST", "/api/admin.apps.approve"),
    ("slack", "GET", "/api/admin.apps.requests.list"),
    ("slack", "GET", "/api/rtm.connect"),
    ("slack", "GET", "/api/rtm.start"),
    ("figma", "POST", "/v2/webhooks"),
    ("figma", "PUT", "/v2/webhooks/1"),
    // I1: matrix parameters never reach a router that strips them.
    ("github", "POST", "/user/keys;x"),
    // F4: escapes and case don't get round it.
    ("github", "POST", "/user/%6Beys"),
    ("stripe", "POST", "/V1/WEBHOOK_ENDPOINTS"),
    ("github", "GET", "/a/../b"),
];

#[test]
fn credential_alias_and_unnamed_endpoints_are_refused() {
    for (app, method, path) in REFUSED {
        let body = (!matches!(*method, "GET" | "DELETE")).then(|| json!({}));
        let result = outcome(app, method, path, body);
        assert!(
            result.is_err(),
            "{app} {method} {path} classified as {result:?}"
        );
    }
    // A refused endpoint names its app; a bad path names the path.
    assert_eq!(
        outcome("github", "POST", "/user/keys", Some(json!({}))),
        Err("Bruhs can't call that endpoint of GitHub yet.")
    );
    assert_eq!(
        outcome("github", "POST", "/user/keys;x", Some(json!({}))),
        Err(APP_PATH)
    );
}

#[test]
fn graphql_writes_count_as_writes_however_they_are_written() {
    let op = |query: &str| graphql_operation(Some(&json!({"query": query})));
    assert_eq!(op("{ viewer { id } }"), GraphqlOperation::Query);
    assert_eq!(
        op("query Q { a(s: \"mutation\") }"),
        GraphqlOperation::Query
    );
    assert_eq!(op("# mutation\nquery { a }"), GraphqlOperation::Query);
    assert_eq!(
        op("fragment F on X { a } query { ...F }"),
        GraphqlOperation::Query
    );
    assert_eq!(
        op("query A { a } mutation B { b }"),
        GraphqlOperation::Mutation
    );
    assert_eq!(op("subscription { s }"), GraphqlOperation::Mutation);
    assert_eq!(
        op("\"\"\"doc\"\"\" mutation { b }"),
        GraphqlOperation::Mutation
    );
    assert_eq!(op("query { a "), GraphqlOperation::Mutation);
    assert_eq!(op("MUTATION { b }"), GraphqlOperation::Mutation);
    assert_eq!(
        graphql_operation(Some(&json!({"query": 5}))),
        GraphqlOperation::Mutation
    );
    assert_eq!(
        graphql_operation(Some(&json!([{"query": "{ a }"}]))),
        GraphqlOperation::Mutation
    );
    assert_eq!(graphql_operation(None), GraphqlOperation::Mutation);

    // Variables, defaults, escapes and block strings never hide a mutation.
    assert_eq!(
        op("query Q($a: In = {b: \"}\"}) @x(y: [1]) { a(b: $a) }"),
        GraphqlOperation::Query
    );
    assert_eq!(
        op("query { a(s: \"\\\" } mutation { b }\") }"),
        GraphqlOperation::Query
    );
    assert_eq!(
        op("query { a(s: \"\"\"x \\\"\"\" } mutation { b }\"\"\") }"),
        GraphqlOperation::Query
    );
    assert_eq!(op("query mutation { a }"), GraphqlOperation::Query);
    assert_eq!(op("{ a } mutation{b}"), GraphqlOperation::Mutation);
    assert_eq!(op("{ a } }"), GraphqlOperation::Mutation);
    assert_eq!(op("query Q($a: In = {) { a }"), GraphqlOperation::Mutation);
    assert_eq!(
        op("query { a(s: \"never ends) }"),
        GraphqlOperation::Mutation
    );
    assert_eq!(op("type Query { a: Int }"), GraphqlOperation::Mutation);
    assert_eq!(op(""), GraphqlOperation::Mutation);
    assert_eq!(op("# only a comment"), GraphqlOperation::Mutation);
}
