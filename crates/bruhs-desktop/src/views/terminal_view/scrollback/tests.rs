use super::{px, TermSize, TerminalInfo, TerminalView};
use alacritty_terminal::grid::Dimensions;
use gpui::{point, size, Modifiers, MouseButton, TestAppContext, VisualTestContext};

#[gpui::test]
fn terminal_history_drag_keyboard_and_alternate_screen(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|_, cx| {
        let info = TerminalInfo {
            id: "history".into(),
            cwd: None,
            title: "History".into(),
            project_name: None,
            cols: 80,
            rows: 24,
            created_at_ms: 0,
        };
        TerminalView::detached(info, TermSize { cols: 80, rows: 24 }, cx)
    });
    cx.simulate_resize(size(px(620.), px(240.)));
    let lines: String = (0..150).map(|i| format!("line {i}\r\n")).collect();
    view.update(cx, |v, cx| v.feed(lines.as_bytes(), cx));
    cx.run_until_parked();
    let thumb = cx.debug_bounds("desktop-terminal-scroll-thumb").unwrap();
    let track = cx.debug_bounds("desktop-terminal-scrollbar").unwrap();
    let start = thumb.center();
    let above = point(track.origin.x - px(40.), track.origin.y - px(6.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(above, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(above, MouseButton::Left, Modifiers::default());
    let offset = |cx: &VisualTestContext| view.read_with(cx, |v, _| v.term.grid().display_offset());
    let history = view.read_with(cx, |v, _| v.term.grid().history_size());
    assert!(history > 0);
    assert_eq!(offset(cx), history);
    cx.simulate_keystrokes("down");
    assert_eq!(offset(cx), history - 1);
    cx.simulate_keystrokes("pagedown");
    assert!(offset(cx) < history - 1);
    cx.simulate_keystrokes("end");
    assert_eq!(offset(cx), 0);
    cx.simulate_keystrokes("home");
    assert_eq!(offset(cx), history);
    view.update_in(cx, |v, w, cx| v.focus_handle.focus(w, cx));
    cx.simulate_keystrokes("shift-pagedown");
    assert!(offset(cx) < history);
    view.update(cx, |v, cx| v.feed(b"\x1b[?1049h", cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-terminal-scrollbar").is_none());
    cx.simulate_keystrokes("shift-pageup");
    assert_eq!(offset(cx), 0);
    view.update(cx, |v, cx| v.feed(b"\x1b[?1049l", cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-terminal-scrollbar").is_some());
}
