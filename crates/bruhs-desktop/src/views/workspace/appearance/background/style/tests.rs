use super::*;

#[test]
fn layer_lists_cycle_without_losing_unmatched_longhands() {
    let mut style = Style::default();
    let vars = BTreeMap::new();
    style.declaration("background-position", "left, center, right", &vars);
    style.declaration(
        "background-image",
        "var(--theme-background-image), none, linear-gradient(blue, white)",
        &vars,
    );
    style.declaration("background-repeat", "no-repeat, repeat-y", &vars);
    assert_eq!(style.images.len(), 3);
    assert_eq!(
        style.geometry(2).position,
        (Length::Percent(10000), Length::Percent(5000))
    );
    assert_eq!(style.geometry(2).repeat, (false, false));
    assert_eq!(style.geometry(1).repeat, (false, true));
    let saved = style.clone();
    style.declaration("background", "red, var(--theme-background-image)", &vars);
    style.declaration("background-image", "none, unsupported(x)", &vars);
    assert_eq!(style, saved);
    style.declaration("background","var(--theme-background-image) right / 25% auto no-repeat, linear-gradient(to bottom, rgb(1 2 3 / 50%), white) #102030",&vars);
    assert_eq!(style.images.len(), 2);
    assert_eq!(style.geometry(1), Geometry::default());
    assert_eq!(style.color, Some([16, 32, 48, 255]));
}
