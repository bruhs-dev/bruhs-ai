use super::*;

#[test]
fn named_profile_rejects_nil_before_mount() {
    assert!(WebSession::new(crate::WebOptions {
        profile: Some([0; 16]),
        ..Default::default()
    })
    .is_err());
}

#[test]
fn named_profile_round_trips_all_uuid_bytes_with_objc_checks() {
    let id = 0x0001_2034_5678_4abc_9def_1020_3040_f0ff_u128.to_be_bytes();
    assert_eq!(
        profile_uuid(id).UUIDString().to_string(),
        "00012034-5678-4ABC-9DEF-10203040F0FF"
    );
}
