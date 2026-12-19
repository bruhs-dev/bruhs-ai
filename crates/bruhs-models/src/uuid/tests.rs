use super::*;

const TEXT: &str = "67e55044-10b1-426f-9247-bb680e5fe0c8";

#[test]
fn formats_round_trip() {
    let id = Uuid::parse_str(TEXT).unwrap();
    assert_eq!(id.to_string(), TEXT);
    assert_eq!(format!("{id:?}"), TEXT);
    assert_eq!(format!("{id:X}"), TEXT.to_uppercase());
    assert_eq!(format!("{:>40}", id), TEXT, "flags are ignored");
    assert_eq!(id.simple().to_string(), TEXT.replace('-', ""));
    assert_eq!(id.as_u128(), 0x67e5_5044_10b1_426f_9247_bb68_0e5f_e0c8);
    assert_eq!(Uuid::from_u128(id.as_u128()), id);
    assert_eq!(id.get_version_num(), 4);
    assert_eq!(String::from(id), TEXT);
}

#[test]
fn parses_every_accepted_form() {
    let id = Uuid::parse_str(TEXT).unwrap();
    for form in [
        TEXT.to_string(),
        TEXT.to_uppercase(),
        TEXT.replace('-', ""),
        format!("{{{TEXT}}}"),
        format!("urn:uuid:{TEXT}"),
        format!("URN:UUID:{TEXT}"),
    ] {
        assert_eq!(Uuid::parse_str(&form).unwrap(), id, "{form}");
    }
}

#[test]
fn rejects_with_uuid_crate_messages() {
    let cases = [
        ("", "invalid length: found 0"),
        (
            "67e5504410b1426f9247bb680e5fe0c",
            "invalid length: found 31",
        ),
        (
            "67e55044-10b1-426f-9247-bb680e5fe0cg",
            "invalid character: found `g` at 35",
        ),
        (
            "{67e55044-10b1-426f-9247-bb680e5fe0cg}",
            "invalid character: found `g` at 35",
        ),
        (
            "67e55044-10b1-426f-9247bb680e5fe0c8",
            "invalid group count: expected 5, found 4",
        ),
        (
            "67e5504-410b1-426f-9247-bb680e5fe0c8",
            "invalid group length in group 0: expected 8, found 7",
        ),
        ("{67e55044}", "invalid group count: expected 5, found 1"),
        ("urn:uuid:x", "invalid character: found `x` at 9"),
        (
            "{67e55044-10b1-426f-9247-bb680e5fe0c8",
            "invalid character: found `{` at 0",
        ),
    ];
    for (input, message) in cases {
        assert_eq!(
            Uuid::parse_str(input).unwrap_err().to_string(),
            message,
            "{input}"
        );
    }
    assert_eq!(
        Uuid::from_slice(&[0; 3]).unwrap_err().to_string(),
        "invalid length: expected 16 bytes, found 3"
    );
}

#[test]
fn v4_sets_version_and_variant() {
    let a = Uuid::new_v4();
    assert_eq!(a.get_version_num(), 4);
    assert_eq!(a.as_bytes()[8] & 0xc0, 0x80);
    assert_ne!(a, Uuid::new_v4());
}

#[test]
fn serde_text_and_errors() {
    let id = Uuid::parse_str(TEXT).unwrap();
    assert_eq!(serde_json::to_string(&id).unwrap(), format!("\"{TEXT}\""));
    assert_eq!(
        serde_json::from_str::<Uuid>(&format!("\"{TEXT}\"")).unwrap(),
        id
    );
    let error = serde_json::from_str::<Uuid>("\"0123\"")
        .unwrap_err()
        .to_string();
    assert!(
        error.starts_with("UUID parsing failed: invalid length: found 4"),
        "{error}"
    );
    // Like uuid: a human-readable format asks for a string, so a JSON
    // array of the 16 bytes is refused.
    let bytes: Vec<u8> = id.as_bytes().to_vec();
    let error = serde_json::from_value::<Uuid>(serde_json::json!(bytes))
        .unwrap_err()
        .to_string();
    assert_eq!(
        error,
        "invalid type: sequence, expected a formatted UUID string"
    );
}

#[test]
fn nil_and_default() {
    assert!(Uuid::nil().is_nil());
    assert_eq!(Uuid::default(), Uuid::nil());
    assert_eq!(
        Uuid::nil().to_string(),
        "00000000-0000-0000-0000-000000000000"
    );
}
