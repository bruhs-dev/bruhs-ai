use super::*;
use pulldown_cmark::{Options, Parser};

#[test]
fn continuations_inherit_the_correct_item_and_fences_stay_literal() {
    let s="9. Parent\n   + child\n     continued\n10. Sibling\n\n    another paragraph\n\n- [x] café\n  remains done\n\n```md\n- untouched\n```\n- next";
    let mut lists = ListLayout::default();
    for (event, range) in Parser::new_ext(s, Options::ENABLE_TASKLISTS).into_offset_iter() {
        lists.observe(s, &event, &range);
    }
    let lines = lists.finish();
    let line = |word: &str| {
        lines
            .iter()
            .find(|line| s[line.body..].starts_with(word))
            .unwrap()
    };
    assert_eq!(line("Parent").gutters, [Gutter::Ordered(3)]);
    assert_eq!(line("child").gutters, [Gutter::Ordered(3), Gutter::Bullet]);
    assert_eq!(line("continued").gutters, line("child").gutters);
    assert_eq!(line("another paragraph").gutters, line("Sibling").gutters);
    assert_eq!(line("remains done").gutters, [Gutter::Task]);
    assert_eq!(line("next").gutters, [Gutter::Bullet]);
    assert!(!lines
        .iter()
        .any(|line| s[line.body..].starts_with("untouched")));
}
