use super::*;

/// The node a screen reader gets for `line`.
fn node(line: &LiveLine) -> Node {
    let role = line.a11y_role().expect("a live line is in the tree");
    let mut node = Node::new(role);
    line.write_a11y_info(&mut node);
    node
}

#[test]
fn status_lines_are_polite_and_errors_assertive() {
    let status = live_line(
        "test-status",
        LiveKind::Status,
        Some("Imported 8 chats.".into()),
        |text| div().child(text),
    );
    assert_eq!(status.id(), Some(ElementId::from("test-status")));
    let read = node(&status);
    assert_eq!(read.role(), Role::Status);
    assert_eq!(read.live(), Some(Live::Polite));
    assert_eq!(read.label(), Some("Imported 8 chats."));
    assert!(status.drawn());

    let error = live_line(
        "test-error",
        LiveKind::Alert,
        Some("That isn't an export.".into()),
        |text| div().child(text),
    );
    let read = node(&error);
    assert_eq!(read.role(), Role::Alert);
    assert_eq!(read.live(), Some(Live::Assertive));
    assert_eq!(read.label(), Some("That isn't an export."));
}

#[test]
fn an_empty_line_stays_in_the_tree_with_its_live_setting() {
    for (kind, role, live) in [
        (LiveKind::Status, Role::Status, Live::Polite),
        (LiveKind::Alert, Role::Alert, Live::Assertive),
    ] {
        for text in [None, Some(String::new())] {
            let mut drew = false;
            let line = live_line("test-empty", kind, text, |text| {
                drew = true;
                div().child(text)
            });
            assert!(!drew, "nothing is drawn for an empty line");
            assert!(!line.drawn());
            let read = node(&line);
            assert_eq!(read.role(), role);
            assert_eq!(read.live(), Some(live));
            assert_eq!(read.label(), None);
        }
    }
}
