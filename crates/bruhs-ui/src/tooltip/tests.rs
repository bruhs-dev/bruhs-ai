use super::*;
use gpui::{size, TestAppContext};

struct Blank;
impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div()
    }
}

#[gpui::test]
fn a_tooltip_builds_a_view_holding_its_text(cx: &mut TestAppContext) {
    let window = cx.add_window(|_, _| Blank);
    let view = window
        .update(cx, |_, window, cx| Tooltip::new("Save").build(window, cx))
        .unwrap();
    let tooltip = view.downcast::<Tooltip>().unwrap();
    cx.read(|cx| assert_eq!(tooltip.read(cx).text(), "Save"));
}

#[gpui::test]
fn a_bracketed_shortcut_shows_as_keycaps_after_the_text(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let tooltip = Tooltip::new("Toggle sidebar (⌘B)");
    assert_eq!(tooltip.text(), "Toggle sidebar");
    assert_eq!(tooltip.keys().map(SharedString::as_ref), Some("⌘B"));
    let words = Tooltip::new("Agents (beta)");
    assert_eq!(words.text(), "Agents (beta)");
    assert!(words.keys().is_none());

    let (_, cx) = cx.add_window_view(|_, _| Tooltip::new("Today (T)"));
    cx.run_until_parked();
    let bubble = cx.debug_bounds("tooltip-bubble").expect("tooltip-bubble");
    assert!(
        bubble.size.height < gpui::px(40.0),
        "text and caps share one line, got {:?}",
        bubble.size.height
    );
}

#[gpui::test]
fn long_tooltip_wraps_within_narrow_viewport_and_zoom(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let long_text = "Configure automatic background sync and retention policies for linked workspaces across every connected host";
    let (_, cx) = cx.add_window_view(move |_, _| Tooltip::new(long_text));
    cx.simulate_resize(size(gpui::px(240.0), gpui::px(200.0)));
    cx.run_until_parked();
    let narrow = cx.debug_bounds("tooltip-bubble").expect("tooltip-bubble");
    assert!(
        narrow.size.width <= gpui::px(216.0) + gpui::px(1.0),
        "narrow tooltip width {:?} exceeded viewport cap",
        narrow.size.width
    );
    assert!(
        narrow.size.height > gpui::px(32.0),
        "expected wrapped multi-line height, got {:?}",
        narrow.size.height
    );

    cx.update(|window, cx| {
        crate::zoom::set_zoom(2.0, cx);
        window.refresh();
    });
    cx.simulate_resize(size(gpui::px(640.0), gpui::px(480.0)));
    cx.run_until_parked();
    let zoomed = cx.debug_bounds("tooltip-bubble").expect("tooltip-bubble");
    assert!(
        zoomed.size.width <= gpui::px(640.0),
        "zoomed tooltip width {:?} overflowed 640px window",
        zoomed.size.width
    );
    cx.update(|window, cx| {
        crate::zoom::set_zoom(1.0, cx);
        window.refresh();
    });
}
