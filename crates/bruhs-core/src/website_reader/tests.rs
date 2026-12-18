use super::*;
#[test]
fn documentation_keeps_code_tables_and_resolved_links() {
    let (title, md) = extract(
            &Url::parse("https://example.org/start").unwrap(),
            r#"<title>Guide</title><base href="/docs/"><nav>Noise</nav><main><h1>Install</h1><pre><code class="language-bash">cargo build</code></pre><table><tr><th>Flag</th></tr><tr><td>release</td></tr></table><a href="flags">Flags</a><script>noise()</script></main>"#,
            View::Content,
        )
        .unwrap();
    assert_eq!(title, "Guide");
    for expected in [
        "# Install",
        "```bash",
        "cargo build",
        "|",
        "release",
        "https://example.org/docs/flags",
    ] {
        assert!(md.contains(expected), "{md}");
    }
    assert!(!md.contains("Noise") && !md.contains("noise()"));
}

#[test]
fn link_view_includes_navigation_and_deduplicates_fragments() {
    let source = Url::parse("https://docs.example.org/start").unwrap();
    let (_, links) = extract(
            &source,
            r##"<nav><a href="guide#intro">Guide</a></nav><a href="guide#end">End</a><a href="#top">Top</a>"##,
            View::Links,
        )
        .unwrap();
    assert_eq!(links, "Guide <https://docs.example.org/guide>");
}

#[tokio::test]
async fn helper_rejects_loopback_before_fetching() {
    let error = call(json!({"name":"read_url","arguments":{"url":"http://127.0.0.1/"}}))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("local"));
}
