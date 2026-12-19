use super::Run;
use std::sync::Arc;

#[test]
fn recovery_marker_tracks_acceptance_outstanding_requests_and_stop() {
    let path = bruhs_os::temp::NamedTempFile::new().unwrap();
    let file = Arc::new(path.reopen().unwrap());
    let run = Run::new(0);
    assert!(run.attach(&file));
    let marker = || std::fs::read(path.path()).unwrap();
    assert!(marker().is_empty());
    run.confirm("current");
    assert!(!run.marked_for(Some("previous")));
    assert_eq!(marker(), run.id.as_bytes());
    run.wait_for("permission");
    run.wait_for("secret");
    run.answered("permission");
    assert!(marker().is_empty());
    run.answered("secret");
    assert_eq!(marker(), run.id.as_bytes());
    run.retire();
    run.confirm("late init");
    assert!(marker().is_empty());
    assert!(!run.attach(&file));
}
