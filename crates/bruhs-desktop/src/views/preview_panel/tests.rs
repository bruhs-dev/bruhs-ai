use super::WebViewHost;

#[test]
fn webview_availability_matches_platform() {
    assert_eq!(WebViewHost::available(), cfg!(target_os = "macos"));
    assert!(!WebViewHost::new().is_live());
}
