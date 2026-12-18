use super::*;

#[test]
fn rfc_4648_vectors() {
    let vectors = [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ];
    for (plain, encoded) in vectors {
        assert_eq!(STANDARD.encode(plain), encoded);
        assert_eq!(STANDARD.decode(encoded).unwrap(), plain.as_bytes());
        let bare = encoded.trim_end_matches('=');
        assert_eq!(STANDARD_NO_PAD.encode(plain), bare);
        assert_eq!(STANDARD_NO_PAD.decode(bare).unwrap(), plain.as_bytes());
    }
    assert_eq!(URL_SAFE.encode([0xfb, 0xff]), "-_8=");
    assert_eq!(URL_SAFE_NO_PAD.encode([0xfb, 0xff]), "-_8");
    assert_eq!(STANDARD.encode([0xfb, 0xff]), "+/8=");
}

#[test]
fn strictness_matches_base64_crate() {
    use DecodeError::*;
    let cases: [(&Engine, &str, DecodeError); 9] = [
        (&STANDARD, "Zg", InvalidPadding),
        (&STANDARD_NO_PAD, "Zg==", InvalidPadding),
        (&STANDARD, "Zh==", InvalidLastSymbol(1, b'h')),
        (&STANDARD, "Z", InvalidLength(1)),
        (&STANDARD, "Zm9v\n", InvalidByte(4, b'\n')),
        (&STANDARD, "-_8=", InvalidByte(0, b'-')),
        (&URL_SAFE, "+/8=", InvalidByte(0, b'+')),
        (&STANDARD, "Zg=a", InvalidByte(2, b'=')),
        (&STANDARD, "=Zg=", InvalidByte(0, b'=')),
    ];
    for (engine, input, error) in cases {
        assert_eq!(engine.decode(input), Err(error), "{input:?}");
    }
    assert_eq!(
        STANDARD.decode("Zh==").unwrap_err().to_string(),
        "Invalid last symbol 104, offset 1."
    );
}

#[test]
fn slice_and_vec_forms() {
    let mut out = [0_u8; 3];
    assert_eq!(STANDARD.decode_slice("Zm9v", &mut out), Ok(3));
    assert_eq!(&out, b"foo");
    let mut short = [0_u8; 2];
    assert_eq!(
        STANDARD.decode_slice("Zm9v", &mut short),
        Err(DecodeSliceError::OutputSliceTooSmall)
    );
    let mut buffer = b"x".to_vec();
    STANDARD.decode_vec("Zm9v", &mut buffer).unwrap();
    assert_eq!(buffer, b"xfoo");
    assert_eq!(decoded_len_estimate(5), 6);
    assert_eq!(decoded_len_estimate(8), 6);
}
