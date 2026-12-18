#[test]
fn a_selector_is_kept_once() {
    let first = super::kept_selector("desktop-test-kept-a".into());
    assert_eq!(first, "desktop-test-kept-a");
    assert!(std::ptr::eq(
        first,
        super::kept_selector("desktop-test-kept-a".into())
    ));
    assert!(!std::ptr::eq(
        first,
        super::kept_selector("desktop-test-kept-b".into())
    ));
}
