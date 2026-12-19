use super::*;

#[test]
fn browser_cannot_open_local_files_or_credentials() {
    for invalid in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://u:p@example.com",
        "https://",
        "https://a\\@b",
        "http://a\nb",
    ] {
        assert!(validate_browser_url(invalid).is_err(), "{invalid}");
    }
    for valid in [
        "http://localhost:3000",
        "https://example.com/path?q=x",
        "about:blank",
    ] {
        assert!(validate_browser_url(valid).is_ok(), "{valid}");
    }
}

#[test]
fn dictation_preserves_selection_and_concurrent_edits() {
    assert_eq!(
        insert_dictation("fix bug", "fix bug", 4..7, "tests").unwrap(),
        "fix tests"
    );
    assert_eq!(
        insert_dictation("new draft", "fix bug", 4..7, "tests").unwrap(),
        "new draft tests"
    );
    assert_eq!(
        insert_dictation("keep", "keep", 0..4, "  ").unwrap(),
        "keep"
    );
    assert!(insert_dictation("é", "é", 1..2, "test").is_err());
}

#[test]
fn principals_keep_thread_ids_and_mark_bruhs() {
    assert_eq!(
        Principal::parse("thread-1"),
        Principal::Thread("thread-1".into())
    );
    assert_eq!(Principal::parse("bruh:a1"), Principal::Bruh("a1".into()));
    assert_eq!(Principal::Bruh("a1".into()).wire(), "bruh:a1");
    assert_eq!(Principal::parse("bruh:"), Principal::Thread("bruh:".into()));
}

#[test]
fn real_input_actions_have_stable_wire_names_and_kinds() {
    let at: BrowserAction =
        serde_json::from_str(r#"{"action":"click_at","x":10,"y":20.5}"#).unwrap();
    assert_eq!(at, BrowserAction::ClickAt { x: 10.0, y: 20.5 });
    let typed: BrowserAction = serde_json::from_str(r#"{"action":"type","text":"hi"}"#).unwrap();
    assert_eq!(
        typed,
        BrowserAction::Type {
            text: "hi".into(),
            selector: None
        }
    );
    assert_eq!(
        BrowserAction::Scroll { dx: 0.0, dy: 300.0 }.kind(),
        BrowserActionKind::Read
    );
    assert_eq!(
        BrowserAction::Navigate {
            url: "https://a.test".into()
        }
        .kind(),
        BrowserActionKind::Navigate
    );
    assert_eq!(
        BrowserAction::Key {
            key: "Enter".into()
        }
        .kind(),
        BrowserActionKind::Input
    );
    assert_eq!(
        BrowserAction::Evaluate {
            expression: "1".into()
        }
        .kind(),
        BrowserActionKind::Script
    );
    for hidden in [
        BrowserAction::Console,
        BrowserAction::Network,
        BrowserAction::Evaluate {
            expression: "1".into(),
        },
    ] {
        assert!(!hidden.for_bruhs());
    }
    // A secret with no field doesn't parse.
    assert!(serde_json::from_str::<BrowserAction>(
        r##"{"action":"fill","selector":"#p","secret":{"login_id":"x"}}"##
    )
    .is_err());
}

#[test]
fn fill_takes_text_or_a_vault_secret() {
    use crate::vault::SecretField;
    use serde_json::json;
    let secret: BrowserAction = serde_json::from_str(
            r##"{"action":"fill","selector":"#p","secret":{"login_id":"v1-a","field":"password"},"submit":true}"##,
        )
        .unwrap();
    assert_eq!(
        secret
            .secret_fill()
            .map(|(s, r, submit)| (s, r.field, submit)),
        Some(("#p", SecretField::Password, true))
    );
    let text: BrowserAction =
        serde_json::from_str(r##"{"action":"fill","selector":"#e","text":"a@b.test"}"##).unwrap();
    assert_eq!(text.secret_fill(), None);
    assert_eq!(
        serde_json::to_value(&text).unwrap(),
        json!({"action": "fill", "selector": "#e", "text": "a@b.test"})
    );
    let v = COMPUTER_VIEWPORT;
    let fill = |text: Option<&str>, secret: bool, submit: bool| BrowserAction::Fill {
        selector: "#x".into(),
        text: text.map(Into::into),
        secret: secret.then(|| SecretRef {
            login_id: "v1-a".into(),
            field: SecretField::Username,
        }),
        submit,
    };
    assert_eq!(
        validate_action(&fill(Some("a"), true, false), v),
        Err(FILL_TEXT_OR_SECRET)
    );
    assert_eq!(
        validate_action(&fill(None, false, false), v),
        Err(FILL_NEEDS_VALUE)
    );
    assert_eq!(
        validate_action(&fill(Some("a"), false, true), v),
        Err(SUBMIT_NEEDS_SECRET)
    );
    assert!(validate_action(&fill(None, true, true), v).is_ok());
    assert!(validate_action(&fill(Some("a"), false, false), v).is_ok());
    let logins = serde_json::from_str::<BrowserAction>(r#"{"action":"logins"}"#).unwrap();
    assert_eq!(logins.kind(), BrowserActionKind::Read);
    assert!(logins.for_bruhs());
    assert_eq!(
        serde_json::to_value(&logins).unwrap(),
        json!({"action": "logins"})
    );
    assert!(BRUH_BROWSER_ACTIONS.contains(&"logins"));
}

#[test]
fn bruh_navigation_refuses_encoded_and_mapped_hosts() {
    let v = COMPUTER_VIEWPORT;
    for url in [
        "http://%6Cocalhost:3001/",
        "http://%31%32%37.0.0.1/",
        "http://\u{ff4c}\u{ff4f}\u{ff43}\u{ff41}\u{ff4c}\u{ff48}\u{ff4f}\u{ff53}\u{ff54}/",
        "http://127\u{3002}0\u{3002}0\u{3002}1/",
    ] {
        let navigate = BrowserAction::Navigate { url: url.into() };
        assert_eq!(validate_action(&navigate, v), Err(ENCODED_HOST), "{url}");
    }
    // Encoding in the path is fine, and thread browsers keep their rules.
    let path = BrowserAction::Navigate {
        url: "https://example.com/a%20b?q=%41".into(),
    };
    assert!(validate_action(&path, v).is_ok());
    assert!(validate_browser_url("http://%6Cocalhost:3001/").is_ok());
    let local = BrowserAction::Navigate {
        url: "http://[::1]:3001/".into(),
    };
    assert_eq!(
        validate_action(&local, v),
        Err(crate::crew::LOCAL_HOST_DENIAL)
    );
}

#[test]
fn click_copy_names_the_computer_view() {
    assert_eq!(
        CLICK_OUTSIDE_COMPUTER,
        format!(
            "Click inside the {} by {} view.",
            COMPUTER_VIEWPORT.width, COMPUTER_VIEWPORT.height
        )
    );
}

#[test]
fn fill_text_has_the_type_budget() {
    let v = COMPUTER_VIEWPORT;
    let fill = |text: String| BrowserAction::Fill {
        selector: "#q".into(),
        text: Some(text),
        secret: None,
        submit: false,
    };
    assert!(validate_action(&fill("x".repeat(MAX_TYPE_CHARS)), v).is_ok());
    assert_eq!(
        validate_action(&fill("x".repeat(MAX_TYPE_CHARS + 1)), v),
        Err("Fill at most 2,000 characters at once.")
    );
}

#[test]
fn actions_stay_inside_the_view_and_their_budgets() {
    let v = COMPUTER_VIEWPORT;
    assert!(validate_action(
        &BrowserAction::ClickAt {
            x: 1280.0,
            y: 800.0
        },
        v
    )
    .is_ok());
    assert_eq!(
        validate_action(&BrowserAction::ClickAt { x: -1.0, y: 0.0 }, v),
        Err("Click inside the 1280 by 800 view.")
    );
    assert!(validate_action(
        &BrowserAction::ClickAt {
            x: f64::NAN,
            y: 0.0
        },
        v
    )
    .is_err());
    let long = "x".repeat(MAX_TYPE_CHARS + 1);
    assert_eq!(
        validate_action(
            &BrowserAction::Type {
                text: long,
                selector: None
            },
            v
        ),
        Err("Type at most 2,000 characters at once.")
    );
    assert_eq!(validate_action(&BrowserAction::Key { key: "F12".into() }, v),
            Err("Press Enter, Tab, Escape, Backspace, Delete, Space, an arrow key, Home, End, PageUp or PageDown."));
    assert!(validate_action(
        &BrowserAction::Scroll {
            dx: 0.0,
            dy: MAX_SCROLL_PX + 1.0
        },
        v
    )
    .is_err());
}
