use super::*;
use crate::apps::CONNECTORS;

#[test]
fn every_app_has_a_logo() {
    for app in &CONNECTORS {
        let svg = app_logo_svg(app.id).unwrap_or_else(|| panic!("{} has no logo", app.id));
        assert!(svg.starts_with("<svg"), "{}", app.id);
    }
    assert_eq!(app_logo_svg("nope"), None);
}
