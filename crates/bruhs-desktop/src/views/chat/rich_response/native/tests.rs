use super::trusted_initialization;

#[test]
fn browser_initialization_requires_the_exact_trusted_main_frame() {
    let source = trusted_initialization(
        "http://127.0.0.1:3001/api/agent/rich-response",
        "secretBridge()",
    )
    .unwrap();
    let guard = source
        .find("if(window!==window.top||location.href!==")
        .unwrap();
    let bridge = source.find("secretBridge()").unwrap();
    assert!(guard < bridge);
    assert!(source.contains("/api/agent/rich-response\")return;"));
}
