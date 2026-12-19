use super::{load, ALL_PATHS};

#[test]
fn every_icon_path_loads_an_svg() {
    for &path in ALL_PATHS {
        let svg = load(path).unwrap_or_default();
        assert!(svg.starts_with(b"<svg"), "{path}");
    }
    for name in super::IconName::ALL {
        let svg = load(name.path()).unwrap_or_default();
        assert!(svg.starts_with(b"<svg"), "{name:?}");
    }
    assert_eq!(load("icons/unknown.svg"), None);
}
