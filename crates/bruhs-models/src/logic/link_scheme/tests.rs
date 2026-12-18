use super::*;

#[test]
fn web_and_mail_links_are_safe() {
    for url in [
        "https://example.com/a?b#c",
        "HTTP://example.com",
        " https://example.com",
        "ht\ttps://example.com",
        "mailto:me@example.com",
        "MailTo:me@example.com",
    ] {
        assert!(is_safe_link(url), "{url:?}");
    }
}

#[test]
fn every_other_scheme_and_schemeless_links_are_not() {
    for url in [
        "javascript:alert(1)",
        "\tjava\nscript:alert(1)",
        "\u{1}javascript:alert(1)",
        "data:text/html,<b>x</b>",
        "vbscript:msgbox(1)",
        "file:///Users/me/Downloads/run.command",
        "vscode://file/etc/hosts",
        "zoommtg://zoom.us/join",
        "x-apple.systempreferences:com.apple.preference.security",
        "smb://host/share",
        "bruhs://thread/1",
        "https\u{0}://example.com",
        "notes/plan.md",
        "/Users/me/plan.md",
        "./a:b",
        "//example.com/x",
        "#top",
        "",
    ] {
        assert!(!is_safe_link(url), "{url:?}");
    }
}

#[test]
fn the_scheme_is_read_like_a_browser() {
    assert_eq!(link_scheme("JaVa\tScript:x").as_deref(), Some("javascript"));
    assert_eq!(link_scheme("./a:b"), None);
    assert_eq!(link_scheme("?q=a:b"), None);
    assert_eq!(link_scheme("#a:b"), None);
    assert_eq!(link_scheme("me@example.com"), None);
}
