use super::*;

#[test]
fn reused_matcher_preserves_search_across_changing_unicode_fields() {
    let large = "İ".repeat(100_000);
    let fields = [
        "İ",
        "",
        "I",
        "K",
        "xİx",
        "ΟΣ Café",
        &large,
        "İ K",
        "plain",
        "i\u{307} k",
    ];
    for text in [
        "",
        "i",
        "k",
        "missing",
        "i\u{307} k",
        "İ K",
        "ς",
        "ζmetadata",
    ] {
        let query = LowercaseQuery::new(text);
        let mut matcher = query.matcher();
        let lower = text.to_lowercase();
        for _ in 0..3 {
            for field in fields {
                let expected = field.to_lowercase().contains(&lower);
                assert_eq!(matcher.matches(field), expected, "{text:?}, {field:?}");
                assert_eq!(
                    matcher.matches_fields(&["", field, ""]),
                    text.is_empty() || expected,
                    "{text:?}, {field:?}"
                );
            }
        }
    }
}

#[test]
fn repeated_normalization_replaces_previous_search_bytes() {
    let query = LowercaseQuery::new("ki");
    let mut matcher = query.matcher();
    for field in ["KI", "İ", "Kİ", "xKxİ", "İKI", "xK", "K", "KI"] {
        assert_eq!(
            matcher.matches(field),
            field.to_lowercase().contains("ki"),
            "{field:?}"
        );
    }
}

#[test]
fn empty_ascii_and_single_alias_paths_keep_scratch_unallocated() {
    for text in ["", "quartz", "i", "k"] {
        let query = LowercaseQuery::new(text);
        let mut matcher = query.matcher();
        for field in ["plain", "İ", "K", "ASCII quartz", "ΟΣ Café İ K", ""] {
            assert_eq!(matcher.matches(field), field.to_lowercase().contains(text));
        }
        assert_eq!(matcher.normalized.capacity(), 0, "{text:?}");
    }
}

#[test]
fn matcher_scratch_is_not_shared_between_reads() {
    let query = LowercaseQuery::new("missing");
    let mut first = query.matcher();
    let second = query.matcher();
    assert!(first.matches("İ missing"));
    assert!(first.normalized.capacity() > 0);
    assert_eq!(second.normalized.capacity(), 0);
}

fn check(field: &str, query: &str) {
    let expected = field.to_lowercase().contains(&query.to_lowercase());
    let actual = LowercaseQuery::new(query);
    assert_eq!(
        actual.matcher().matches(field),
        expected,
        "{field:?}, {query:?}"
    );
    assert_eq!(
        actual.matcher().matches_fields(&["", field]),
        query.is_empty() || expected
    );
}

#[test]
fn preserves_contextual_unicode_expansion_and_literal_substrings() {
    for (field, query, expected) in [
        ("Merchant 100000", "mErChAnT 100000", true),
        ("", "", true),
        ("", "x", false),
        ("ΟΣ", "Σ", false),
        ("ΟΣ", "ς", true),
        ("ΟΣΑ", "Σ", true),
        ("İ", "i", true),
        ("I", "İ", false),
        ("K", "K", true),
        ("K", "k", true),
        ("ſ", "s", false),
        ("ẞ", "ß", true),
        ("ß", "ss", false),
        ("Café", "cafe\u{301}", false),
        ("👩🏽‍💻 café", "🏽‍", true),
        (" A ", " a ", true),
        ("a", " a", false),
        ("\0AB\0", "\0ab", true),
    ] {
        assert_eq!(
            LowercaseQuery::new(query).matcher().matches(field),
            expected
        );
        check(field, query);
    }
    assert!(LowercaseQuery::new("").matcher().matches_fields(&[]));
    assert!(!LowercaseQuery::new("x").matcher().matches_fields(&[]));
}

#[test]
fn all_ascii_bytes_and_substrings_match_the_original_search() {
    let field: String = (0..=127_u8).map(char::from).collect();
    for start in 0..=field.len() {
        for end in start..=field.len() {
            check(&field, &field[start..end]);
            check(&field, &field[start..end].to_uppercase());
        }
    }
}

#[test]
fn mixed_text_matches_the_original_search() {
    let units = [
        "a", "A", "b", "B", "0", "-", "\0", " ", "é", "E", "İ", "K", "Σ", "ς", "\u{301}", "👩",
        "🏽", "\u{200d}", "💻",
    ];
    let mut state = 17_usize;
    for sample in 0..10_000 {
        let mut field = String::new();
        for _ in 0..sample % 80 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            field.push_str(units[state % units.len()]);
        }
        let mut bounds: Vec<_> = field.char_indices().map(|(index, _)| index).collect();
        bounds.push(field.len());
        let left = state % bounds.len();
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let right = state % bounds.len();
        let mut query = field[bounds[left.min(right)]..bounds[left.max(right)]].to_string();
        if sample % 2 == 0 {
            query = query.to_uppercase();
        }
        check(&field, &query);
        query.push('!');
        check(&field, &query);
    }
}

#[test]
fn overlapping_and_long_prefixes_keep_late_matches() {
    for query in [
        "a".repeat(511) + "b",
        "a".repeat(255) + "b" + &"a".repeat(256),
    ] {
        check(&"a".repeat(100_000), &query);
        check(&("a".repeat(100_000) + "B"), &query);
    }
    for ending in ["aAABa", "aaabb"] {
        check(&("abX--".repeat(4000) + ending), "aba");
    }
}
#[test]
fn unicode_ascii_sources_and_length_bound_match_the_standard_library() {
    let mut sources = Vec::new();
    for code in 0..=u32::from(char::MAX) {
        let Some(ch) = char::from_u32(code) else {
            continue;
        };
        let lowercase = ch.to_lowercase();
        assert!(
            lowercase.clone().next().is_some(),
            "empty lowercase for {ch:?}"
        );
        let ascii_count = lowercase.clone().filter(char::is_ascii).count();
        assert!(
            ascii_count <= ch.len_utf8(),
            "ASCII length bound changed for {ch:?}"
        );
        if !ch.is_ascii() && ascii_count != 0 {
            sources.push((ch, lowercase.collect::<String>()));
        }
    }
    assert_eq!(
        sources,
        [('İ', String::from("i\u{307}")), ('K', String::from("k"))],
        "Unicode {:?} changed; review ASCII query fallbacks and length bound",
        std::char::UNICODE_VERSION
    );
}

#[test]
fn unicode_ascii_queries_keep_expansions_context_and_literal_boundaries() {
    for field in [
        "",
        "İ",
        "K",
        "I",
        "K",
        "Aİ",
        "İA",
        "abKcd",
        "abİcd",
        "İK",
        "Kİ",
        "ΟΣ",
        "ΟΣΑ",
        "aΣ'a",
        "ſẞﬃＡ",
        "Café e\u{301} 東京 👩🏽‍💻",
        "\0İ\\\"K\0",
    ] {
        for query in [
            "",
            "i",
            "k",
            "ik",
            "ki",
            "ai",
            "ia",
            "abkcd",
            "abicd",
            "İ",
            "i\u{307}",
            "Σ",
            "ς",
            "ΟΣ",
            "ss",
            "ffi",
            "a",
            "CAFÉ",
            "cafe\u{301}",
            "\0",
            "\\",
        ] {
            check(field, query);
        }
    }
    for query in [
        "a".repeat(511) + "i",
        "i".repeat(511) + "k",
        "a".repeat(511) + "b",
    ] {
        for field in [
            "İ".to_string() + &"a".repeat(10_000),
            "a".repeat(10_000) + "İ",
            "i".repeat(10_000) + "K",
            "ΟΣ ".repeat(1_000) + &"a".repeat(10_000) + "B",
        ] {
            check(&field, &query);
        }
    }
}

#[test]
fn ascii_queries_match_reference_across_generated_multiscript_fields() {
    let units = [
        "Alpha",
        "Ω",
        "Σ",
        "ς",
        "İ",
        "K",
        "ß",
        "Café",
        "e\u{301}",
        "東京",
        "Ж",
        "𐐀",
        "👩🏽‍💻",
        "'",
        "\\",
        "\0",
        " ",
        "i",
        "K",
        "ss",
        "Ａ",
        "ſ",
        "ﬃ",
    ];
    let queries = [
        "alpha",
        "ALPHA",
        "i",
        "k",
        "ik",
        "ki",
        "abc",
        "ss",
        "\\",
        "'",
        "\0",
        " ",
        "ab",
        "id",
        "links",
        "missing-kelvin",
        "lastquartz",
    ];
    let mut state = 31_usize;
    for sample in 0..4_000 {
        let mut field = String::new();
        for _ in 0..sample % 80 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            field.push_str(units[state % units.len()]);
        }
        for query in queries {
            check(&field, query);
        }
    }
}

#[test]
fn unicode_source_scanning_rejects_other_utf8_suffixes() {
    let queries = ["ai", "ak", "ik", "ab"].map(|text| (text, LowercaseQuery::new(text)));
    for code in 0..=u32::from(char::MAX) {
        let Some(ch) = char::from_u32(code) else {
            continue;
        };
        let mut encoded = [0; 4];
        let bytes = ch.encode_utf8(&mut encoded).as_bytes();
        if !bytes.iter().any(|byte| matches!(byte, 0xb0 | 0xaa)) {
            continue;
        }
        let field = format!("A{ch}BİK");
        let expected = field.to_lowercase();
        for (text, query) in &queries {
            assert_eq!(
                query.matcher().matches(&field),
                expected.contains(text),
                "{ch:?}, {text}"
            );
        }
    }
}

#[test]
fn mixed_unicode_queries_keep_ascii_expansions_and_contextual_casing() {
    for field in [
        "ΟΣ Café İ K 👩🏽‍💻 context links",
        "İ Ké AKB ai\u{307}B",
        "ΟΣΑ Σ's 東京context",
        "é context links",
        "\0 é \\\"İK\0",
        "e\u{301} ΑΣ\u{301}a ",
    ] {
        for query in [
            "ζ-unseen",
            "CAFÉ",
            "İ K",
            "ΟΣ Café",
            "ζ",
            "ζcontext",
            "ζlinks",
            "ζ-missing-kelvin",
            "i\u{307} k",
            "ké",
            "akb",
            "ai\u{307}b",
            "écontext",
            "\0é",
            "é \\\"i\u{307}k\0",
            "Σ\u{301}A",
            "東京CONTEXT",
        ] {
            check(field, query);
        }
    }
}

#[test]
fn mixed_unicode_queries_keep_overlapping_fragments_and_literal_boundaries() {
    for ending in ["BΟΣ", "Bος", "BİK", "B東京"] {
        let field = "a".repeat(100_000) + ending;
        for query in [
            "a".repeat(511) + "bΟΣ",
            "a".repeat(511) + "bİK",
            "a".repeat(511) + "b東京",
            "a".repeat(511) + "c東京",
            "a".repeat(255) + "b" + &"a".repeat(256) + "ς",
        ] {
            check(&field, &query);
        }
    }
}

#[test]
#[cfg(target_pointer_width = "64")]
fn query_metadata_keeps_the_original_state_size_and_alignment() {
    assert_eq!(
        std::mem::size_of::<LowercaseQuery>(),
        std::mem::size_of::<(String, bool, bool, bool)>(),
    );
    assert_eq!(
        std::mem::align_of::<LowercaseQuery>(),
        std::mem::align_of::<(String, bool, bool, bool)>(),
    );
}

#[test]
fn unrepresentable_optional_fragments_keep_full_query_semantics() {
    for query in ["a".repeat(70_000) + "Σ", "Σ".repeat(40_000) + " Last"] {
        check(&query, &query);
        check(&(query.clone() + "!"), &query);
        check(&query, &(query.clone() + "!"));
    }
}
