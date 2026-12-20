use super::*;
#[test]
fn remote_downloads_reject_local_reserved_and_mapped_targets() {
    for ip in [
        "127.0.0.1",
        "10.0.0.1",
        "169.254.169.254",
        "100.64.0.1",
        "192.0.0.1",
        "198.18.0.1",
        "0.0.0.0",
        "::1",
        "::ffff:127.0.0.1",
        "fc00::1",
        "2001:db8::1",
        "2002:7f00:1::1",
    ] {
        assert!(!public_ip(ip.parse().unwrap()), "{ip}");
    }
    assert!(public_ip("1.1.1.1".parse().unwrap()));
    assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
}
#[test]
fn redirects_and_embedded_credentials_share_the_same_validation() {
    for url in [
        "file:///etc/passwd",
        "http://127.0.0.1/x",
        "http://[::1]/x",
        "https://name:password@example.com/x",
    ] {
        assert!(validate_url(&url::Url::parse(url).unwrap()).is_err());
    }
}

#[test]
fn preview_budget_can_only_narrow_the_attachment_limit() {
    let captions = 1024 * 1024;
    assert!(check_length(captions, captions).is_ok());
    assert!(check_length(captions + 1, captions).is_err());
    assert!(check_length(MAX_FILE_BYTES, u64::MAX).is_ok());
    assert!(check_length(MAX_FILE_BYTES + 1, u64::MAX).is_err());
}
