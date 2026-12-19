use super::*;
#[tokio::test]
async fn token_lookup_targets_the_fixed_api_and_bounds_the_response() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let link = link("https://github.com/acme/board/pull/23").unwrap();
    let req = github_request(&link.endpoint, "fixture-only")
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(
        req.url().as_str(),
        "https://api.github.com/repos/acme/board/issues/23"
    );
    assert_eq!(req.headers()["authorization"], "Bearer fixture-only");
    for (body, accepted) in [
        (r#"{"title":"Radar","body":null}"#.to_owned(), true),
        (
            format!(
                r#"{{"title":"Radar","body":"{}"}}"#,
                "x".repeat(MAX_SUBJECT_BYTES)
            ),
            false,
        ),
    ] {
        let server = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let addr = server.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut stream, _) = server.accept().await.unwrap();
            let mut buf = [0; 2048];
            let _ = stream.read(&mut buf).await.unwrap();
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).await.unwrap();
            let _ = stream.write_all(body.as_bytes()).await;
        });
        let request = crate::http_client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{addr}/"));
        assert_eq!(github_subject(request).await.is_some(), accepted);
        task.await.unwrap();
    }
}
#[test]
fn link_subjects_are_pinned_to_supported_forges_and_deduplicated() {
    let text = "https://github.com.evil.test/a/b/pull/2 https://me@github.com/a/b/pull/2 https://gitlab.com:8443/x/y/-/issues/8 https://github.com/a/b/pull/3?view=1#review, https://github.com/a/b/pull/3 https://gitlab.com/g/sub/proj/-/merge_requests/42/diffs). https://github.com/a/b/issues/4";
    let found = links(text);
    assert_eq!(
        found
            .iter()
            .map(|l| l.endpoint.as_str())
            .collect::<Vec<_>>(),
        [
            "repos/a/b/issues/3",
            "projects/g%2Fsub%2Fproj/merge_requests/42"
        ]
    );
    assert_eq!(found[0].url.as_str(), "https://github.com/a/b/pull/3");
}
