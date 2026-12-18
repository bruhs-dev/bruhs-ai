use super::*;

fn document(
    id: &str,
    kind: SearchKind,
    title: &str,
    subtitle: &str,
    body: &str,
    updated_at_ms: i64,
) -> SearchDocument {
    SearchDocument::new(id, kind, title, subtitle, body, updated_at_ms)
}

#[test]
fn replacing_a_search_document_keeps_ties_and_rejects_stale_positions() {
    let first = document("a", SearchKind::Thread, "old", "", "", 1);
    let second = document("b", SearchKind::Thread, "new", "", "", 1);
    let mut index = SearchIndex::new([first.clone(), second.clone()]);
    let saved = index.search("new", 2).pop().unwrap();
    assert!(!index.replace_at(0, second));
    assert!(!index.replace_at(2, first.clone()));
    assert!(!index.replace_at(0, document("a", SearchKind::Task, "new", "", "", 1)));
    assert_eq!(index.search("old", 1)[0].document.as_ref(), &first);
    assert!(index.replace_at(0, document("a", SearchKind::Thread, "new", "", "", 1)));
    assert!(index.search("old", 1).is_empty());
    let hits = index.search("new", 2);
    assert_eq!(hits[0].document.id, "a");
    assert!(Arc::ptr_eq(&hits[1].document, &saved.document));
}

#[test]
fn search_should_rank_exact_title_before_body_match() {
    let index = SearchIndex::new([
        document(
            "body",
            SearchKind::Meeting,
            "Weekly sync",
            "Yesterday",
            "The launch plan is ready",
            20,
        ),
        document(
            "exact",
            SearchKind::Project,
            "Launch plan",
            "Active project",
            "",
            10,
        ),
    ]);

    let hits = index.search("launch plan", 10);

    assert_eq!(hits[0].document.id, "exact");
}

#[test]
fn search_should_require_every_query_token_across_fields() {
    let index = SearchIndex::new([
        document(
            "match",
            SearchKind::Task,
            "Prepare launch",
            "Website",
            "Review the final copy",
            10,
        ),
        document(
            "partial",
            SearchKind::Task,
            "Prepare launch",
            "Website",
            "",
            20,
        ),
    ]);

    let hits = index.search("launch copy", 10);

    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].document.id, "match");
}

#[test]
fn search_preserves_phrase_and_token_weights() {
    let index = SearchIndex::new([
        document("exact", SearchKind::Task, "Launch plan", "", "", 1),
        document("subtitle", SearchKind::Task, "Review", "Launch plan", "", 2),
        document(
            "split",
            SearchKind::Task,
            "Launch",
            "",
            "Review the plan",
            3,
        ),
    ]);
    let ranked = index.search("LAUNCH plan", 10);
    let scores = ranked.iter().map(|hit| hit.score).collect::<Vec<_>>();

    assert_eq!(scores, [1340, 560, 190]);
}

#[test]
fn search_should_use_recency_to_break_equal_scores() {
    let index = SearchIndex::new([
        document("old", SearchKind::Task, "Review", "", "", 10),
        document("new", SearchKind::Task, "Review", "", "", 20),
    ]);

    let hits = index.search("review", 10);

    assert_eq!(hits[0].document.id, "new");
}

#[test]
fn search_should_be_case_insensitive_and_unicode_safe() {
    let index = SearchIndex::new([document(
        "unicode",
        SearchKind::Person,
        "Renée",
        "Design",
        "Discuss 東京 launch",
        10,
    )]);

    let hits = index.search("RENÉE 東京", 10);

    assert_eq!(hits[0].document.id, "unicode");
}

#[test]
fn search_should_honor_limit_and_empty_queries() {
    let index = SearchIndex::new([
        document("one", SearchKind::Task, "Plan one", "", "", 1),
        document("two", SearchKind::Task, "Plan two", "", "", 2),
    ]);

    assert_eq!(index.search("plan", 1).len(), 1);
    assert!(index.search("   ", 10).is_empty());
    assert!(index.search("plan", 0).is_empty());
}

#[test]
fn limited_search_preserves_full_ranking_including_ties() {
    let index = SearchIndex::new((0..200).map(|i| {
        document(
            &format!("record-{i}"),
            SearchKind::Task,
            if i % 3 == 0 {
                "Plan"
            } else {
                "Plan the launch"
            },
            "",
            "",
            (i * 17) % 11,
        )
    }));
    let all = index.search("plan", usize::MAX);
    for limit in [0, 1, 2, 49, 50, 199, 200, 201, usize::MAX] {
        assert_eq!(index.search("plan", limit), all[..limit.min(all.len())]);
    }
}

#[test]
fn search_should_not_overflow_with_many_repeated_tokens() {
    let index = SearchIndex::new([document("a", SearchKind::Task, "a", "", "", 0)]);
    assert_eq!(index.search(&"a ".repeat(1000), 1)[0].document.id, "a");
}
