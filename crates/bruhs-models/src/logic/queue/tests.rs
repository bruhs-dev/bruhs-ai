use super::*;

#[test]
fn pending_thread_check_does_not_match_another_threads_prompt() {
    let mut queue = PromptQueue::default();
    queue.push("one", "Pending", 1.0);
    assert!(queue.has_for("one"));
    assert!(!queue.has_for("two"));
}

#[test]
fn thread_ids_name_each_waiting_thread_once_oldest_first() {
    let mut queue = PromptQueue::default();
    assert!(queue.thread_ids().is_empty());
    queue.push("two", "first", 1.0);
    queue.push("one", "second", 2.0);
    queue.push("two", "third", 3.0);
    assert_eq!(queue.thread_ids(), ["two", "one"]);
    queue.next_for("two");
    queue.next_for("two");
    assert_eq!(queue.thread_ids(), ["one"]);
}

#[test]
fn push_ignores_blank() {
    let mut queue = PromptQueue::default();
    assert_eq!(queue.push("t1", "   ", 1.0), None);
    assert!(queue.is_empty());
    assert!(queue.push("t1", "  hello ", 1.0).is_some());
    assert_eq!(queue.for_thread("t1")[0].text, "hello");
}

#[test]
fn next_for_pops_oldest_of_that_thread_only() {
    let mut queue = PromptQueue::default();
    queue.push("t1", "one", 1.0);
    queue.push("t2", "other", 2.0);
    queue.push("t1", "two", 3.0);
    assert_eq!(queue.next_for("t1").unwrap().text, "one");
    assert_eq!(queue.next_for("t1").unwrap().text, "two");
    assert_eq!(queue.next_for("t1"), None);
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.next_for("t2").unwrap().text, "other");
}

#[test]
fn remove_by_id() {
    let mut queue = PromptQueue::default();
    let id = queue.push("t1", "one", 1.0).unwrap();
    queue.push("t1", "two", 2.0);
    assert!(queue.remove(&id));
    assert!(!queue.remove(&id));
    assert_eq!(queue.for_thread("t1").len(), 1);
}

#[test]
fn round_trips_through_json() {
    let mut queue = PromptQueue::default();
    queue.push("t1", "persist me", 5.0);
    let json = serde_json::to_string(&queue).unwrap();
    let back: PromptQueue = serde_json::from_str(&json).unwrap();
    assert_eq!(back, queue);
    assert!(serde_json::from_str::<PromptQueue>("[]")
        .unwrap()
        .is_empty());
}

#[test]
fn for_thread_preserves_order() {
    let mut queue = PromptQueue::default();
    queue.push("t1", "a", 1.0);
    queue.push("t1", "b", 2.0);
    queue.push("t1", "c", 3.0);
    let queued = queue.for_thread("t1");
    let texts: Vec<&str> = queued.iter().map(|prompt| prompt.text.as_str()).collect();
    assert_eq!(texts, vec!["a", "b", "c"]);
}

#[test]
fn nudge_and_edit_stay_inside_the_thread() {
    let mut queue = PromptQueue::default();
    let first = queue.push("t1", "a", 1.0).unwrap();
    queue.push("t2", "other", 2.0);
    let second = queue.push("t1", "b", 3.0).unwrap();
    let third = queue.push("t1", "c", 4.0).unwrap();
    assert!(!queue.can_nudge(&first, true));
    assert!(queue.nudge(&third, true));
    let texts: Vec<String> = queue
        .for_thread("t1")
        .into_iter()
        .map(|prompt| prompt.text)
        .collect();
    assert_eq!(texts, vec!["a", "c", "b"]);
    assert!(queue.move_before(&second, &first));
    let texts: Vec<String> = queue
        .for_thread("t1")
        .into_iter()
        .map(|prompt| prompt.text)
        .collect();
    assert_eq!(texts, vec!["b", "a", "c"]);
    assert_eq!(queue.for_thread("t2")[0].text, "other");
    assert!(queue.set_text(&first, "  aye "));
    assert_eq!(queue.text_of(&first), Some("aye"));
    assert!(!queue.set_text(&first, "  "));
    assert_eq!(queue.latest_for("t1").unwrap().text, "c");
}
