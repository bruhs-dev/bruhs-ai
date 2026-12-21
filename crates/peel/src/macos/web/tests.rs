use super::*;

#[test]
fn named_profile_rejects_nil_before_mount() {
    assert!(WebSession::new(crate::WebOptions {
        profile: Some([0; 16]),
        ..Default::default()
    })
    .is_err());
}
