#![cfg(target_os = "macos")]

#[test]
#[ignore = "opens an AppKit window and starts a temporary loopback site"]
fn preview_returns_to_its_original_window_after_compact_layout() {
    let result = std::process::Command::new(env!("CARGO"))
        .args([
            "run",
            "--locked",
            "--offline",
            "--example",
            "appkit",
            "--",
            "--preview-window",
        ])
        .output()
        .expect("start the native preview fixture");
    let diagnostic = String::from_utf8_lossy(&result.stderr);
    assert!(
        result.status.success()
            && String::from_utf8_lossy(&result.stdout).contains("AppKit preview window passed"),
        "AppKit resize probe failed: {diagnostic:?}"
    );
}
