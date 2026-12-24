use super::*;

const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn a_sealed_token_opens_only_for_the_destination_it_was_issued_for() {
    let orchard = Destination::Https("https://orchard.invalid".into());
    let sealed = seal(&orchard, TOKEN).expect("sealed");
    assert_eq!(unseal(&sealed, &orchard).expect("token").as_str(), TOKEN);
    let ssh = |host: &str, remote_port| Destination::Ssh {
        profile: Uuid::from_u128(1),
        host: host.into(),
        ssh_port: 22,
        remote_port,
    };
    for other in [
        Destination::Https("https://elsewhere.invalid".into()),
        ssh("orchard.invalid", 45000),
    ] {
        let error = unseal(&sealed, &other).expect_err("another destination");
        assert!(error.contains("destination has changed"));
        assert!(!error.contains(TOKEN));
    }
    let sealed = seal(&ssh("orchard", 45000), TOKEN).expect("sealed");
    assert!(unseal(&sealed, &ssh("orchard", 45001)).is_err());
    assert!(unseal("not a record", &orchard).is_err());
}

#[test]
fn access_tokens_are_64_hex_digits() {
    assert_eq!(access_token(&format!(" {TOKEN}\n")), Ok(TOKEN));
    for bad in ["", "short", &"z".repeat(64), &"a".repeat(65)] {
        assert!(access_token(bad).is_err());
    }
}
