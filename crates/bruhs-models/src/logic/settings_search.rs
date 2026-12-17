//! Settings search shared by Bruhs clients.

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

pub fn normalize_search(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut space = false;
    for c in text
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
    {
        if c.is_whitespace() {
            space = !result.is_empty();
        } else {
            if space {
                result.push(' ');
                space = false;
            }
            result.push(c);
        }
    }
    result
}

pub fn inbox_keywords() -> String {
    format!(
        "{} mail gmail outlook calendar google microsoft accounts events sync",
        crate::inbox_accounts::INBOX_DESCRIPTION
    )
}

/// Smaller ranks come first. Pass a normalized query and the displayed and
/// original section names. Keep catalog order for equal ranks.
pub fn rank(
    query: &str,
    title: &str,
    source_title: Option<&str>,
    [section_label, section]: [&str; 2],
    keywords: &str,
) -> Option<u8> {
    if query.is_empty() {
        return None;
    }
    let title = normalize_search(title);
    let source = source_title.map(normalize_search);
    let titles = || std::iter::once(title.as_str()).chain(source.as_deref());
    let contains_words = |text: &str| query.split_whitespace().all(|word| text.contains(word));
    if titles().any(|t| t == query) {
        return Some(0);
    }
    if titles().any(|t| t.starts_with(query)) {
        return Some(1);
    }
    if titles().any(|t| t.contains(query)) {
        return Some(2);
    }
    if titles().any(contains_words) {
        return Some(3);
    }
    let source = source.as_deref().unwrap_or_default();
    let terms = normalize_search(&format!(
        "{title} {source} {section_label} {section} {keywords}"
    ));
    if terms.contains(query) {
        Some(4)
    } else {
        contains_words(&terms).then_some(5)
    }
}

#[cfg(test)]
mod tests {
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
}
