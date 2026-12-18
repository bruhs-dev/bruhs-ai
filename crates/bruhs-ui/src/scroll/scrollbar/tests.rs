use super::*;

fn viewport() -> Bounds<Pixels> {
    Bounds::new(point(px(0.), px(0.)), size(px(200.), px(100.)))
}

#[test]
fn content_that_fits_gets_no_bar() {
    let fits = bars(
        viewport(),
        size(px(200.), px(100.)),
        Point::default(),
        ScrollbarAxis::Both,
    );
    assert!(fits.is_empty());
}

#[test]
fn the_thumb_is_sized_by_the_visible_share_and_placed_by_the_offset() {
    let bar = bars(
        viewport(),
        size(px(200.), px(400.)),
        point(px(0.), px(-150.)),
        ScrollbarAxis::Vertical,
    )[0];
    assert_eq!(bar.axis, Axis::Vertical);
    // A quarter of the content is visible.
    assert_eq!(bar.thumb_len, px(48.).max(px(25.)));
    assert_eq!(bar.max_offset, px(300.));
    // Halfway down the content, halfway along the travel (the track
    // less its two insets).
    let run = px(100. - THUMB_INSET_PX * 2.);
    assert_eq!(bar.thumb_start, (run - bar.thumb_len) * 0.5);
}

#[test]
fn dragging_to_the_track_end_reaches_the_last_row() {
    let bar = bars(
        viewport(),
        size(px(200.), px(400.)),
        Point::default(),
        ScrollbarAxis::Vertical,
    )[0];
    assert_eq!(
        bar.offset_at(point(px(195.), px(100.)), bar.thumb_len, Pixels::ZERO),
        px(-300.)
    );
    assert_eq!(
        bar.offset_at(point(px(195.), px(0.)), Pixels::ZERO, Pixels::ZERO),
        Pixels::ZERO
    );
}

#[test]
fn two_bars_leave_each_other_the_corner() {
    let both = bars(
        viewport(),
        size(px(400.), px(400.)),
        Point::default(),
        ScrollbarAxis::Both,
    );
    assert_eq!(both.len(), 2);
    assert_eq!(both[0].track.size.height, px(100. - TRACK_PX));
    assert_eq!(both[1].track.size.width, px(200. - TRACK_PX));
}
