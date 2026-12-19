use super::*;

#[test]
fn visit_back_and_forward_keep_one_copy_of_the_current_page() {
    let mut history = PageHistory::new();
    history.visit("today");
    history.visit("today");
    assert!(!history.can_back());
    history.visit("chat");
    history.visit("tasks");
    assert_eq!(history.back(), Some("chat"));
    assert_eq!(history.back(), Some("today"));
    assert_eq!(history.back(), None);
    assert_eq!(history.forward(), Some("chat"));
    history.visit("inbox");
    assert!(!history.can_forward());
    assert_eq!(history.back(), Some("chat"));
    assert_eq!(history.back(), Some("today"));
}

#[test]
fn a_page_key_keeps_the_detail_id() {
    let view = AppView::MeetingDetail {
        meeting_id: "m-1".into(),
    };
    let key = page_key(&view);
    assert_ne!(key, "\"meeting_detail\"");
    assert_eq!(page_from_key(&key), Some(view));
    assert_eq!(page_from_key("nope"), None);
}
