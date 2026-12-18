use super::*;
use crate::secrets::SavedCredentialState;
use crate::vault::{LoginFields, LoginMeta, VaultKind};

fn listed(id: &str, name: &str, scope: CredentialScope, kind: VaultKind) -> VaultEntry {
    VaultEntry {
        id: id.into(),
        name: name.into(),
        scope,
        kind,
        state: SavedCredentialState::Saved,
        attention: None,
    }
}

fn login() -> VaultKind {
    VaultKind::Login(LoginMeta {
        url: "https://github.com/login".into(),
        fields: LoginFields::Saved {
            username: "me".into(),
            totp: false,
        },
    })
}

fn owned_by(agent_id: &str) -> CredentialScope {
    CredentialScope::Bruh {
        agent_id: agent_id.into(),
    }
}

/// The rows both apps draw in a bruh's Settings (V Task 15 minor).
#[test]
fn grant_rows_list_own_entries_then_shared_switches() {
    let listing = VaultListing {
        entries: vec![
            listed("v1-g", "GitHub", CredentialScope::Global, login()),
            listed("v1-s", "Shop", owned_by("a"), login()),
            listed("v1-k", "Deploy", CredentialScope::Global, VaultKind::Value),
            listed("v1-o", "Other", owned_by("b"), VaultKind::Value),
            listed(
                "v1-p",
                "Project",
                CredentialScope::Project {
                    path: "/work".into(),
                },
                VaultKind::Value,
            ),
        ],
        ..VaultListing::default()
    };
    // Shared entries come in `vault_choices`' order, by name.
    assert_eq!(
        vault_grant_rows(&listing, "a", &["v1-g".into()]),
        vec![
            VaultGrantRow::Own {
                id: "v1-s".into(),
                line: "Shop: its own".into(),
            },
            VaultGrantRow::Shared {
                id: "v1-k".into(),
                label: "Deploy, Key".into(),
                on: false,
            },
            VaultGrantRow::Shared {
                id: "v1-g".into(),
                label: "GitHub, Login".into(),
                on: true,
            },
        ]
    );
    // Names show escaped, as on the Vault page.
    let odd = VaultListing {
        entries: vec![listed(
            "v1-x",
            "Ops\u{202e}",
            CredentialScope::Global,
            VaultKind::OnePassword {
                reference: "op://Ops/Item/field".into(),
            },
        )],
        ..VaultListing::default()
    };
    assert_eq!(
        vault_grant_rows(&odd, "a", &[]),
        vec![VaultGrantRow::Shared {
            id: "v1-x".into(),
            label: "Ops\\u{202e}, 1Password".into(),
            on: false,
        }]
    );
}

/// An app token is granted on the Apps page and an entry from a newer
/// Bruhs isn't understood here: neither is a Vault grant row.
#[test]
fn app_tokens_and_other_kinds_are_never_vault_grants() {
    let app = VaultKind::AppToken(crate::vault::AppTokenMeta {
        app: "github".into(),
        account: "me".into(),
        params: std::collections::BTreeMap::new(),
    });
    let listing = VaultListing {
        entries: vec![
            listed("v1-g", "GitHub", CredentialScope::Global, app.clone()),
            listed("v1-a", "Mine", owned_by("a"), app),
            listed("v1-x", "Newer", CredentialScope::Global, VaultKind::Other),
            listed("v1-y", "Newer own", owned_by("a"), VaultKind::Other),
        ],
        ..VaultListing::default()
    };
    let grants = ["v1-g".to_string(), "v1-x".to_string()];
    assert!(vault_grant_rows(&listing, "a", &grants).is_empty());
    assert!(listing
        .entries
        .iter()
        .all(|entry| !usable_by(entry, "a", &grants)));
}

#[test]
fn a_grant_toggle_keeps_the_stored_order() {
    let mut grants = vec!["v1-k".to_string()];
    toggle_vault_grant(&mut grants, "v1-g", true);
    assert_eq!(grants, ["v1-g", "v1-k"]);
    toggle_vault_grant(&mut grants, "v1-g", true);
    assert_eq!(grants, ["v1-g", "v1-k"]);
    toggle_vault_grant(&mut grants, "v1-g", false);
    assert_eq!(grants, ["v1-k"]);
}

#[test]
fn a_bruh_uses_its_own_entries_and_granted_shared_ones() {
    let entry = |id: &str, scope| VaultEntry {
        id: id.into(),
        name: id.into(),
        scope,
        kind: VaultKind::Value,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let own = entry(
        "v1-own",
        CredentialScope::Bruh {
            agent_id: "a".into(),
        },
    );
    let shared = entry("v1-g", CredentialScope::Global);
    let other = entry(
        "v1-b",
        CredentialScope::Bruh {
            agent_id: "b".into(),
        },
    );
    let project = entry("v1-p", CredentialScope::Project { path: "/p".into() });
    assert!(usable_by(&own, "a", &[]));
    assert!(!usable_by(&shared, "a", &[]) && usable_by(&shared, "a", &["v1-g".into()]));
    assert!(
        !usable_by(&other, "a", &["v1-b".into()]) && !usable_by(&project, "a", &["v1-p".into()])
    );
    let choices = vault_choices(&[shared.clone(), own.clone(), other, project], "a");
    assert_eq!((choices.own, choices.shared), (vec![own], vec![shared]));
}

#[test]
fn choices_are_sorted_by_name() {
    let entry = |id: &str, name: &str| VaultEntry {
        id: id.into(),
        name: name.into(),
        scope: CredentialScope::Global,
        kind: VaultKind::Value,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let choices = vault_choices(
        &[
            entry("v1-1", "beta"),
            entry("v1-2", "Alpha"),
            entry("v1-3", "gamma"),
        ],
        "a",
    );
    let names: Vec<_> = choices.shared.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "beta", "gamma"]);
    assert!(choices.own.is_empty());
}

#[test]
fn grants_are_bounded_and_follow_the_store_until_edited() {
    assert_eq!(
        normalize_grants(vec!["b".into(), "a".into(), "b".into()]),
        Ok(vec!["a".into(), "b".into()])
    );
    assert_eq!(
        normalize_grants((0..65).map(|i| format!("v{i}")).collect()),
        Err("Grant at most 64 vault entries.")
    );
    assert_eq!(
        normalize_grants(vec!["../x".into()]),
        Err("That isn't a vault entry.")
    );
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    assert_eq!(
        vault_grants_follow(&s(&["a"]), &s(&["a"]), &s(&["a", "b"]), false),
        Some(s(&["a", "b"]))
    );
    assert_eq!(
        vault_grants_follow(&s(&[]), &s(&["a"]), &s(&["a", "b"]), false),
        None
    );
    // Picked in another order: still the same grants.
    assert_eq!(
        vault_grants_follow(&s(&["b", "a"]), &s(&[]), &s(&["a", "b"]), false),
        Some(s(&["a", "b"]))
    );
    // A section that is off snaps back to the stored grants, so Save
    // never sends a pick made before it went off.
    assert_eq!(
        vault_grants_follow(&s(&["c"]), &s(&["a"]), &s(&["a", "b"]), true),
        Some(s(&["a", "b"]))
    );
}

#[test]
fn grant_ids_are_entry_ids() {
    let legacy = "0123456789abcdef".repeat(4);
    let fresh = format!("v1-{}", "f".repeat(32));
    assert_eq!(
        normalize_grants(vec![legacy.clone(), fresh.clone()]),
        Ok(vec![legacy, fresh])
    );
    for bad in ["", "a b", "a/b", "é", &"x".repeat(81)] {
        assert_eq!(
            normalize_grants(vec![bad.to_string()]),
            Err(NOT_AN_ENTRY),
            "{bad:?}"
        );
    }
    assert!(normalize_grants(vec!["x".repeat(80)]).is_ok());
    // 64 distinct grants, repeated, still fit.
    let many: Vec<String> = (0..64).map(|i| format!("v{i}")).collect();
    let twice = many.iter().chain(&many).cloned().collect();
    assert_eq!(normalize_grants(twice).map(|set| set.len()), Ok(64));
}

#[test]
fn a_choice_reads_as_its_name_and_kind() {
    let entry = |name: &str, kind| VaultEntry {
        id: "v1-x".into(),
        name: name.into(),
        scope: CredentialScope::Global,
        kind,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let login = VaultKind::Login(crate::vault::LoginMeta {
        url: "https://github.com/login".into(),
        fields: crate::vault::LoginFields::Saved {
            username: "me".into(),
            totp: false,
        },
    });
    assert_eq!(vault_choice_label(&entry("GitHub", login)), "GitHub, Login");
    assert_eq!(
        vault_choice_label(&entry("Deploy", VaultKind::Value)),
        "Deploy, Key"
    );
    // Names show escaped, as on the Vault page.
    let reference = VaultKind::OnePassword {
        reference: "op://Ops/Item/field".into(),
    };
    assert_eq!(
        vault_choice_label(&entry("Ops\u{202e}", reference)),
        "Ops\\u{202e}, 1Password"
    );
}

#[test]
fn only_claude_bruhs_at_ask_or_full_use_the_vault() {
    use crate::agent::AgentProvider;
    use crate::crew::AccessLevel;
    for level in [AccessLevel::Ask, AccessLevel::Full] {
        assert_eq!(vault_unavailable(level, AgentProvider::Claude), None);
    }
    assert_eq!(
        vault_unavailable(AccessLevel::ReadOnly, AgentProvider::Claude),
        Some(VAULT_NEEDS_ASK_OR_FULL)
    );
    // The model comes first, since a level change can't fix it.
    for level in [AccessLevel::ReadOnly, AccessLevel::Ask, AccessLevel::Full] {
        assert_eq!(
            vault_unavailable(level, AgentProvider::Codex),
            Some(VAULT_NEEDS_CLAUDE)
        );
    }
}

#[test]
fn vault_copy_reads_plainly() {
    assert_eq!(vault_own_line("Deploy key"), "Deploy key: its own");
    for copy in [
        VAULT_GRANTS_LABEL,
        VAULT_GRANTS_HINT,
        VAULT_GRANTS_NONE,
        VAULT_NEEDS_CLAUDE,
        VAULT_NEEDS_ASK_OR_FULL,
    ] {
        assert!(
            !copy.contains(['–', '—', '•', '·']) && !copy.contains(" - "),
            "{copy}"
        );
    }
}
