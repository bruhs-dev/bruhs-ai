use super::*;

#[test]
fn editing_a_nested_group_preserves_its_siblings_and_negation() {
    let mut node = parse_when("isDesktop && !(composerFocus || terminalFocus)").unwrap();
    node = change_node(node, &[true, false], Change::Variable("turnRunning".into())).unwrap();
    node = change_node(node, &[true], Change::Operator).unwrap();
    assert_eq!(
        node.to_string(),
        "isDesktop && !(turnRunning && terminalFocus)"
    );
    assert_eq!(parse_when(&node.to_string()), Some(node.clone()));
    node = change_node(node, &[true, false], Change::Remove).unwrap();
    assert_eq!(node.to_string(), "isDesktop && !terminalFocus");
    assert!(change_node(node, &[], Change::Remove).is_none());
}
