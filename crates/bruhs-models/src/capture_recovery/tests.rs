use super::*;

fn receipt(sequence: i64, token: &str, meeting_id: &str) -> CaptureRecoveryReceipt {
    CaptureRecoveryReceipt {
        sequence,
        token: token.into(),
        meeting_id: meeting_id.into(),
    }
}

#[test]
fn recovery_receipts_need_a_sequence_uuid_token_and_safe_meeting_id() {
    const TOKEN: &str = "00000000-0000-4000-8000-000000000001";
    assert!(receipt(1, TOKEN, "meeting-1").is_valid());
    for invalid in [
        receipt(0, TOKEN, "meeting-1"),
        receipt(1, TOKEN, "../path"),
        receipt(1, TOKEN, ""),
        receipt(1, &"x".repeat(36), "meeting-1"),
        // Other UUID spellings are not what capture writes.
        receipt(1, "00000000000040008000000000000001", "meeting-1"),
        receipt(1, "{00000000-0000-4000-8000-000000000001}", "meeting-1"),
    ] {
        assert!(!invalid.is_valid(), "{invalid:?}");
    }
}
