use super::*;

#[test]
fn a_masked_ghosted_map_round_trips() {
    let map = DisplayMap {
        projection: None,
        masked: true,
        ghost: None,
        value: "héllo".into(),
    };
    assert_eq!(map.to_display(3), 2 * MASK.len_utf8());
    assert_eq!(map.to_value(2 * MASK.len_utf8()), 3);
    let ghost = DisplayMap {
        projection: None,
        masked: false,
        ghost: Some((3, 4)),
        value: "abcdef".into(),
    };
    assert_eq!(ghost.to_display(3), 3);
    assert_eq!(ghost.to_display(4), 8);
    assert_eq!(ghost.to_value(5), 3);
    assert_eq!(ghost.to_value(8), 4);
}
