use super::*;

#[test]
fn parse_token_accepts_only_the_daemon_shape() {
    let token = "0123456789abcdef".repeat(4);
    assert_eq!(parse_token(&token), Some(token.as_str()));
    assert_eq!(parse_token(&format!("{token}\n")), Some(token.as_str()));
    for bad in [
        String::new(),
        token[1..].to_string(),
        format!("{token}0"),
        token.to_uppercase(),
        format!("{}g", &token[1..]),
        format!("Bearer {token}"),
    ] {
        assert_eq!(parse_token(&bad), None, "{bad:?}");
    }
}
