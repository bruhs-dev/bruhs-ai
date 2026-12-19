use super::*;

#[test]
fn copy_follows_the_rules() {
    for text in ALL_COPY {
        assert!(
            !text.contains(" - ")
                && !text.contains('—')
                && !text.contains('–')
                && !text.contains('·'),
            "{text}"
        );
        assert!(!text.starts_with("- ") && !text.contains('•'), "{text}");
    }
}

#[test]
fn all_copy_lists_every_constant() {
    let declared = include_str!("../copy.rs")
        .lines()
        .filter(|line| line.starts_with("pub const ") && line.contains(": &str"))
        .count();
    assert_eq!(ALL_COPY.len(), declared);
}
