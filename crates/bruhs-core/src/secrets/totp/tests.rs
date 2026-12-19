use super::*;

#[test]
fn codes_match_rfc_6238() {
    let setup = |secret: &[u8], algorithm| StoredTotp {
        secret: Zeroizing::new(secret.to_vec()),
        digits: 8,
        period: 30,
        algorithm,
    };
    assert_eq!(
        totp_code(&setup(b"12345678901234567890", TotpAlgorithm::Sha1), 59),
        "94287082"
    );
    assert_eq!(
        totp_code(
            &setup(b"12345678901234567890", TotpAlgorithm::Sha1),
            1_111_111_109
        ),
        "07081804"
    );
    assert_eq!(
        totp_code(
            &setup(b"12345678901234567890123456789012", TotpAlgorithm::Sha256),
            59
        ),
        "46119246"
    );
    assert_eq!(
        totp_code(
            &setup(
                b"1234567890123456789012345678901234567890123456789012345678901234",
                TotpAlgorithm::Sha512
            ),
            59
        ),
        "90693936"
    );
    let six = StoredTotp {
        digits: 6,
        ..setup(b"12345678901234567890", TotpAlgorithm::Sha1)
    };
    assert_eq!(totp_code(&six, 59), "287082");
}

#[test]
fn every_rfc_6238_vector_matches() {
    // RFC 6238 Appendix B: (time, SHA1, SHA256, SHA512), 8 digits, 30 s.
    let sha1: &[u8] = b"12345678901234567890";
    let sha256: &[u8] = b"12345678901234567890123456789012";
    let sha512: &[u8] = b"1234567890123456789012345678901234567890123456789012345678901234";
    let vectors = [
        (59, "94287082", "46119246", "90693936"),
        (1_111_111_109, "07081804", "68084774", "25091201"),
        (1_111_111_111, "14050471", "67062674", "99943326"),
        (1_234_567_890, "89005924", "91819424", "93441116"),
        (2_000_000_000, "69279037", "90698825", "38618901"),
        (20_000_000_000, "65353130", "77737706", "47863826"),
    ];
    let code = |secret: &[u8], algorithm, time| {
        totp_code(
            &StoredTotp {
                secret: Zeroizing::new(secret.to_vec()),
                digits: 8,
                period: 30,
                algorithm,
            },
            time,
        )
    };
    for (time, one, two, five) in vectors {
        assert_eq!(code(sha1, TotpAlgorithm::Sha1, time), one, "SHA1 at {time}");
        assert_eq!(
            code(sha256, TotpAlgorithm::Sha256, time),
            two,
            "SHA256 at {time}"
        );
        assert_eq!(
            code(sha512, TotpAlgorithm::Sha512, time),
            five,
            "SHA512 at {time}"
        );
    }
}

#[test]
fn a_bad_setup_never_panics() {
    let setup = StoredTotp {
        secret: Zeroizing::new(b"12345678901234567890".to_vec()),
        digits: 40,
        period: 0,
        algorithm: TotpAlgorithm::Sha1,
    };
    assert_eq!(totp_code(&setup, 59).len(), 9);
}

#[test]
fn a_code_near_its_period_end_waits_for_the_next() {
    // 10 s left in the period: no wait, this second's code.
    assert_eq!(code_time(20_000, 30), (0, 20));
    // 1.5 s left: wait it out and use the next period's first second.
    assert_eq!(code_time(28_500, 30), (1_500, 30));
    // Exactly 2 s left still uses this period.
    assert_eq!(code_time(28_000, 30), (0, 28));
    assert_eq!(code_time(59_999, 30), (1, 60));
}
