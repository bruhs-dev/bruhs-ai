use super::*;

#[test]
fn the_bar_is_transparent_and_untitled_with_placed_traffic_lights() {
    let options = TitleBar::title_bar_options();
    assert!(options.appears_transparent);
    assert!(options.title.is_none());
    assert_eq!(
        options.traffic_light_position,
        Some(point(px(12.0), px(15.0)))
    );
}
