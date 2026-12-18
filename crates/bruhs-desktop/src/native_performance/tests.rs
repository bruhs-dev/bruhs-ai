#[test]
fn regular_application_test_target_never_selects_the_native_entry() {
    assert!(!super::is_executable());
}
