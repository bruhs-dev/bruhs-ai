use super::*;

#[test]
fn settings_search_ranks_both_titles_before_section_and_keywords() {
    let score = |q| {
        rank(
            q,
            "Ancho del chat",
            Some("Chat width"),
            ["Apariencia", "Appearance"],
            "wide full",
        )
    };
    assert_eq!(score("ancho del chat"), Some(0));
    assert_eq!(score("chat width"), Some(0));
    assert_eq!(score("chat"), Some(1));
    assert_eq!(score("width"), Some(2));
    assert_eq!(score("width chat"), Some(3));
    assert_eq!(score("wide full"), Some(4));
    assert_eq!(score("appearance ancho"), Some(5));
    assert_eq!(score("apariencia width"), Some(5));
    assert_eq!(score("other"), None);
    assert_eq!(score(""), None);
}

#[test]
fn settings_search_folds_compatibility_forms_accents_and_spaces() {
    assert_eq!(
        normalize_search(" \tＦóＯ\u{2003}\nBaR\u{301}  "),
        "foo bar"
    );
    assert_eq!(normalize_search("\u{301} \n "), "");
}
