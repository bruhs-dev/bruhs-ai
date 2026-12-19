use super::*;
#[test]
fn api_client_curl_import_never_executes_or_reads_files() {
    let request=import_curl("curl 'https://example.test/graphql?a=b&c=d' -X POST -H 'Content-Type: application/json' --data-raw '{\"query\":\"query($id: ID!) { user(id: $id) { name } }\"}'").unwrap();
    assert_eq!(request.method, "POST");
    assert!(request.url.ends_with("a=b&c=d"));
    assert!(request.body.contains("$id"));
    for input in [
        "curl https://example.test/; touch /tmp/never-executed",
        "curl $(cat /tmp/private)",
        "curl https://example.test/ -d @/tmp/private",
        "curl https://example.test/ --config /tmp/private",
        "curl https://example.test/ --upload-file /tmp/private",
        "curl https://example.test/ -L",
        "curl https://example.test/ https://second.test/",
        "curl https://example.test/ | sh",
    ] {
        assert!(import_curl(input).is_err(), "{input}");
    }
}
#[test]
fn api_client_templates_do_not_recursively_expand_and_tree_paths_do_not_collide() {
    assert_eq!(template("{{a}}", |_| Ok("{{b}}".into())).unwrap(), "{{b}}");
    let body = r#"{"a/b":{"~key":[null,9223372036854775807]},"a":{"b":false}}"#;
    let expanded = BTreeSet::from([String::new(), "/a~1b".into(), "/a~1b/~0key".into()]);
    let lines = json_tree_lines(body, &expanded).unwrap();
    assert!(lines
        .iter()
        .any(|line| line.pointer == "/a~1b/~0key/1" && line.text.contains("9223372036854775807")));
    assert!(!lines.iter().any(|line| line.pointer == "/a/b"));
}
#[test]
fn api_client_approval_substitutes_ordinary_values_and_exposes_invisible_controls() {
    let proposal = ApiProposal {
        id: Uuid::nil(),
        project_path: "/fixture".into(),
        thread_id: "thread".into(),
        destination: "http://fixture.invalid/".into(),
        request: ApiRequest {
            headers: vec![ApiHeader {
                name: "Authorization".into(),
                value: "Bearer {{key}}".into(),
            }],
            body: "{{name}}".into(),
            ..Default::default()
        },
        environment: ApiEnvironment {
            values: BTreeMap::from([("name".into(), "Ada\u{202e}hidden".into())]),
            secrets: BTreeMap::from([("key".into(), "dev key".into())]),
        },
        state: ApiProposalState::Pending,
    };
    let review = api_approval_review(&proposal);
    assert!(review.contains("Bearer [keychain: dev key]"));
    assert!(review.contains(r"Ada\u{202e}hidden"));
    assert!(!review.contains('\u{202e}'));
}
#[test]
fn api_client_curl_preserves_implicit_body_headers_and_explicit_json_overrides() {
    for flag in ["-d", "--data", "--data-raw", "--data-binary"] {
        let request = import_curl(&format!("curl https://fixture.invalid/ {flag} 'a=b'")).unwrap();
        assert!(request
            .headers
            .iter()
            .any(|header| header.name.eq_ignore_ascii_case("content-type")
                && header.value == "application/x-www-form-urlencoded"));
    }
    for command in [
        "curl https://fixture.invalid/ --json '{}' -H 'Content-Type: application/vnd.api+json'",
        "curl https://fixture.invalid/ -H 'Content-Type: application/vnd.api+json' --json '{}'",
    ] {
        let request = import_curl(command).unwrap();
        assert_eq!(
            request
                .headers
                .iter()
                .filter(|header| header.name.eq_ignore_ascii_case("content-type"))
                .count(),
            1
        );
        assert!(request
            .headers
            .iter()
            .any(|header| header.name.eq_ignore_ascii_case("content-type")
                && header.value == "application/vnd.api+json"));
    }
    assert!(import_curl("curl https://fixture.invalid/ -d '' -d x").is_err());
}
