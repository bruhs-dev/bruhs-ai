use super::*;
use gpui::{px, size, Context, ScrollDelta, TestAppContext};

struct List;

impl Render for List {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .id("list")
                .debug_selector(|| "list".into())
                .w(px(200.))
                .max_h(px(100.))
                .overflow_y_scrollbar()
                .children((0..20).map(|ix| {
                    div()
                        .h(px(20.))
                        .debug_selector(move || format!("row-{ix}"))
                        .child(format!("Row {ix}"))
                })),
        )
    }
}

#[gpui::test]
fn the_wheel_scrolls_an_area_capped_by_its_max_height(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| List);
    cx.simulate_resize(size(px(400.), px(400.)));
    cx.run_until_parked();
    let before = cx.debug_bounds("row-19").unwrap();
    let list = cx.debug_bounds("list").unwrap();
    cx.simulate_event(ScrollEvent {
        position: gpui::point(px(50.), px(50.)),
        delta: ScrollDelta::Pixels(gpui::point(px(0.), px(-1000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let after = cx.debug_bounds("row-19").unwrap();
    assert!(
        after.top() < before.top(),
        "{before:?} -> {after:?}, list {list:?}"
    );
    assert_eq!(after.bottom(), px(100.));
}

struct Padded {
    handle: ScrollHandle,
    /// Sized by its rows, like a picker's short list, not a fixed box.
    fit: bool,
}

impl Render for Padded {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .id("padded")
                .when(!self.fit, |el| el.h(px(100.)))
                .when(self.fit, |el| el.max_h(px(200.)))
                .py(px(8.))
                .px(px(6.))
                .overflow_y_scroll()
                .track_scroll(&self.handle)
                .children((0..3).map(|_| div().h(px(20.))))
                .vertical_scrollbar(&self.handle),
        )
    }
}

#[gpui::test]
fn a_bar_in_a_padded_list_that_fits_adds_no_scroll(cx: &mut TestAppContext) {
    for fit in [false, true] {
        let (view, cx) = cx.add_window_view(|_, _| Padded {
            handle: ScrollHandle::new(),
            fit,
        });
        cx.simulate_resize(size(px(400.), px(400.)));
        cx.run_until_parked();
        let max = cx.read(|cx| view.read(cx).handle.max_offset());
        assert_eq!(max, gpui::Point::default(), "fit {fit}: {max:?}");
    }
}
