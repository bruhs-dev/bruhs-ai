use super::super::tests::{assert_no_debug_or_clone, canary};
use super::super::*;

fn ada() -> Vec<VaultBruh> {
    vec![VaultBruh {
        agent_id: "a".into(),
        name: "Ada".into(),
    }]
}

#[test]
fn forms_build_requests_and_rows_read_plainly() {
    let form = VaultForm {
        name: "Shop".into(),
        kind: FormKind::Login,
        url: "https://shop.test/in".into(),
        username: "me@shop.test".into(),
        password: "pw".into(),
        ..Default::default()
    };
    assert!(matches!(
        form_create(&form).unwrap().secret,
        VaultSecretInput::Login { .. }
    ));
    let one_password = VaultForm {
        kind: FormKind::Login,
        source: FormSource::OnePassword,
        url: "https://shop.test/in".into(),
        name: "Shop".into(),
        username_ref: "op://P/Shop/username".into(),
        password_ref: "op://P/Shop/password".into(),
        ..Default::default()
    };
    assert!(form_create(&one_password).is_ok());
    let entry = VaultEntry {
        id: "v1-a".into(),
        name: "Shop".into(),
        scope: CredentialScope::Bruh {
            agent_id: "a".into(),
        },
        kind: VaultKind::Login(LoginMeta {
            url: "https://shop.test/in".into(),
            fields: LoginFields::Saved {
                username: "me".into(),
                totp: true,
            },
        }),
        state: SavedCredentialState::Saved,
        attention: Some(VaultAttention::OnePasswordNeedsYou),
    };
    let row = vault_row(&entry, &ada());
    assert_eq!(
        (row.kind, row.scope.as_str(), row.detail.as_deref()),
        (
            "Login",
            "Ada's own",
            Some("https://shop.test as me, with a one-time code")
        )
    );
    assert_eq!(
        row.attention,
        Some("1Password needs you. Sign in to the 1Password app, then check again.")
    );
    // Ruling F2: a Saved login is in the keychain, not 1Password.
    assert_eq!(row.state, STATE_SAVED);
    assert!(form_for(&entry).password.is_empty());
    assert!(matches_search(&entry, &ada(), "ada"));
    assert_eq!(
        delete_entry_confirm("Shop"),
        "Delete Shop from the vault? Bruhs and threads that use it lose it."
    );
}

fn entry(scope: CredentialScope, kind: VaultKind) -> VaultEntry {
    VaultEntry {
        id: "v1-b".into(),
        name: "Deploy".into(),
        scope,
        kind,
        state: SavedCredentialState::Saved,
        attention: None,
    }
}

#[test]
fn rows_read_each_scope_kind_and_state() {
    let key = entry(
        CredentialScope::Project {
            path: "/w/a\u{202e}b".into(),
        },
        VaultKind::Value,
    );
    let row = vault_row(&key, &[]);
    assert_eq!(row.kind, "Key");
    assert_eq!(row.scope, "Project: /w/a\\u{202e}b");
    assert_eq!((row.detail, row.state), (None, STATE_SAVED));
    assert!(row.checkable && row.attention.is_none());
    let mut stuck = key;
    stuck.state = SavedCredentialState::NeedsAttention;
    assert_eq!(vault_row(&stuck, &[]).state, STATE_NEEDS_ATTENTION);

    let reference = entry(
        CredentialScope::Global,
        VaultKind::OnePassword {
            reference: "op://P/Deploy/token".into(),
        },
    );
    let row = vault_row(&reference, &[]);
    assert_eq!(
        (
            row.kind,
            row.scope.as_str(),
            row.detail.as_deref(),
            row.state
        ),
        (
            "1Password",
            "All projects",
            Some("op://P/Deploy/token"),
            STATE_IN_ONE_PASSWORD
        )
    );

    let login = entry(
        CredentialScope::Bruh {
            agent_id: "gone".into(),
        },
        VaultKind::Login(LoginMeta {
            url: "https://Shop.test:443/in".into(),
            fields: LoginFields::OnePassword {
                username: "op://P/S/username".into(),
                password: "op://P/S/password".into(),
                totp: None,
            },
        }),
    );
    let row = vault_row(&login, &ada());
    assert_eq!(
        (row.scope.as_str(), row.detail.as_deref(), row.state),
        (
            "gone's own",
            Some("https://shop.test from 1Password"),
            STATE_IN_ONE_PASSWORD
        )
    );
}

/// App tokens and entries from a newer Bruhs are read only here: the
/// form can't hold them, and any update it builds is refused.
#[test]
fn app_tokens_and_other_kinds_are_not_editable() {
    let app = entry(
        CredentialScope::Global,
        VaultKind::AppToken(AppTokenMeta {
            app: "figma".into(),
            account: "me\u{202e}".into(),
            params: std::collections::BTreeMap::new(),
        }),
    );
    // Its Delete says routines that watch it stop, as Disconnect does.
    assert_eq!(
        delete_question(&app),
        "Disconnect Deploy? Bruhs lose it, and routines that watch it stop."
    );
    assert_eq!(
        delete_question(&entry(CredentialScope::Global, VaultKind::Value)),
        delete_entry_confirm("Deploy")
    );
    let row = vault_row(&app, &[]);
    assert_eq!(
        (row.kind, row.detail.as_deref(), row.hint, row.editable),
        (
            KIND_APP,
            Some("Figma as me\\u{202e}"),
            Some(MANAGE_IN_APPS),
            false
        )
    );
    // An app the catalog no longer has still reads plainly.
    let gone = entry(
        CredentialScope::Global,
        VaultKind::AppToken(AppTokenMeta {
            app: "gone".into(),
            account: "me".into(),
            params: std::collections::BTreeMap::new(),
        }),
    );
    let row = vault_row(&gone, &[]);
    assert_eq!(row.detail.as_deref(), Some("gone as me"));
    assert!(!row.checkable && !row.editable && row.hint.is_none());
    let other = entry(CredentialScope::Global, VaultKind::Other);
    let row = vault_row(&other, &[]);
    assert_eq!(
        (row.kind, row.editable, row.checkable),
        (KIND_OTHER, false, false)
    );
    // This build can't vouch for where a newer kind keeps its value.
    assert_eq!(
        (row.state, row.detail.as_deref()),
        (STATE_UNKNOWN, Some(FROM_NEWER))
    );
    for stored in [&app, &other] {
        assert!(!stored.kind.editable());
        let mut form = form_for(stored);
        assert_eq!(form.name, "Deploy");
        form.value = "v".into();
        for kind in [FormKind::Value, FormKind::Login, FormKind::OnePassword] {
            form.kind = kind;
            assert_eq!(form_update(&form, stored).err(), Some(KIND_FIXED));
        }
    }
    for kind in [
        VaultKind::Value,
        VaultKind::OnePassword {
            reference: "op://P/I/f".into(),
        },
    ] {
        assert!(kind.editable() && vault_row(&entry(CredentialScope::Global, kind), &[]).editable);
    }
    let key = vault_row(&entry(CredentialScope::Global, VaultKind::Value), &[]);
    assert_eq!(key.hint, None);
}

#[test]
fn searches_look_at_names_sites_folders_and_bruhs() {
    let login = entry(
        CredentialScope::Global,
        VaultKind::Login(LoginMeta {
            url: "https://Shop.test/in".into(),
            fields: LoginFields::Saved {
                username: "me".into(),
                totp: false,
            },
        }),
    );
    assert!(matches_search(&login, &[], "SHOP.test"));
    assert!(matches_search(&login, &[], "deploy"));
    assert!(matches_search(&login, &[], "  "));
    assert!(!matches_search(&login, &[], "me"));
    let key = entry(
        CredentialScope::Project {
            path: "/Work/App".into(),
        },
        VaultKind::Value,
    );
    assert!(matches_search(&key, &[], "work/app"));
    assert!(!matches_search(&key, &ada(), "ada"));
    let own = entry(
        CredentialScope::Bruh {
            agent_id: "a".into(),
        },
        VaultKind::Value,
    );
    assert!(matches_search(&own, &ada(), "AD"));
    assert!(!matches_search(&own, &[], "ada"));
}

#[test]
fn forms_map_scopes_and_keep_empty_values() {
    let key = VaultForm {
        name: " Deploy ".into(),
        kind: FormKind::Value,
        scope: FormScope::Project,
        project: " /w ".into(),
        value: "v".into(),
        ..Default::default()
    };
    let create = form_create(&key).unwrap();
    assert_eq!(create.name, "Deploy");
    assert_eq!(create.scope, CredentialScope::Project { path: "/w".into() });
    let no_bruh = VaultForm {
        scope: FormScope::Bruh,
        ..VaultForm {
            name: "N".into(),
            kind: FormKind::Value,
            value: "v".into(),
            ..Default::default()
        }
    };
    assert_eq!(form_create(&no_bruh).err(), Some(CHOOSE_BRUH));
    let empty = VaultForm {
        name: "N".into(),
        kind: FormKind::Value,
        ..Default::default()
    };
    assert_eq!(form_create(&empty).err(), Some(ENTER_VALUE));

    let stored = entry(CredentialScope::Global, VaultKind::Value);
    let mut edit = form_for(&stored);
    assert_eq!(
        (edit.kind, edit.scope, edit.name.as_str()),
        (FormKind::Value, FormScope::Global, "Deploy")
    );
    let update = form_update(&edit, &stored).unwrap();
    assert!(matches!(
        update.secret,
        VaultSecretInput::Value { value: None }
    ));
    edit.kind = FormKind::OnePassword;
    edit.reference = "op://P/A/b".into();
    assert_eq!(form_update(&edit, &stored).err(), Some(KIND_FIXED));
}

#[test]
fn login_edits_keep_values_and_the_origin() {
    let stored = entry(
        CredentialScope::Global,
        VaultKind::Login(LoginMeta {
            url: "https://shop.test/in".into(),
            fields: LoginFields::Saved {
                username: "me".into(),
                totp: true,
            },
        }),
    );
    let mut edit = form_for(&stored);
    assert_eq!(
        (
            edit.kind,
            edit.source,
            edit.url.as_str(),
            edit.username.as_str()
        ),
        (
            FormKind::Login,
            FormSource::Saved,
            "https://shop.test/in",
            "me"
        )
    );
    assert!(edit.password.is_empty() && edit.totp.is_empty() && !edit.remove_totp);
    let update = form_update(&edit, &stored).unwrap();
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
    edit.remove_totp = true;
    let update = form_update(&edit, &stored).unwrap();
    assert!(matches!(
        update.secret,
        VaultSecretInput::Login {
            fields: LoginInput::Saved {
                totp: TotpInput::Remove,
                ..
            },
            ..
        }
    ));
    edit.remove_totp = false;
    edit.totp = " GEZDGNBVGY3TQOJQ ".into();
    let update = form_update(&edit, &stored).unwrap();
    assert!(matches!(
        update.secret,
        VaultSecretInput::Login {
            fields: LoginInput::Saved {
                totp: TotpInput::Set { .. },
                ..
            },
            ..
        }
    ));
    // Ruling F3: the sign-in page is fixed on an edit. Whatever the form
    // holds, the body carries the stored page, so no update moves where
    // the password is filled; the store still refuses one that does.
    edit.url = "https://other.test/in".into();
    let update = form_update(&edit, &stored).unwrap();
    assert!(matches!(
        &update.secret,
        VaultSecretInput::Login { url, .. } if url == "https://shop.test/in"
    ));
    let moved = VaultUpdate {
        secret: VaultSecretInput::Login {
            url: "https://other.test/in".into(),
            fields: LoginInput::Saved {
                username: "me".into(),
                password: None,
                totp: TotpInput::Keep,
            },
        },
    };
    assert_eq!(moved.validate(&stored.kind).err(), Some(ORIGIN_FIXED));

    let referenced = entry(
        CredentialScope::Global,
        VaultKind::Login(LoginMeta {
            url: "https://shop.test/in".into(),
            fields: LoginFields::OnePassword {
                username: "op://P/S/username".into(),
                password: "op://P/S/password".into(),
                totp: Some("op://P/S/otp?attribute=otp".into()),
            },
        }),
    );
    let edit = form_for(&referenced);
    assert_eq!(
        (
            edit.source,
            edit.username_ref.as_str(),
            edit.password_ref.as_str(),
            edit.totp_ref.as_str()
        ),
        (
            FormSource::OnePassword,
            "op://P/S/username",
            "op://P/S/password",
            "op://P/S/otp?attribute=otp"
        )
    );
    assert!(form_update(&edit, &referenced).is_ok());
    let reference = entry(
        CredentialScope::Bruh {
            agent_id: "a".into(),
        },
        VaultKind::OnePassword {
            reference: "op://P/A/b".into(),
        },
    );
    let edit = form_for(&reference);
    assert_eq!(
        (
            edit.kind,
            edit.scope,
            edit.bruh.as_str(),
            edit.reference.as_str()
        ),
        (FormKind::OnePassword, FormScope::Bruh, "a", "op://P/A/b")
    );
}

#[test]
fn the_form_shows_the_fields_its_kind_needs() {
    use FormField::*;
    assert_eq!(
        form_fields(FormKind::Login, FormSource::Saved),
        [Kind, Name, UsedBy, SignIn, StoredIn, Username, Password, Totp]
    );
    assert_eq!(
        form_fields(FormKind::Login, FormSource::OnePassword),
        [
            Kind,
            Name,
            UsedBy,
            SignIn,
            StoredIn,
            UsernameRef,
            PasswordRef,
            TotpRef
        ]
    );
    for source in [FormSource::Saved, FormSource::OnePassword] {
        assert_eq!(
            form_fields(FormKind::Value, source),
            [Kind, Name, UsedBy, Value]
        );
        assert_eq!(
            form_fields(FormKind::OnePassword, source),
            [Kind, Name, UsedBy, Reference]
        );
    }
    // Every field the form can draw is in page order in ALL.
    for (kind, source) in [
        (FormKind::Login, FormSource::Saved),
        (FormKind::Login, FormSource::OnePassword),
        (FormKind::Value, FormSource::Saved),
        (FormKind::OnePassword, FormSource::Saved),
    ] {
        let order: Vec<_> = FormField::ALL
            .into_iter()
            .filter(|field| form_fields(kind, source).contains(field))
            .collect();
        assert_eq!(order, form_fields(kind, source));
    }
}

#[test]
fn edits_fix_the_name_kind_scope_and_sign_in_page() {
    let fixed: Vec<_> = form_fields(FormKind::Login, FormSource::Saved)
        .into_iter()
        .filter(|field| field.fixed_on_edit())
        .collect();
    assert_eq!(
        fixed,
        [
            FormField::Kind,
            FormField::Name,
            FormField::UsedBy,
            FormField::SignIn
        ]
    );
    let values: Vec<_> = FormField::ALL
        .into_iter()
        .filter(|field| field.holds_value())
        .collect();
    assert_eq!(
        values,
        [FormField::Password, FormField::Totp, FormField::Value]
    );
    assert!(!values.iter().any(|field| field.fixed_on_edit()));
    assert_eq!(
        fixed_hint_after(&form_fields(FormKind::Login, FormSource::OnePassword)),
        Some(FormField::SignIn)
    );
    assert_eq!(
        fixed_hint_after(&form_fields(FormKind::Value, FormSource::Saved)),
        Some(FormField::UsedBy)
    );
}

#[test]
fn fields_rows_and_bruhs_read_plainly() {
    assert_eq!(
        FormField::ALL.map(FormField::label),
        [
            FIELD_KIND,
            FIELD_NAME,
            FIELD_USED_BY,
            FIELD_SIGN_IN,
            FIELD_STORED_IN,
            FIELD_USERNAME,
            FIELD_PASSWORD,
            FIELD_TOTP,
            FIELD_USERNAME_REF,
            FIELD_PASSWORD_REF,
            FIELD_TOTP_REF,
            FIELD_VALUE,
            FIELD_REFERENCE
        ]
    );
    assert_eq!(row_label("Shop"), "Vault entry: Shop");
    assert_eq!(row_label("a\u{202e}b"), "Vault entry: a\\u{202e}b");
    let bruh = VaultBruh {
        agent_id: "a".into(),
        name: "Ash\u{202e}".into(),
    };
    assert_eq!(bruh_choice_label(&bruh), "Ash\\u{202e}");
}

#[test]
fn select_options_round_trip_and_unknown_keys_fall_back() {
    for (choice, key, label) in KIND_OPTIONS {
        assert_eq!(
            option_for(&KIND_OPTIONS, option_key(&KIND_OPTIONS, choice)),
            choice
        );
        assert!(!key.is_empty());
        assert_eq!(label, kind_label(choice));
    }
    for (choice, ..) in SCOPE_OPTIONS {
        assert_eq!(
            option_for(&SCOPE_OPTIONS, option_key(&SCOPE_OPTIONS, choice)),
            choice
        );
    }
    assert_eq!(option_for(&SCOPE_OPTIONS, "bruh"), FormScope::Bruh);
    assert_eq!(option_for(&SOURCE_OPTIONS, "nope"), FormSource::Saved);
    assert_eq!(
        SOURCE_OPTIONS.map(|(_, _, label)| label),
        [
            SOURCE_SAVED,
            SOURCE_ONE_PASSWORD,
            super::super::KIND_BITWARDEN
        ]
    );
}

#[test]
fn buttons_say_why_they_wait() {
    assert_eq!(wait_reason(VaultBusy::Changing, true), Some(LOADING));
    assert_eq!(
        wait_reason(VaultBusy::Changing, false),
        Some(WAIT_FOR_CHANGE)
    );
    assert_eq!(
        wait_reason(VaultBusy::Checking, false),
        Some(WAIT_FOR_CHECK)
    );
    assert_eq!(wait_reason(VaultBusy::Idle, true), None);
    assert_eq!(wait_reason(VaultBusy::Idle, false), None);
}

#[test]
fn kinds_have_their_labels() {
    assert_eq!(
        [FormKind::Login, FormKind::Value, FormKind::OnePassword].map(kind_label),
        ["Login", "Key", "1Password"]
    );
}

#[test]
fn forms_and_rows_never_carry_values() {
    assert_no_debug_or_clone!(VaultForm);
    let (password, setup_word) = (canary(), canary());
    let form = VaultForm {
        name: "Shop".into(),
        kind: FormKind::Login,
        url: "https://shop.test/in".into(),
        username: "me".into(),
        password: password.clone(),
        totp: format!("GEZDGNBVGY3TQOJQ{setup_word}"),
        ..Default::default()
    };
    let error = form_create(&form).err().unwrap();
    assert!(!error.contains(&setup_word) && !error.contains(&password));
    let mut form = form;
    form.totp = "GEZDGNBVGY3TQOJQ".into();
    let create = form_create(&form).unwrap();
    let stored = VaultEntry {
        id: "v1-c".into(),
        name: create.name.clone(),
        scope: create.scope.clone(),
        kind: create.secret.kind_meta().unwrap(),
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let row = vault_row(&stored, &[]);
    let text = format!("{row:?}{stored:?}");
    assert!(!text.contains(&password), "{text}");
    let edit = form_for(&stored);
    assert!(edit.password.is_empty() && edit.totp.is_empty() && edit.value.is_empty());
}
