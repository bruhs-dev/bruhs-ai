use super::*;

#[test]
fn local_servers_read_open_and_filter_alike() {
    assert_eq!(local_server_label(5173), "localhost:5173");
    assert_eq!(local_server_url(5173), "http://localhost:5173");
    assert!(local_server_matches(5173, "node vite", ""));
    assert!(local_server_matches(5173, "node vite", "VITE 517"));
    assert!(local_server_matches(5173, "node vite", "localhost:5173"));
    assert!(!local_server_matches(5173, "node vite", "vite 3000"));
}

#[test]
fn normalize_preview_url_cases() {
    assert_eq!(normalize_preview_url("  "), None);
    assert_eq!(
        normalize_preview_url("3000").as_deref(),
        Some("http://localhost:3000")
    );
    assert_eq!(
        normalize_preview_url("localhost:5173").as_deref(),
        Some("http://localhost:5173")
    );
    assert_eq!(
        normalize_preview_url("https://app.example/x").as_deref(),
        Some("https://app.example/x")
    );
    assert_eq!(
        normalize_preview_url(" http://127.0.0.1:8080 ").as_deref(),
        Some("http://127.0.0.1:8080")
    );
}
