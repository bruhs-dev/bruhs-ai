use super::*;

fn pr(start: usize, end: usize) -> ContextChip {
    ContextChip {
        id: "p".into(),
        start,
        end,
        kind: ChipKind::PullRequest {
            number: 128,
            title: "Open the gate".into(),
            url: "https://github.com/example/repo/pull/128".into(),
            state: "open".into(),
        },
    }
}

#[test]
fn a_bruh_chip_reads_as_its_mention_everywhere() {
    let kind = ChipKind::Bruh {
        agent_id: "a".into(),
        name: "Ada".into(),
    };
    assert_eq!(chip_label(&kind), "@Ada");
    assert_eq!(chip_detail(&kind), "Ada");
    let (text, _, chips) = insert_chip("ask  now", &[], 4, "c1".to_string(), kind);
    assert_eq!(expand_prompt(&text, &chips), text);
    assert!(markdown_for_copy(&text, &chips).contains("@Ada"));
}

#[test]
fn insert_shifts_a_later_chip_and_lands_at_the_caret() {
    let existing = pr(5, 9);
    let (text, caret, chips) = insert_chip(
        "keep #128",
        &[existing],
        0,
        "c",
        ChipKind::Thread {
            thread_id: "t1".into(),
            title: "Notes".into(),
        },
    );
    assert_eq!(text, "@Notes keep #128");
    assert_eq!(caret, 7);
    assert_eq!(&text[chips[0].start..chips[0].end], "@Notes");
    assert_eq!(&text[chips[1].start..chips[1].end], "#128");
}

#[test]
fn backspace_removes_the_whole_chip() {
    let text = "see #128 next";
    let (next, caret, chips) = backspace_chip(text, &[pr(4, 8)], 8).unwrap();
    assert_eq!(next, "see  next");
    assert_eq!(caret, 4);
    assert!(chips.is_empty());
}

#[test]
fn an_edit_inside_a_chip_drops_it_and_an_edit_before_it_shifts_it() {
    let chips = vec![pr(4, 8)];
    let shifted = retarget(&chips, "see #128", "see  #128");
    assert_eq!(shifted[0].start, 5);
    assert_eq!(shifted[0].end, 9);
    let dropped = retarget(&chips, "see #128", "see #129");
    assert!(dropped.is_empty());
}

#[test]
fn expand_and_copy_replace_the_label() {
    let chips = vec![pr(0, 4)];
    let expanded = expand_prompt("#128", &chips);
    assert!(expanded.contains("Open the gate"));
    assert!(expanded.contains("https://github.com/example/repo/pull/128"));
    assert_eq!(
        markdown_for_copy("see #128", &[pr(4, 8)]),
        "see [#128](https://github.com/example/repo/pull/128)"
    );
}

#[test]
fn citation_quote_counts_toward_the_limit() {
    let chips = vec![ContextChip {
        id: "c".into(),
        start: 0,
        end: 3,
        kind: ChipKind::Citation {
            message_id: "m".into(),
            quote: "hello there".into(),
            comment: "why".into(),
        },
    }];
    assert_eq!(
        extra_limit_chars(&chips),
        "hello there".chars().count() + "why".chars().count()
    );
    let body = expand_prompt("“h…", &chips);
    assert!(body.contains("hello there"));
    assert!(body.contains("Comment: why"));
    assert_eq!(chip_label(&chips[0].kind), "“why”");
}

#[test]
fn trim_and_join_keep_chip_ranges_on_the_label() {
    let (text, chips) = trim_with_chips("  #128  ", &[pr(2, 6)]);
    assert_eq!(text, "#128");
    assert_eq!(&text[chips[0].start..chips[0].end], "#128");
    let (joined, chips) = join_drafts("keep", &[], &text, &chips, true);
    assert_eq!(joined, "keep\n\n#128");
    assert_eq!(&joined[chips[0].start..chips[0].end], "#128");
}
