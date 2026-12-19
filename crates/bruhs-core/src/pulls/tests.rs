use super::*;

#[test]
fn parses_a_draft_and_an_open_pull_request() {
    let raw = r#"[
            {"number":3,"title":"Gate","url":"https://example/3","state":"OPEN","isDraft":true},
            {"number":4,"title":"Road","url":"https://example/4","state":"MERGED","isDraft":false}
        ]"#;
    let pulls = parse_pulls(raw).unwrap();
    assert_eq!(pulls[0].state, "draft");
    assert_eq!(pulls[0].number, 3);
    assert_eq!(pulls[1].state, "merged");
    assert_eq!(pulls[1].title, "Road");
}

#[test]
fn an_open_pull_request_wins_over_an_older_merged_one() {
    let pulls = parse_pulls(
        r#"[
            {"number":1,"title":"Old","url":"https://example/1","state":"MERGED","isDraft":false},
            {"number":2,"title":"Now","url":"https://example/2","state":"OPEN","isDraft":true}
        ]"#,
    )
    .unwrap();
    assert_eq!(prefer_open_pull(&pulls).unwrap().number, 2);
    assert_eq!(prefer_open_pull(&pulls).unwrap().state, "draft");
    assert!(prefer_open_pull(&[]).is_none());
}

#[tokio::test]
async fn a_thread_without_a_branch_does_not_ask_gh() {
    let listed = pull_for_branch(Path::new("."), "  ").await;
    assert!(!listed.signed_in);
    assert!(listed.pull.is_none());
    assert_eq!(listed.error.as_deref(), Some("This thread has no branch."));
}
