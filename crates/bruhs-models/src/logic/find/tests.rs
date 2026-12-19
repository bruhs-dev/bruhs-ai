use super::*;

#[test]
fn empty_query_matches_nothing() {
    assert!(search_texts("", &[("a", "hello")]).is_empty());
    assert!(search_diff("", &[("src/a.rs", &["let x = 1"][..])]).is_empty());
}

#[test]
fn unicode_case_expansion_keeps_original_scalar_offsets() {
    let hits = search_texts("İÉ🦀", &[("unicode", "aİé🦀b")]);
    assert_eq!(
        hits,
        vec![TextHit {
            source_id: "unicode".into(),
            start: 1,
            end: 4
        }]
    );
    assert!(search_texts("i\u{307}", &[("unicode", "İ")]).is_empty());
    assert_eq!(search_texts("K", &[("unicode", "KkK")]).len(), 3);
}

#[test]
fn search_is_case_insensitive_and_keeps_source_order() {
    let hits = search_texts("Rust", &[("m1", "rust and"), ("m2", "no"), ("m3", "RUST")]);
    assert_eq!(
        hits,
        vec![
            TextHit {
                source_id: "m1".into(),
                start: 0,
                end: 4
            },
            TextHit {
                source_id: "m3".into(),
                start: 0,
                end: 4
            },
        ]
    );
}

#[test]
fn matches_do_not_overlap() {
    let hits = search_texts("aa", &[("m", "aaaa")]);
    assert_eq!(
        hits,
        vec![
            TextHit {
                source_id: "m".into(),
                start: 0,
                end: 2
            },
            TextHit {
                source_id: "m".into(),
                start: 2,
                end: 4
            },
        ]
    );
}

#[test]
fn cycle_wraps_both_ways() {
    assert_eq!(cycle(0, 3, true), 0);
    assert_eq!(cycle(3, 2, true), 0);
    assert_eq!(cycle(3, 0, false), 2);
}

#[test]
fn diff_search_checks_the_path_then_each_line() {
    let lines = ["fn untouched() {}", "fn renamed() {}"];
    let hits = search_diff("renam", &[("src/renamed.rs", &lines[..])]);
    assert_eq!(hits[0].path, "src/renamed.rs");
    assert_eq!(hits[0].line, None);
    assert_eq!(hits[1].line, Some(1));
    assert_eq!(hits[1].start, 3);
}

#[test]
fn scalar_indexes_do_not_split_a_character() {
    let hits = search_texts("é", &[("m", "café")]);
    assert_eq!(hits[0].start, 3);
    assert_eq!(hits[0].end, 4);
}
