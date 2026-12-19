use super::*;

#[test]
fn config_error_messages_mention_the_env_var() {
    let s = format!("{}", ConfigError::MissingClientId);
    assert!(s.contains("BRUHS_GOOGLE_CLIENT_ID"));
    let s = format!("{}", ConfigError::MissingClientSecret);
    assert!(s.contains("BRUHS_GOOGLE_CLIENT_SECRET"));
}

#[test]
fn for_test_substitutes_base_url() {
    let cfg = OAuthConfig::for_test("http://127.0.0.1:8765");
    assert_eq!(cfg.token_endpoint, "http://127.0.0.1:8765/token");
    assert_eq!(cfg.userinfo_endpoint, "http://127.0.0.1:8765/userinfo");
}
