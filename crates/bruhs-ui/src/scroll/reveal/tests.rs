use super::revealed_offset;
use ::core::prelude::v1::test;
use gpui::{point, px, size, Bounds};

fn rows(top: f32, height: f32) -> Bounds<gpui::Pixels> {
    Bounds::new(point(px(0.0), px(top)), size(px(100.0), px(height)))
}

#[test]
fn a_visible_item_does_not_scroll() {
    let view = rows(100.0, 200.0);
    assert_eq!(
        revealed_offset(view, rows(150.0, 40.0), px(-30.0), px(500.0)),
        px(-30.0)
    );
}

#[test]
fn an_item_below_scrolls_up_to_its_bottom() {
    let view = rows(100.0, 200.0);
    // Its bottom at 360 is 60 past the view's 300.
    assert_eq!(
        revealed_offset(view, rows(320.0, 40.0), px(0.0), px(500.0)),
        px(-60.0)
    );
}

#[test]
fn an_item_above_scrolls_back_to_its_top() {
    let view = rows(100.0, 200.0);
    assert_eq!(
        revealed_offset(view, rows(70.0, 40.0), px(-80.0), px(500.0)),
        px(-50.0)
    );
}

#[test]
fn a_tall_item_shows_its_top_within_the_scroll_range() {
    let view = rows(100.0, 200.0);
    assert_eq!(
        revealed_offset(view, rows(400.0, 300.0), px(0.0), px(500.0)),
        px(-300.0)
    );
    assert_eq!(
        revealed_offset(view, rows(400.0, 300.0), px(0.0), px(120.0)),
        px(-120.0)
    );
}
