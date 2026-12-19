use super::WorkbenchPanel;
use gpui::{TestAppContext, VisualTestContext};
#[gpui::test]
fn workbench_opens_the_reported_usage_page_outside_its_webview(cx: &mut TestAppContext) {
    cx.update(bruhs_ui::init);
    let (panel, cx) = cx.add_window_view(WorkbenchPanel::new);
    let base = panel.read_with(cx, |p, _| p.server_base.clone());
    let frame = format!("{base}/api/workbench/ui#usage");
    let send = |frame: &str, url: &str, cx: &mut VisualTestContext| {
        let body = serde_json::json!({"type":"bruhs:open-usage-page","url":url}).to_string();
        panel.update_in(cx, |p, _, cx| p.receive_page_message(frame, &body, cx));
    };
    let link = "https://console.example.test/workspace/demo/usage";
    send("https://another.example.test/api/workbench/ui", link, cx);
    send(&format!("{base}/api/coordination/ui"), link, cx);
    send(&frame, "file:///tmp/usage", cx);
    send(&frame, "https://name:password@example.test", cx);
    assert!(cx.opened_url().is_none());
    send(&frame, link, cx);
    assert_eq!(cx.opened_url().as_deref(), Some(link));
}
