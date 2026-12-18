use super::*;

#[test]
fn verifier_length_is_128() {
    let (v, _) = generate_verifier_and_challenge();
    assert_eq!(v.len(), 128);
}

#[test]
fn verifier_uses_only_unreserved_chars() {
    let (v, _) = generate_verifier_and_challenge();
    for ch in v.chars() {
        let is_unreserved = ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~');
        assert!(
            is_unreserved,
            "{ch:?} is not in the RFC 7636 unreserved set"
        );
    }
}

#[test]
fn challenge_is_base64url_no_pad_sha256() {
    // Fixed verifier from RFC 7636 Appendix B
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
    assert_eq!(challenge_for_verifier(verifier), expected);
}

#[test]
fn two_verifiers_are_different() {
    let (a, _) = generate_verifier_and_challenge();
    let (b, _) = generate_verifier_and_challenge();
    assert_ne!(a, b);
}

#[test]
fn state_length_is_32_and_unique() {
    let a = generate_state();
    let b = generate_state();
    assert_eq!(a.len(), 32);
    assert_eq!(b.len(), 32);
    assert_ne!(a, b);
}
