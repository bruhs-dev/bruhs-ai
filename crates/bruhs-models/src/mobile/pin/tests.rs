use super::*;

#[test]
fn a_pin_round_trips_through_its_text() {
    let pin = HostPin::of_public_key(b"public key");
    let text = pin.to_string();
    assert_eq!(text.len(), 64);
    assert_eq!(HostPin::parse(&text), Some(pin));
    assert!(pin.matches(b"public key"));
    assert!(!pin.matches(b"another key"));
}

#[test]
fn only_64_lowercase_hex_digits_are_a_pin() {
    let text = HostPin::of_public_key(b"k").to_string();
    for bad in [
        String::new(),
        text[..63].to_owned(),
        format!("{text}0"),
        text.to_uppercase(),
        format!("{}g", &text[..63]),
        format!(" {}", &text[1..]),
    ] {
        assert_eq!(HostPin::parse(&bad), None, "{bad:?}");
    }
}

#[test]
fn the_pin_is_the_sha256_of_the_key() {
    // SHA-256("abc"), the FIPS 180-2 test vector.
    assert_eq!(
        HostPin::of_public_key(b"abc").to_string(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
