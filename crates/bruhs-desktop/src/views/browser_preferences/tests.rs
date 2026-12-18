use super::*;

#[test]
fn search_respects_the_engine_without_redirecting_local_dev_addresses() {
    let mut prefs = BrowserPreferences {
        engine: "custom".into(),
        custom_url: "https://example.org/find/%s".into(),
        ..Default::default()
    };
    assert_eq!(
        prefs.address("c++ & é").as_deref(),
        Some("https://example.org/find/c%2B%2B%20%26%20%C3%A9")
    );
    assert_eq!(
        prefs.address("5173").as_deref(),
        Some("http://localhost:5173")
    );
    assert_eq!(
        prefs.address("localhost:3000/a").as_deref(),
        Some("http://localhost:3000/a")
    );
    assert_eq!(
        prefs.address("example.org").as_deref(),
        Some("https://example.org")
    );
    assert!(prefs.address("file:///etc/hosts").is_none());
    assert!(prefs.address("mailto:reader@example.org").is_none());
    assert!(prefs.address("data:text/plain,private note").is_none());
    prefs.custom_url = "https://%s.example.org".into();
    assert_eq!(
        prefs.address("query").as_deref(),
        Some("https://duckduckgo.com/?q=query")
    );
}
