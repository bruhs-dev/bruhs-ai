use super::*;
#[test]
fn names_preserve_exact_custom_output_and_normalize_generated_fragments() {
    let mut n = Naming::default();
    assert_eq!(n.branch("  Café search! ").unwrap(), "bruhs/cafe-search");
    n.prefix = " Team /Review/".into();
    assert_eq!(n.branch("Add search").unwrap(), "Team/Review/add-search");
    n.prefix.clear();
    assert_eq!(n.branch("Add search").unwrap(), "add-search");
    n.mode = Mode::Semantic;
    assert_eq!(n.branch("fix/Login timeout").unwrap(), "fix/login-timeout");
    n.mode = Mode::Custom;
    assert_eq!(
        n.branch(" team/APP-42/修正.search ").unwrap(),
        "team/APP-42/修正.search"
    );
    assert!(n.branch("team/../other").is_err());
}
