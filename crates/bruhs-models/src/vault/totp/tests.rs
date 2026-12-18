use super::*;

#[test]
fn setup_keys_and_links_parse() {
    let key = parse_totp_setup("GEZD GNBV GY3T QOJQ GEZD GNBV GY3T QOJQ").unwrap();
    assert_eq!(
        (key.secret.as_slice(), key.digits, key.period, key.algorithm),
        (&b"12345678901234567890"[..], 6, 30, TotpAlgorithm::Sha1)
    );
    let link = parse_totp_setup(
        "otpauth://totp/Site:me?secret=GEZDGNBVGY3TQOJQ&digits=8&period=60&algorithm=SHA256",
    )
    .unwrap();
    assert_eq!(
        (link.digits, link.period, link.algorithm),
        (8, 60, TotpAlgorithm::Sha256)
    );
    assert_eq!(
        parse_totp_setup("otpauth://hotp/x?secret=GEZDGNBV").err(),
        Some("Use a time-based (TOTP) code.")
    );
    assert!(
        parse_totp_setup("GEZD1").is_err()
            && parse_totp_setup("otpauth://totp/x?secret=GEZDGNBVGY3TQOJQ&digits=7").is_err()
    );
    assert_eq!(
        base32_encode(b"12345678901234567890"),
        "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
    );
}

#[test]
fn setups_refuse_with_fixed_copy() {
    assert_eq!(parse_totp_setup("GEZD1").err(), Some(TOTP_SETUP_KEY));
    assert_eq!(
        parse_totp_setup("GEZDGNBVGY3TQOJ").err(),
        Some(TOTP_SETUP_KEY)
    );
    assert_eq!(
        parse_totp_setup("otpauth://totp/x?secret=GEZDGNBVGY3TQOJQ&digits=7").err(),
        Some(TOTP_DIGITS)
    );
    for period in ["14", "121", "x", ""] {
        let link = format!("otpauth://totp/x?secret=GEZDGNBVGY3TQOJQ&period={period}");
        assert_eq!(parse_totp_setup(&link).err(), Some(TOTP_PERIOD), "{period}");
    }
    assert_eq!(
        parse_totp_setup("otpauth://totp/x?secret=GEZDGNBVGY3TQOJQ&algorithm=MD5").err(),
        Some(TOTP_ALGORITHM)
    );
    assert_eq!(
        parse_totp_setup("otpauth://totp/x?digits=6").err(),
        Some(TOTP_SETUP_KEY)
    );
    assert_eq!(
        parse_totp_setup("otpauth://steam/x?secret=GEZDGNBVGY3TQOJQ").err(),
        Some(TOTP_TIME_BASED)
    );
    let long = "A".repeat(MAX_SETUP_BYTES + 8);
    assert_eq!(parse_totp_setup(&long).err(), Some(TOTP_SETUP_KEY));
}

#[test]
fn setups_accept_common_spellings() {
    let lower = parse_totp_setup("gezd-gnbv-gy3t-qojq====").unwrap();
    assert_eq!(lower.secret, b"1234567890");
    let link = parse_totp_setup(
        "OTPAUTH://TOTP/Site%3Ame?issuer=Site&secret=gezd%20gnbv%20gy3t%20qojq&algorithm=sha512",
    )
    .unwrap();
    assert_eq!(
        (
            link.secret.as_slice(),
            link.digits,
            link.period,
            link.algorithm
        ),
        (&b"1234567890"[..], 6, 30, TotpAlgorithm::Sha512)
    );
    assert_eq!(
        serde_json::to_value(TotpAlgorithm::Sha256).unwrap(),
        serde_json::json!("sha256")
    );
}

#[test]
fn base32_round_trips_rfc_4648_vectors() {
    for (plain, encoded) in [
        ("", ""),
        ("f", "MY"),
        ("fo", "MZXQ"),
        ("foo", "MZXW6"),
        ("foob", "MZXW6YQ"),
        ("fooba", "MZXW6YTB"),
        ("foobar", "MZXW6YTBOI"),
    ] {
        assert_eq!(base32_encode(plain.as_bytes()), encoded);
        assert_eq!(base32_decode(encoded).as_deref(), Some(plain.as_bytes()));
    }
    assert_eq!(
        base32_decode("MZXW6YTBOI======").as_deref(),
        Some(&b"foobar"[..])
    );
    assert_eq!(base32_decode("MZXW6YTB1"), None);
    assert_eq!(base32_decode("M"), None);
    assert_eq!(base32_decode("MZX"), None);
}

#[test]
fn setup_errors_never_repeat_the_text() {
    crate::vault::tests::assert_no_debug_or_clone!(TotpSetup);
    // The `1` keeps a canary from ever being valid base32.
    let canary = format!("canary1{}", crate::Uuid::new_v4().simple());
    for text in [
        format!("otpauth://totp/x?secret={canary}"),
        format!("otpauth://totp/x?secret=GEZDGNBVGY3TQOJQ&digits={canary}"),
        canary.clone(),
    ] {
        let error = parse_totp_setup(&text).err().unwrap();
        assert!(!error.contains(&canary));
    }
}
