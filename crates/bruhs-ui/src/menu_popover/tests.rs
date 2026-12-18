use super::{menu_origin, submenu_origin};
use gpui::{point, px, size, Bounds};

// `bruhs_models::logic::menu::{MENU_GAP_PX, MENU_WINDOW_MARGIN_PX}`.
const MENU_GAP_PX: f32 = 4.0;
const WINDOW_MARGIN_PX: f32 = 8.0;

const MENU_W: f32 = 208.0;
const MENU_H: f32 = 290.0;

fn trigger_at(x: f32, y: f32) -> Bounds<gpui::Pixels> {
    Bounds {
        origin: point(px(x), px(y)),
        size: size(px(24.0), px(24.0)),
    }
}

#[test]
fn the_menu_hangs_under_the_trigger_left_edge_like_web() {
    let origin = menu_origin(
        trigger_at(178.0, 194.0),
        size(px(MENU_W), px(MENU_H)),
        size(px(1280.0), px(800.0)),
    );
    assert_eq!(origin, point(px(178.0), px(194.0 + 24.0 + MENU_GAP_PX)));
}

#[test]
fn without_room_below_the_menu_opens_above_the_trigger() {
    let origin = menu_origin(
        trigger_at(178.0, 700.0),
        size(px(MENU_W), px(MENU_H)),
        size(px(1280.0), px(800.0)),
    );
    assert_eq!(origin, point(px(178.0), px(700.0 - MENU_GAP_PX - MENU_H)));
}

#[test]
fn a_short_window_keeps_the_menu_inside_its_margins() {
    let origin = menu_origin(
        trigger_at(178.0, 200.0),
        size(px(MENU_W), px(MENU_H)),
        size(px(640.0), px(320.0)),
    );
    // Neither side fits: pin the bottom edge to the bottom margin.
    assert_eq!(origin.y, px(320.0 - WINDOW_MARGIN_PX - MENU_H));
    let tiny = menu_origin(
        trigger_at(178.0, 40.0),
        size(px(MENU_W), px(MENU_H)),
        size(px(640.0), px(200.0)),
    );
    assert_eq!(
        tiny.y,
        px(WINDOW_MARGIN_PX),
        "too tall: start at the top margin"
    );
}

#[test]
fn a_narrow_window_pulls_the_menu_left_to_stay_inside() {
    let origin = menu_origin(
        trigger_at(500.0, 100.0),
        size(px(MENU_W), px(MENU_H)),
        size(px(640.0), px(800.0)),
    );
    assert_eq!(origin.x, px(640.0 - WINDOW_MARGIN_PX - MENU_W));
}

#[test]
fn a_submenu_uses_the_available_side_or_falls_back_to_vertical() {
    let menu = size(px(208.), px(80.));
    let viewport = size(px(640.), px(480.));
    assert_eq!(
        submenu_origin(trigger_at(178., 194.), menu, viewport),
        point(px(206.), px(194.))
    );
    assert_eq!(
        submenu_origin(trigger_at(560., 440.), menu, viewport),
        point(px(348.), px(392.))
    );
    let trigger = trigger_at(178., 240.);
    let compact = size(px(400.), px(480.));
    assert_eq!(
        submenu_origin(trigger, menu, compact),
        menu_origin(trigger, menu, compact)
    );
}
