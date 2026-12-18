use super::*;

/// Rereview I1: the notice names `127.0.0.1` and the server's own port,
/// whichever loopback name the client calls it by. Re-review M5: that
/// host is the one the server binds, from one constant.
#[test]
fn bitwarden_references_require_an_exact_item_and_field() {
    let item = "7ac9cae8-5067-4faf-b6ab-acfd00e2c328";
    let reference = format!("bw://{item}/password");
    let (parsed, field) = bitwarden_reference(&reference).unwrap();
    assert_eq!(parsed.to_string(), item);
    assert_eq!(field, SecretField::Password);
    for input in [
        format!("bw://{item}/item"),
        format!("bw://{item}/password?session=other"),
        "bw://--session/password".into(),
    ] {
        assert!(bitwarden_reference(&input).is_err());
    }
    let login = |username: String| VaultSecretInput::Login {
        url: "https://example.test".into(),
        fields: LoginInput::Bitwarden {
            username,
            password: reference.clone(),
            totp: None,
        },
    };
    assert!(login(format!("bw://{item}/username"))
        .validate(None)
        .is_ok());
    assert!(login(reference.clone()).validate(None).is_err());
}

#[test]
fn the_own_address_notice_names_127_0_0_1_and_the_servers_port() {
    assert_eq!(crate::api::SERVER_BIND_HOST, "127.0.0.1");
    for (server, notice) in [
        (
            "http://127.0.0.1:3001",
            "Open Bruhs at http://127.0.0.1:3001 to see and change the vault.",
        ),
        (
            "http://localhost:4100/",
            "Open Bruhs at http://127.0.0.1:4100 to see and change the vault.",
        ),
        (
            "http://[::1]:3005/api",
            "Open Bruhs at http://127.0.0.1:3005 to see and change the vault.",
        ),
        ("https://api.bruhs.localhost", OPEN_FROM_OWN_ADDRESS),
        ("http://[::1]", OPEN_FROM_OWN_ADDRESS),
        ("not a url", OPEN_FROM_OWN_ADDRESS),
    ] {
        assert_eq!(open_from_own_address(server), notice, "{server}");
    }
}
/// Fix wave B item 1: each owner refusal names the exact address, and
/// nothing else is rewritten.
#[test]
fn owner_refusals_name_the_exact_address() {
    for (refusal, shown) in [
        (
            OWNER_ONLY,
            "Open Bruhs at http://127.0.0.1:3005 to change the vault.",
        ),
        (
            OWNER_ONLY_CARD,
            "Open Bruhs at http://127.0.0.1:3005 to answer this card.",
        ),
        (
            OWNER_ONLY_DELETE_BRUH,
            "Open Bruhs at http://127.0.0.1:3005 to delete a bruh.",
        ),
        (
            crate::crew::OWNER_ONLY_APPS,
            "Open Bruhs at http://127.0.0.1:3005 to change plugins.",
        ),
        (
            crate::crew::OWNER_ONLY_ACCESS,
            "Open Bruhs at http://127.0.0.1:3005 to raise a bruh's access.",
        ),
        (
            crate::crew::COMPUTER_OWNER_ONLY,
            "Open Bruhs at http://127.0.0.1:3005 to use a bruh's Computer.",
        ),
    ] {
        assert!(is_owner_refusal(refusal), "{refusal}");
        assert_eq!(at_own_address(refusal, "http://localhost:3005/"), shown);
        // With no port the copy names none.
        assert_eq!(
            at_own_address(refusal, "https://api.bruhs.localhost"),
            refusal
        );
    }
    for other in [
        OPEN_FROM_OWN_ADDRESS,
        "Open Bruhs from its own address to do anything at all.",
        "That bruh doesn't exist.",
    ] {
        assert!(!is_owner_refusal(other), "{other}");
        assert_eq!(at_own_address(other, "http://127.0.0.1:3005"), other);
    }
}

use serde_json::json;

/// Both apps show a failed vault call this way (V Task 14 minor): only
/// a refusal's or an unavailable store's own sentence, else fixed copy.
#[test]
fn a_failed_vault_call_shows_only_the_services_fixed_sentence() {
    let status = |code, error| vault_failure_message(VaultFailure::Status { code, error });
    assert_eq!(status(409, Some(DUPLICATE_NAME)), DUPLICATE_NAME);
    assert_eq!(status(403, Some(OWNER_ONLY)), OWNER_ONLY);
    let keychain = "Could not access the OS credential store. Unlock it and retry.";
    assert_eq!(status(503, Some(keychain)), keychain);
    assert_eq!(status(400, Some(" padded ")), "padded");
    // A 500 or a 502 can carry any internal text; it never shows.
    assert_eq!(
        status(500, Some("snapshot failed: /private/path")),
        VAULT_FAILED
    );
    assert_eq!(status(502, Some("proxy")), VAULT_FAILED);
    for unreadable in [None, Some(""), Some("   ")] {
        assert_eq!(status(400, unreadable), VAULT_FAILED);
    }
    let long = "x".repeat(513);
    assert_eq!(status(400, Some(&long)), VAULT_FAILED);
    assert_eq!(status(400, Some(&long[..512])), &long[..512]);
    // No answer in time says so the same way on both apps.
    assert_eq!(
        vault_failure_message(VaultFailure::NoAnswer),
        VAULT_UNREACHABLE
    );
    assert_eq!(vault_failure_message(VaultFailure::Other), VAULT_FAILED);
    // Rereview M5: only a change with no answer may have landed; the
    // page reloads and warns rather than confirms.
    assert!(VaultFailure::NoAnswer.may_have_landed());
    assert!(!VaultFailure::Other.may_have_landed());
    for code in [409, 503] {
        assert!(!VaultFailure::Status { code, error: None }.may_have_landed());
    }
    assert_eq!(VaultNotice::MayHaveChanged.message(), MAY_HAVE_CHANGED);
    assert!(VaultNotice::MayHaveChanged.warns());
    assert_eq!(VaultNotice::Saved.message(), ENTRY_UPDATED);
    assert!(!VaultNotice::Saved.warns());
    // The page outwaits the server's own bounds: a 30 s keychain read
    // and a 25 s `op` call.
    assert_eq!(VAULT_CALL_TIMEOUT_MS, 75_000);
}

/// Compiles only while `T` implements neither `Debug` nor `Clone`: with
/// either, the trait call below has two candidate impls and is ambiguous.
macro_rules! assert_no_debug_or_clone {
        ($($ty:ty),+ $(,)?) => {{
            trait AmbiguousIfDebug<A> {
                fn check() {}
            }
            impl<T: ?Sized> AmbiguousIfDebug<()> for T {}
            struct IsDebug;
            impl<T: ?Sized + std::fmt::Debug> AmbiguousIfDebug<IsDebug> for T {}
            trait AmbiguousIfClone<A> {
                fn check() {}
            }
            impl<T: ?Sized> AmbiguousIfClone<()> for T {}
            struct IsClone;
            impl<T: ?Sized + Clone> AmbiguousIfClone<IsClone> for T {}
            $(
                <$ty as AmbiguousIfDebug<_>>::check();
                <$ty as AmbiguousIfClone<_>>::check();
            )+
        }};
    }
pub(super) use assert_no_debug_or_clone;

#[test]
fn scopes_and_kinds_have_stable_wire_shapes() {
    assert_eq!(
        serde_json::to_value(CredentialScope::Bruh {
            agent_id: "a".into()
        })
        .unwrap(),
        json!({"type": "bruh", "agent_id": "a"})
    );
    assert_eq!(CredentialScope::Global.key(), "global");
    assert_eq!(
        CredentialScope::Bruh {
            agent_id: "a1".into()
        }
        .key(),
        "bruh:a1"
    );
    let project = CredentialScope::Project { path: "/p".into() }.key();
    assert!(project.starts_with("project:") && project.len() == "project:".len() + 16);
    let login: VaultKind =
        serde_json::from_value(json!({"kind": "login", "url": "https://a.test/in",
            "fields": {"source": "saved", "username": "me", "totp": true}}))
        .unwrap();
    let VaultKind::Login(meta) = &login else {
        panic!()
    };
    assert_eq!(
        meta.fields(),
        [
            SecretField::Username,
            SecretField::Password,
            SecretField::Totp
        ]
    );
    let entry: VaultEntry = serde_json::from_value(
        json!({"id": "v1-x", "name": "N", "scope": {"type": "global"},
            "kind": {"kind": "value"}, "state": "saved", "future": 1}),
    )
    .unwrap();
    assert_eq!(entry.attention, None);
}

#[test]
fn app_tokens_are_vault_entries_no_fill_or_key_can_use() {
    let entry: VaultEntry = serde_json::from_value(json!({"id": "v1-g", "name": "GitHub me",
            "scope": {"type": "global"},
            "kind": {"kind": "app_token", "app": "github", "account": "me"}, "state": "saved"}))
    .unwrap();
    let VaultKind::AppToken(meta) = &entry.kind else {
        panic!()
    };
    assert_eq!(
        (meta.app.as_str(), meta.account.as_str(), meta.params.len()),
        ("github", "me", 0)
    );
    let row = vault_row(&entry, &[]);
    assert_eq!(
        (row.kind, row.detail.as_deref(), row.editable),
        ("Plugin", Some("GitHub as me"), false)
    );
    assert_eq!(row.hint, Some(MANAGE_IN_APPS));
    // Check stays: it runs the app's test call.
    assert!(row.checkable);
    assert!(!crate::crew::usable_by(&entry, "a", &["v1-g".into()]));
    assert!(
        crate::crew::vault_choices(std::slice::from_ref(&entry), "a")
            .shared
            .is_empty()
    );
    let mut own = entry.clone();
    own.scope = CredentialScope::Bruh {
        agent_id: "a".into(),
    };
    assert!(!crate::crew::usable_by(&own, "a", &[]));
    assert!(crate::crew::vault_choices(&[own], "a").own.is_empty());
    // The wire shape round-trips, params included.
    let mut params = BTreeMap::new();
    params.insert("site".to_owned(), "acme".to_owned());
    let legacy = VaultKind::AppToken(AppTokenMeta {
        app: "legacy".into(),
        account: "me@acme.test".into(),
        params,
    });
    let wire = json!(legacy);
    assert_eq!(
        wire,
        json!({"kind": "app_token", "app": "legacy", "account": "me@acme.test",
                "params": {"site": "acme"}})
    );
    assert_eq!(serde_json::from_value::<VaultKind>(wire).unwrap(), legacy);
}

#[test]
fn unknown_source_and_vault_kinds_read_as_other() {
    let entry: VaultEntry = serde_json::from_value(json!({"id": "v1-x", "name": "N",
            "scope": {"type": "global"}, "kind": {"kind": "passkey", "rp": "x"}, "state": "saved"}))
    .unwrap();
    assert_eq!(entry.kind, VaultKind::Other);
    let row = vault_row(&entry, &[]);
    assert_eq!(
        (row.detail.as_deref(), row.checkable, row.editable),
        (Some("From a newer Bruhs."), false, false)
    );
    assert_eq!((row.kind, row.hint), ("Other", None));
    assert!(!crate::crew::usable_by(&entry, "a", &["v1-x".into()]));
    assert!(crate::crew::vault_choices(&[entry], "a").shared.is_empty());
}

fn app_create(
    scope: CredentialScope,
    app: &str,
    params: &[(&str, &str)],
    token: Option<&str>,
    key: Option<&str>,
) -> VaultCreate {
    VaultCreate {
        name: "App".into(),
        scope,
        secret: VaultSecretInput::AppToken {
            app: app.into(),
            account: "me".into(),
            params: params
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            token: token.map(Into::into),
            key: key.map(Into::into),
        },
    }
}

#[test]
fn app_token_creates_check_scope_app_token_and_params() {
    let token = "ghp_0123456789";
    let global = || CredentialScope::Global;
    assert_eq!(
        app_create(global(), "github", &[], Some(token), None).validate(),
        Ok(())
    );
    let bruh = CredentialScope::Bruh {
        agent_id: "a".into(),
    };
    assert_eq!(
        app_create(bruh, "github", &[], Some(token), None).validate(),
        Ok(())
    );
    for path in ["/w", " "] {
        let project = CredentialScope::Project { path: path.into() };
        assert_eq!(
            app_create(project, "github", &[], Some(token), None).validate(),
            Err(APPS_NOT_PROJECTS)
        );
    }
    for app in ["", "gitlab", "GitHub"] {
        assert_eq!(
            app_create(global(), app, &[], Some(token), None).validate(),
            Err(CHOOSE_APP),
            "{app}"
        );
    }
    assert_eq!(
        app_create(global(), "github", &[], None, None).validate(),
        Err(crate::apps::ENTER_TOKEN)
    );
    assert_eq!(
        app_create(global(), "github", &[], Some("short"), None).validate(),
        Err(crate::apps::TOKEN_SHAPE)
    );
    assert_eq!(
        app_create(global(), "github", &[], Some(token), Some("key0123456")).validate(),
        Err(INVALID_ENTRY)
    );
    for stray in ["key", "token", "region"] {
        assert_eq!(
            app_create(global(), "github", &[(stray, "x")], Some(token), None).validate(),
            Err(INVALID_ENTRY),
            "{stray}"
        );
    }
    // The account is metadata the test call named: shown, so plain.
    let mut odd = app_create(global(), "github", &[], Some(token), None);
    if let VaultSecretInput::AppToken { account, .. } = &mut odd.secret {
        *account = "me\u{202e}".into();
    }
    assert_eq!(odd.validate(), Err(INVALID_ENTRY));
    for (chars, want) in [
        (MAX_APP_ACCOUNT_CHARS, Ok(())),
        (MAX_APP_ACCOUNT_CHARS + 1, Err(INVALID_ENTRY)),
    ] {
        let mut long = app_create(global(), "github", &[], Some(token), None);
        if let VaultSecretInput::AppToken { account, .. } = &mut long.secret {
            *account = "é".repeat(chars);
        }
        assert_eq!(long.validate(), want, "{chars}");
    }
    assert_eq!(MAX_APP_ACCOUNT_CHARS, crate::apps::MAX_ACCOUNT_CHARS);
    let meta = app_create(global(), "github", &[], Some(token), None)
        .secret
        .kind_meta();
    assert_eq!(
        meta,
        Some(VaultKind::AppToken(AppTokenMeta {
            app: "github".into(),
            account: "me".into(),
            params: BTreeMap::new(),
        }))
    );
}

#[test]
fn app_token_updates_keep_their_app_and_other_never_changes() {
    let existing = VaultKind::AppToken(AppTokenMeta {
        app: "github".into(),
        account: "me".into(),
        params: BTreeMap::new(),
    });
    let update = |app: &str, token: Option<&str>| VaultUpdate {
        secret: VaultSecretInput::AppToken {
            app: app.into(),
            account: "me".into(),
            params: BTreeMap::new(),
            token: token.map(Into::into),
            key: None,
        },
    };
    assert_eq!(update("github", None).validate(&existing), Ok(()));
    assert_eq!(
        update("github", Some("ghp_0123456789")).validate(&existing),
        Ok(())
    );
    assert_eq!(update("linear", None).validate(&existing), Err(KIND_FIXED));
    assert_eq!(
        VaultUpdate {
            secret: VaultSecretInput::Value {
                value: Some("v".into())
            }
        }
        .validate(&existing),
        Err(KIND_FIXED)
    );
    // Nothing a client sends changes an entry from a newer Bruhs.
    assert_eq!(
        VaultUpdate {
            secret: VaultSecretInput::Value { value: None }
        }
        .validate(&VaultKind::Other),
        Err(KIND_FIXED)
    );
    assert_eq!(
        update("github", None).validate(&VaultKind::Other),
        Err(KIND_FIXED)
    );
}

#[test]
fn project_scope_keys_hash_the_path() {
    let key = CredentialScope::Project { path: "/p".into() }.key();
    let hash = format!("{:x}", Sha256::digest(b"/p"));
    assert_eq!(key, format!("project:{}", &hash[..16]));
    assert_ne!(key, CredentialScope::Project { path: "/q".into() }.key());
    assert_eq!(SecretField::Totp.label(), "one-time code");
    let listing: VaultListing = serde_json::from_value(json!({})).unwrap();
    assert_eq!(listing, VaultListing::default());
}

#[test]
fn login_origins_are_exact() {
    assert_eq!(
        login_origin("https://Accounts.Example.com:443/sign-in?x=1"),
        Ok("https://accounts.example.com".into())
    );
    assert_eq!(
        login_origin("http://192.168.1.4:8080/"),
        Ok("http://192.168.1.4:8080".into())
    );
    assert!(login_origin("http://localhost:3001/").is_err());
    assert!(login_origin("https://ex%61mple.com/").is_err());
    assert!(login_origin("ftp://a.test/").is_err());
    assert!(same_origin(Some("https://a.test/after"), "https://a.test"));
    assert!(!same_origin(Some("http://a.test/"), "https://a.test"));
    assert!(!same_origin(Some("https://www.a.test/"), "https://a.test"));
    assert!(!same_origin(None, "https://a.test"));
}

#[test]
fn login_origins_refuse_odd_pages_with_their_copy() {
    assert_eq!(login_origin("ftp://a.test/"), Err(SIGN_IN_SCHEME));
    assert_eq!(login_origin("about:blank"), Err(SIGN_IN_SCHEME));
    assert_eq!(login_origin("http://127.1/"), Err(SIGN_IN_LOCAL));
    assert_eq!(login_origin("https://[::1]:3001/"), Err(SIGN_IN_LOCAL));
    assert_eq!(login_origin("https://bruhs.localhost/"), Err(SIGN_IN_LOCAL));
    assert_eq!(login_origin("https://exämple.com/"), Err(SIGN_IN_ENCODED));
    assert_eq!(
        login_origin("HTTP://A.test:80/x"),
        Ok("http://a.test".into())
    );
    assert_eq!(
        login_origin("http://a.test:443/"),
        Ok("http://a.test:443".into())
    );
    assert_eq!(
        login_origin("https://[2001:db8::1]:8443/"),
        Ok("https://[2001:db8::1]:8443".into())
    );
    for bad in [
        "https://a.test:0/",
        "https://a.test:99999/",
        "https://a.test:x/",
        "https://:443/",
        "https://a*b.test/",
        "https:///in",
        "https://[2001:db8::g]/",
        "https://[2001:db8::1]x/",
    ] {
        assert_eq!(login_origin(bad), Err(SIGN_IN_SCHEME), "{bad}");
    }
    for bad in [
        "https://me:pw@a.test/",
        "https://me@a.test/",
        "https://a.test/ x",
        "https://a.test\\@b.test/",
    ] {
        assert_eq!(login_origin(bad), Err(SIGN_IN_ADDRESS), "{bad}");
    }
    assert!(!same_origin(Some("https://a.test:8443/"), "https://a.test"));
    assert!(same_origin(Some("HTTPS://A.TEST:443/"), "https://a.test"));
}

#[test]
fn ip_hosts_read_as_chrome_reports_them() {
    for (url, origin) in [
        ("http://192.168.001.004/", "http://192.168.1.4"),
        ("http://3232235780/", "http://192.168.1.4"),
        ("http://0xC0A80104:8080/", "http://192.168.1.4:8080"),
        ("http://192.168.260/", "http://192.168.1.4"),
        ("http://010.0.0.1/", "http://8.0.0.1"),
        ("http://8.8.8.8./", "http://8.8.8.8"),
        ("https://[2001:db8:0:0::1]/", "https://[2001:db8::1]"),
        (
            "https://[2001:DB8:0000:0000:0000:0000:0000:0001]/",
            "https://[2001:db8::1]",
        ),
        (
            "https://[2001:db8:0:1:0:0:0:1]/",
            "https://[2001:db8:0:1::1]",
        ),
        ("https://[2001:0:0:1:0:0:1:1]/", "https://[2001::1:0:0:1:1]"),
        (
            "https://[2001:db8:1:1:1:1:0:1]/",
            "https://[2001:db8:1:1:1:1:0:1]",
        ),
        ("https://[::ffff:8.8.8.8]/", "https://[::ffff:808:808]"),
    ] {
        assert_eq!(login_origin(url).as_deref(), Ok(origin), "{url}");
        assert!(same_origin(Some(url), origin), "{url}");
    }
    assert!(same_origin(
        Some("http://192.168.1.4/x"),
        "http://192.168.1.4"
    ));
    for local in [
        "http://0177.0.0.1/",
        "http://2130706433/",
        "https://[0:0:0:0:0:0:0:1]/",
    ] {
        assert_eq!(login_origin(local), Err(SIGN_IN_LOCAL), "{local}");
    }
    for bad in [
        "http://1.2.3.256/",
        "http://a.123/",
        "http://1.2.3.4.5/",
        "http://09.1.1.1/",
    ] {
        assert_eq!(login_origin(bad), Err(SIGN_IN_SCHEME), "{bad}");
    }
    assert_eq!(login_origin("http://a1.test/"), Ok("http://a1.test".into()));
}

#[test]
fn references_and_names_are_checked() {
    assert!(validate_op_reference("op://Private/GitHub/password").is_ok());
    assert!(
        validate_op_reference("op://Private/GitHub/Security/one-time password?attribute=otp")
            .is_ok()
    );
    assert_eq!(
        validate_op_reference("op://Private/GitHub"),
        Err("Use a reference like op://Vault/Item/field.")
    );
    assert!(
        validate_op_reference("op://a//b").is_err()
            && validate_op_reference("op://a/b/c\n").is_err()
    );
    assert_eq!(validate_entry_name("  "), Err("Enter a name."));
    assert!(validate_entry_name(&"x".repeat(81)).is_err());
    assert!(validate_entry_name("A\u{202e}B").is_err());
}

#[test]
fn references_and_names_refuse_the_rest() {
    for bad in [
        "op://a/b/c/d/e",
        "https://a/b/c",
        "op://a/b/c?ssh-format=openssh",
        "op://a/b/c?attribute=",
        "op://a/b/c?attribute=o t p",
        "op://a/b/\u{200b}c",
        "op://a/b/$(id)",
        "op://a/b/`id`",
        "op://a/b/c;rm x",
        "op://a/b/c|d",
        "op://a/b/\"c\"",
        "op://a/b/'c'",
        "op://a/b/<c>",
        "op://a/b/c&d",
        "op://Priv\u{0430}te/b/c",
        "op://a/ /c",
    ] {
        assert_eq!(validate_op_reference(bad), Err(REFERENCE_SHAPE), "{bad}");
    }
    let long = format!("op://v/i/{}", "f".repeat(MAX_REFERENCE_BYTES));
    assert_eq!(validate_op_reference(&long), Err(REFERENCE_SHAPE));
    assert_eq!(validate_entry_name(&"x".repeat(81)), Err(NAME_TOO_LONG));
    assert!(validate_entry_name(&format!(" {} ", "x".repeat(80))).is_ok());
    assert_eq!(validate_entry_name("A\u{202e}B"), Err(NAME_CHARACTERS));
    assert_eq!(validate_entry_name("A\tB"), Err(NAME_CHARACTERS));
}

fn saved(password: Option<&str>) -> VaultSecretInput {
    VaultSecretInput::Login {
        url: "https://github.com/login".into(),
        fields: LoginInput::Saved {
            username: "me".into(),
            password: password.map(Into::into),
            totp: TotpInput::Keep,
        },
    }
}

fn github_login() -> VaultKind {
    VaultKind::Login(LoginMeta {
        url: "https://github.com/login".into(),
        fields: LoginFields::Saved {
            username: "me".into(),
            totp: false,
        },
    })
}

#[test]
fn creates_and_updates_follow_their_kind() {
    let create = |secret| VaultCreate {
        name: "GitHub".into(),
        scope: CredentialScope::Global,
        secret,
    };
    assert!(create(saved(Some("pw"))).validate().is_ok());
    assert_eq!(create(saved(None)).validate(), Err("Enter a password."));
    assert_eq!(
        create(VaultSecretInput::Value { value: None }).validate(),
        Err("Enter a value.")
    );
    let existing = VaultKind::Value;
    assert_eq!(
        VaultUpdate {
            secret: saved(None)
        }
        .validate(&existing),
        Err("Keep the entry's kind. Delete it and create another to change it.")
    );
    assert!(VaultUpdate {
        secret: VaultSecretInput::Value { value: None }
    }
    .validate(&existing)
    .is_ok());

    // Ruling F3: a login's origin stays; its path, username and values can change.
    let login = github_login();
    let moved = VaultUpdate {
        secret: VaultSecretInput::Login {
            url: "https://evil.test/login".into(),
            fields: LoginInput::Saved {
                username: "me".into(),
                password: None,
                totp: TotpInput::Keep,
            },
        },
    };
    assert_eq!(
        moved.validate(&login),
        Err("Delete it and create it again to use it on another site.")
    );
    let new_path = VaultUpdate {
        secret: VaultSecretInput::Login {
            url: "https://GitHub.com:443/session".into(),
            fields: LoginInput::Saved {
                username: "someone".into(),
                password: None,
                totp: TotpInput::Keep,
            },
        },
    };
    assert!(new_path.validate(&login).is_ok());
}

#[test]
fn creates_check_scopes_values_and_logins() {
    let create = |scope, secret| VaultCreate {
        name: "N".into(),
        scope,
        secret,
    };
    let value = |value: &str| VaultSecretInput::Value {
        value: Some(value.into()),
    };
    let global = || CredentialScope::Global;
    assert_eq!(
        create(CredentialScope::Project { path: " ".into() }, value("v")).validate(),
        Err(ENTER_PROJECT)
    );
    assert_eq!(
        create(
            CredentialScope::Bruh {
                agent_id: String::new()
            },
            value("v")
        )
        .validate(),
        Err(CHOOSE_BRUH)
    );
    assert_eq!(create(global(), value("")).validate(), Err(ENTER_VALUE));
    assert_eq!(create(global(), value("a\0b")).validate(), Err(VALUE_NUL));
    assert!(create(global(), value(&"v".repeat(MAX_VALUE_BYTES)))
        .validate()
        .is_ok());
    assert_eq!(
        create(global(), value(&"v".repeat(MAX_VALUE_BYTES + 1))).validate(),
        Err(VALUE_TOO_LONG)
    );
    let login = |username: &str, password: &str, totp| VaultSecretInput::Login {
        url: "https://a.test/in".into(),
        fields: LoginInput::Saved {
            username: username.into(),
            password: Some(password.into()),
            totp,
        },
    };
    assert_eq!(
        create(
            global(),
            login("me", &"p".repeat(MAX_PASSWORD_BYTES + 1), TotpInput::Keep)
        )
        .validate(),
        Err(PASSWORD_TOO_LONG)
    );
    assert_eq!(
        create(global(), login("me", "", TotpInput::Keep)).validate(),
        Err(ENTER_PASSWORD)
    );
    assert_eq!(
        create(global(), login(&"u".repeat(257), "pw", TotpInput::Keep)).validate(),
        Err(USERNAME_TOO_LONG)
    );
    assert_eq!(
        create(global(), login("m\ne", "pw", TotpInput::Keep)).validate(),
        Err(USERNAME_CHARACTERS)
    );
    assert_eq!(
        create(
            global(),
            login(
                "me",
                "pw",
                TotpInput::Set {
                    setup: "GEZD1".into()
                }
            )
        )
        .validate(),
        Err("Enter a setup key of at least 16 letters and digits from 2 to 7.")
    );
    assert!(create(
        global(),
        login(
            "me",
            "pw",
            TotpInput::Set {
                setup: "GEZDGNBVGY3TQOJQ".into()
            }
        )
    )
    .validate()
    .is_ok());
    let local = VaultSecretInput::Login {
        url: "http://localhost:3001/".into(),
        fields: LoginInput::Saved {
            username: "me".into(),
            password: Some("pw".into()),
            totp: TotpInput::Keep,
        },
    };
    assert_eq!(create(global(), local).validate(), Err(SIGN_IN_LOCAL));
    let one_password = |totp: Option<&str>| VaultSecretInput::Login {
        url: "https://a.test/in".into(),
        fields: LoginInput::OnePassword {
            username: "op://P/A/username".into(),
            password: "op://P/A/password".into(),
            totp: totp.map(Into::into),
        },
    };
    assert!(
        create(global(), one_password(Some("op://P/A/otp?attribute=otp")))
            .validate()
            .is_ok()
    );
    assert_eq!(
        create(global(), one_password(Some("op://P/A"))).validate(),
        Err(REFERENCE_SHAPE)
    );
    assert_eq!(
        create(
            global(),
            VaultSecretInput::OnePassword {
                reference: "nope".into()
            }
        )
        .validate(),
        Err(REFERENCE_SHAPE)
    );
    let mut bad_name = create(global(), value("v"));
    bad_name.name = " ".into();
    assert_eq!(bad_name.validate(), Err(ENTER_NAME));
    // A body's name is stored trimmed.
    let mut padded: VaultCreate = serde_json::from_value(json!({"name": " GitHub ",
            "scope": {"type": "global"}, "secret": {"kind": "value", "value": "v"}}))
    .unwrap();
    assert!(padded.validate().is_ok());
    assert_eq!(padded.name, "GitHub");
}

#[test]
fn updates_keep_missing_values_and_switch_sources_with_one() {
    let value = VaultUpdate {
        secret: VaultSecretInput::Value {
            value: Some(String::new()),
        },
    };
    assert_eq!(value.validate(&VaultKind::Value), Err(ENTER_VALUE));
    assert!(VaultUpdate {
        secret: saved(None)
    }
    .validate(&github_login())
    .is_ok());
    let from_one_password = VaultKind::Login(LoginMeta {
        url: "https://github.com/login".into(),
        fields: LoginFields::OnePassword {
            username: "op://P/G/username".into(),
            password: "op://P/G/password".into(),
            totp: None,
        },
    });
    assert_eq!(
        VaultUpdate {
            secret: saved(None)
        }
        .validate(&from_one_password),
        Err(ENTER_PASSWORD)
    );
    assert!(VaultUpdate {
        secret: saved(Some("pw"))
    }
    .validate(&from_one_password)
    .is_ok());
    let reference = VaultKind::OnePassword {
        reference: "op://P/A/b".into(),
    };
    assert_eq!(
        VaultUpdate {
            secret: VaultSecretInput::Value { value: None }
        }
        .validate(&reference),
        Err(KIND_FIXED)
    );
    assert_eq!(
        VaultUpdate {
            secret: VaultSecretInput::OnePassword {
                reference: "op://P/A".into()
            }
        }
        .validate(&reference),
        Err(REFERENCE_SHAPE)
    );
}

#[test]
fn kind_meta_keeps_metadata_only() {
    assert!(VaultSecretInput::Value {
        value: Some("v".into())
    }
    .kind_meta()
    .is_none());
    let with_code = VaultSecretInput::Login {
        url: "https://a.test/in".into(),
        fields: LoginInput::Saved {
            username: "me".into(),
            password: Some("pw".into()),
            totp: TotpInput::Set {
                setup: "GEZDGNBVGY3TQOJQ".into(),
            },
        },
    };
    assert_eq!(
        with_code.kind_meta(),
        Some(VaultKind::Login(LoginMeta {
            url: "https://a.test/in".into(),
            fields: LoginFields::Saved {
                username: "me".into(),
                totp: true
            },
        }))
    );
    let VaultKind::Login(mut meta) = saved(Some("pw")).kind_meta().unwrap() else {
        panic!()
    };
    assert_eq!(
        meta.fields(),
        [SecretField::Username, SecretField::Password]
    );
    // A Saved login without a username offers no username to fill.
    meta.fields = LoginFields::Saved {
        username: String::new(),
        totp: true,
    };
    assert_eq!(meta.fields(), [SecretField::Password, SecretField::Totp]);
    assert_eq!(meta.origin().as_deref(), Some("https://github.com"));
}

/// A random marker that can't appear by chance. Its `1` keeps it from
/// ever being valid base32.
pub(super) fn canary() -> String {
    format!("canary1{}", crate::Uuid::new_v4().simple())
}

#[test]
fn values_never_reach_metadata_debug_or_errors() {
    assert_no_debug_or_clone!(
        VaultCreate,
        VaultUpdate,
        VaultSecretInput,
        LoginInput,
        TotpInput,
        TotpWire
    );
    let (password, setup_word, value) = (canary(), canary(), canary());
    let login = VaultSecretInput::Login {
        url: "https://a.test/in".into(),
        fields: LoginInput::Saved {
            username: "me".into(),
            password: Some(password.clone()),
            totp: TotpInput::Set {
                setup: format!("GEZDGNBVGY3TQOJQ{setup_word}"),
            },
        },
    };
    let meta = login.kind_meta().unwrap();
    let entry = VaultEntry {
        id: "v1-a".into(),
        name: "N".into(),
        scope: CredentialScope::Global,
        kind: meta,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let listing = VaultListing {
        entries: vec![entry.clone()],
        ..VaultListing::default()
    };
    let shown = [
        format!("{entry:?}"),
        format!("{listing:?}"),
        serde_json::to_string(&listing).unwrap(),
    ];
    for text in &shown {
        assert!(
            !text.contains(&password) && !text.contains(&setup_word),
            "{text}"
        );
    }
    // Validation answers with fixed copy, never the input.
    let mut create = VaultCreate {
        name: "N".into(),
        scope: CredentialScope::Global,
        secret: login,
    };
    let error = create.validate().unwrap_err();
    assert!(!error.contains(&setup_word));
    let mut nul = VaultCreate {
        name: "N".into(),
        scope: CredentialScope::Global,
        secret: VaultSecretInput::Value {
            value: Some(format!("{value}\0")),
        },
    };
    assert_eq!(nul.validate(), Err(VALUE_NUL));
    // An app token's values stay out of its metadata and errors too.
    let (token, key) = (canary(), canary());
    let mut app = app_create(
        CredentialScope::Project { path: "/w".into() },
        "stripe",
        &[],
        Some(&token),
        Some(&key),
    );
    let meta = format!("{:?}", app.secret.kind_meta());
    assert!(!meta.contains(&token) && !meta.contains(&key), "{meta}");
    let error = app.validate().unwrap_err();
    assert!(!error.contains(&token) && !error.contains(&key));
}

#[test]
fn write_only_bodies_refuse_unknown_fields() {
    let body = |secret: serde_json::Value| {
        serde_json::from_value::<VaultCreate>(
            json!({"name": "N", "scope": {"type": "global"}, "secret": secret}),
        )
    };
    assert!(body(json!({"kind": "value", "value": "v"})).is_ok());
    assert!(body(json!({"kind": "value", "value": "v", "extra": 1})).is_err());
    assert!(body(json!({"kind": "login", "url": "https://a.test",
            "fields": {"source": "saved", "username": "me", "password": "pw",
                "totp": {"action": "set", "setup": "GEZDGNBVGY3TQOJQ"}}}))
    .is_ok());
    assert!(body(json!({"kind": "login", "url": "https://a.test",
            "fields": {"source": "saved", "username": "me", "secret": "pw"}}))
    .is_err());
    let update: VaultUpdate =
        serde_json::from_value(json!({"secret": {"kind": "login", "url": "https://a.test",
                "fields": {"source": "saved", "username": "me"}}}))
        .unwrap();
    assert!(matches!(
        update.secret,
        VaultSecretInput::Login {
            fields: LoginInput::Saved {
                password: None,
                totp: TotpInput::Keep,
                ..
            },
            ..
        }
    ));
    assert!(serde_json::from_value::<VaultUpdate>(
        json!({"secret": {"kind": "value"}, "name": "renamed"})
    )
    .is_err());
    // Every action reads back what a client sends.
    for input in [
        TotpInput::Keep,
        TotpInput::Remove,
        TotpInput::Set {
            setup: "GEZDGNBVGY3TQOJQ".into(),
        },
    ] {
        let wire = serde_json::to_value(&input).unwrap();
        let back: TotpInput = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), wire);
    }
    assert_eq!(
        serde_json::to_value(TotpInput::Remove).unwrap(),
        json!({"action": "remove"})
    );
    // A setup key beside Keep is refused, not dropped.
    assert!(body(json!({"kind": "login", "url": "https://a.test",
            "fields": {"source": "saved", "username": "me", "password": "pw",
                "totp": {"action": "keep", "setup": "GEZDGNBVGY3TQOJQ"}}}))
    .is_err());
}
