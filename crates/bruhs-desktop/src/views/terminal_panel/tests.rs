use super::next_active_after_close;

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[gpui::test]
fn terminal_launch_errors_arrive_without_blocking_the_action(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    use std::sync::Arc;
    cx.update(bruhs_ui::init);
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    let panel = cx.new(|cx| {
        super::TerminalPanelView::new(bruhs_core::terminal::TerminalManager::new(), runtime, cx)
    });
    let host = panel.clone();
    let (_, cx) = cx.add_window_view(|window, cx| bruhs_ui::Root::new(host, window, cx));
    let directory = bruhs_os::temp::tempdir().unwrap();
    let missing = directory
        .path()
        .join("missing")
        .to_string_lossy()
        .into_owned();
    panel.update_in(cx, |panel, window, cx| {
        panel.open(Some(missing), None, window, cx);
        assert!(panel.last_error().is_none(), "launch must run on a worker");
        assert!(!panel.has_sessions());
    });
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert!(panel
            .last_error()
            .is_some_and(|error| error.contains("directory")));
        assert!(!panel.has_sessions());
    });
}

#[gpui::test]
fn pending_terminal_launch_cannot_override_later_selection_or_close(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    use std::sync::Arc;
    cx.update(bruhs_ui::init);
    let runtime = Arc::new(tokio::runtime::Runtime::new().unwrap());
    let panel = cx.new(|cx| {
        super::TerminalPanelView::new(bruhs_core::terminal::TerminalManager::new(), runtime, cx)
    });
    let host = panel.clone();
    let (_, cx) = cx.add_window_view(|window, cx| bruhs_ui::Root::new(host, window, cx));
    let directory = bruhs_os::temp::tempdir().unwrap();
    let missing = directory
        .path()
        .join("missing")
        .to_string_lossy()
        .into_owned();
    panel.update_in(cx, |panel, window, cx| {
        for id in ["a", "b"] {
            panel.push_detached(
                bruhs_core::terminal::TerminalInfo {
                    id: id.into(),
                    cwd: None,
                    title: id.into(),
                    project_name: None,
                    cols: 80,
                    rows: 24,
                    created_at_ms: 0,
                },
                cx,
            );
        }
        panel.open(Some(missing.clone()), None, window, cx);
        panel.select("a", window, cx);
    });
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert_eq!(panel.active_id(), Some("a"));
        assert!(
            panel.last_error().is_none(),
            "a previous launch must not publish after selecting another tab"
        );
    });
    panel.update_in(cx, |panel, window, cx| {
        panel.open(Some(missing), None, window, cx);
        panel.close("a", cx);
    });
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        assert_eq!(panel.active_id(), Some("b"));
        assert!(
            panel.last_error().is_none(),
            "a previous launch must not publish after closing a tab"
        );
    });
}

#[test]
fn next_active_prefers_survivor_then_right_then_left() {
    let all = ids(&["a", "b", "c"]);
    assert_eq!(
        next_active_after_close(&all, "b", Some("a")),
        Some("a".into())
    );
    assert_eq!(
        next_active_after_close(&all, "b", Some("b")),
        Some("c".into())
    );
    assert_eq!(
        next_active_after_close(&all, "c", Some("c")),
        Some("b".into())
    );
    assert_eq!(next_active_after_close(&ids(&["a"]), "a", Some("a")), None);
    assert_eq!(next_active_after_close(&all, "zzz", Some("zzz")), None);
}

#[test]
fn drawer_height_clamps_like_web() {
    use super::clamp_terminal_drawer_height as clamp;
    assert_eq!(clamp(300.0), 300.0);
    assert_eq!(clamp(10.0), 120.0);
    assert_eq!(clamp(5000.0), 800.0);
    assert_eq!(clamp(f32::NAN), 300.0);
}
