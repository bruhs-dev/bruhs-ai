use super::{
    delete_task_prompt, dependency_candidates, dependency_title, MISSING_DEPENDENCY_LABEL,
};
use crate::WorkItemPlanning;

const TASKS: [(&str, &str); 3] = [("a", "Write"), ("b", "Review"), ("c", "Ship")];

#[test]
fn candidates_are_every_other_task_in_list_order() {
    assert_eq!(
        dependency_candidates("b", TASKS),
        [("a", "Write"), ("c", "Ship")]
    );
    assert_eq!(dependency_candidates("missing", TASKS).len(), 3);
}

#[test]
fn a_chip_names_its_task_or_says_it_is_missing() {
    assert_eq!(dependency_title("c", TASKS), "Ship");
    assert_eq!(dependency_title("gone", TASKS), MISSING_DEPENDENCY_LABEL);
}

#[test]
fn adding_ignores_the_placeholder_and_duplicates() {
    let mut planning = WorkItemPlanning::default();
    assert!(!planning.add_dependency(""));
    assert!(planning.add_dependency("a"));
    assert!(!planning.add_dependency("a"));
    assert!(planning.add_dependency("c"));
    assert_eq!(planning.dependency_ids, ["a", "c"]);
}

#[test]
fn removing_one_dependency_keeps_the_others_in_order() {
    let mut planning = WorkItemPlanning {
        dependency_ids: vec!["a".into(), "b".into(), "c".into()],
        ..WorkItemPlanning::default()
    };
    assert!(planning.remove_dependency("b"));
    assert_eq!(planning.dependency_ids, ["a", "c"]);
    assert!(!planning.remove_dependency("b"));
}

#[test]
fn the_delete_question_quotes_the_title() {
    assert_eq!(delete_task_prompt("Ship v2"), "Delete task \"Ship v2\"?");
}
