use super::*;
use objc2_app_kit::{NSButton, NSControlStateValueOff, NSControlStateValueOn, NSWindow};
use objc2_foundation::{NSIndexSet, NSString};

pub(super) fn orchard_vault() -> bruhs_models::vault::VaultListing {
    use bruhs_models::vault::{CredentialScope, VaultEntry, VaultKind, VaultListing};
    let entry = |id: &str, name: &str, scope| VaultEntry {
        id: id.to_owned(),
        name: name.to_owned(),
        scope,
        kind: VaultKind::Value,
        state: bruhs_models::secrets::SavedCredentialState::Saved,
        attention: None,
    };
    VaultListing {
        entries: vec![
            entry("v1-deploy", "Deploy", CredentialScope::Global),
            entry(
                "v1-own",
                "Orchard",
                CredentialScope::Bruh {
                    agent_id: "ada".into(),
                },
            ),
            entry(
                "v1-other",
                "Hidden",
                CredentialScope::Bruh {
                    agent_id: "sol".into(),
                },
            ),
        ],
        ..Default::default()
    }
}

pub(super) fn review(window: &NSWindow, directory: &Path, list: &NSTableView) {
    assert_eq!(list.numberOfRows(), 2);
    let scroll = list.enclosingScrollView().expect("Vault scroller");
    scroll.scrollRectToVisible(scroll.bounds());
    let owned = list
        .viewAtColumn_row_makeIfNecessary(0, 0, true)
        .expect("own row");
    let cells = owned.subviews().to_vec();
    assert!(cells.iter().chain(std::iter::once(&owned)).any(|v| {
        let label = v.accessibilityLabel().map(|label| label.to_string());
        let value = v.accessibilityValue().and_then(|value| {
            let object: &objc2::runtime::AnyObject = &value;
            object.downcast_ref::<NSString>().map(|s| s.to_string())
        });
        [label, value]
            .into_iter()
            .flatten()
            .any(|s| s.contains("Orchard"))
    }));
    let button = || {
        list.viewAtColumn_row_makeIfNecessary(0, 1, true)
            .expect("shared row")
            .subviews()
            .iter()
            .find_map(|v| v.downcast::<NSButton>().ok())
            .expect("shared switch")
    };
    assert!(button()
        .accessibilityLabel()
        .expect("Vault control label")
        .to_string()
        .contains("Deploy"));
    assert_eq!(button().state(), NSControlStateValueOff);
    assert!(window.makeFirstResponder(Some(list)));
    list.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(1), false);
    enter(window);
    assert_eq!(list.selectedRow(), 1);
    assert_eq!(button().state(), NSControlStateValueOn);
    assert!(window.firstResponder().as_deref() == Some(list));
    capture(window, directory, "settings-vault");
}
fn orchard_apps(
    state: &bruhs_models::reactive::ReactiveSnapshot,
) -> bruhs_models::apps::AppsListing {
    use bruhs_models::{
        apps::{AppAccount, AppMailbox, AppsBruh, AppsListing},
        connections::ServiceProvider,
        secrets::SavedCredentialState,
        vault::CredentialScope,
    };
    let account = |id: &str, app: &str, name: &str, scope| AppAccount {
        id: id.into(),
        app: app.to_owned(),
        name: name.into(),
        account: "Garden team".into(),
        scope,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let own = |name: &str| CredentialScope::Bruh {
        agent_id: name.into(),
    };
    AppsListing {
        accounts: vec![
            account("v1-figma", "figma", "Figma", CredentialScope::Global),
            account("v1-own", "github", "GitHub", own("ada")),
            account("v1-other", "github", "Hidden", own("sol")),
        ],
        mailboxes: vec![AppMailbox {
            mailbox_id: "mailbox-v1-gmail".into(),
            account: "garden@example.test".into(),
            provider: ServiceProvider::Gmail,
        }],
        bruhs: state
            .bruhs
            .iter()
            .map(|b| AppsBruh {
                agent_id: b.agent_id.clone(),
                name: b.name.clone(),
                apps: b.apps.clone(),
                mail: b.mail.clone(),
                unavailable: None,
                look: b.look.clone(),
            })
            .collect(),
        protocol: state.protocol,
    }
}

pub(super) fn plugins(
    host: &Host,
    change: Option<(&str, &bruhs_models::crew::AppGrant, bool)>,
) -> bruhs_models::apps::AppsListing {
    let mut state = host.saved.lock().expect("fixture state");
    if let Some((id, grant, on)) = change {
        assert_eq!(id, "ada");
        assert!(on);
        let bruhs_models::crew::AppGrant::Token { entry_id } = grant else {
            panic!("expected token")
        };
        assert_eq!(entry_id, "v1-figma");
        assert!(state.bruhs[0].apps.is_empty());
        state.bruhs[0].apps.push(entry_id.clone());
    }
    let snapshot = state.clone();
    drop(state);
    orchard_apps(&snapshot)
}

fn plugin_switch(list: &NSTableView, i: isize) -> objc2::rc::Retained<NSButton> {
    list.viewAtColumn_row_makeIfNecessary(0, i, true)
        .expect("plugin row")
        .subviews()
        .iter()
        .find_map(|v| v.downcast::<NSButton>().ok())
        .expect("plugin switch")
}

pub(super) fn toggle_plugin(window: &NSWindow, directory: &Path, list: &NSTableView) {
    assert_eq!(list.numberOfRows(), 3);
    let scroll = list.enclosingScrollView().expect("plugin scroller");
    scroll.scrollRectToVisible(scroll.bounds());
    for (i, needle) in [(1, "Figma"), (2, "garden@example.test")] {
        let button = plugin_switch(list, i);
        assert!(button
            .accessibilityLabel()
            .expect("account label")
            .to_string()
            .contains(needle));
        assert_eq!(button.state(), NSControlStateValueOff);
    }
    assert!(window.makeFirstResponder(Some(list)));
    list.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(1), false);
    capture(window, directory, "settings-plugins");
    send_key(window, " ", 49, Mod::empty());
}

pub(super) fn assert_plugin(window: &NSWindow, directory: &Path, host: &Host) {
    let list = control(window, "crew-plugins")
        .downcast::<NSTableView>()
        .expect("plugins");
    assert_eq!(list.selectedRow(), 1);
    assert_eq!(plugin_switch(&list, 1).state(), NSControlStateValueOn);
    assert_eq!(plugin_switch(&list, 2).state(), NSControlStateValueOff);
    assert!(window.firstResponder().as_deref() == Some(&*list));
    let state = host.snapshot().expect("saved state");
    assert_eq!(state.bruhs[0].apps, ["v1-figma"]);
    assert!(state.bruhs[0].vault.is_empty());
    assert!(state.bruhs[0].effort.is_none());
    capture(window, directory, "settings-plugins-saved");
}

pub(super) fn compact(window: &NSWindow, directory: &Path) {
    for (key, name) in [
        ("crew-vault", "settings-vault-narrow"),
        ("crew-plugins", "settings-plugins-narrow"),
    ] {
        let list = control(window, key)
            .downcast::<NSTableView>()
            .expect("permission list");
        let scroll = list.enclosingScrollView().expect("permission scroller");
        scroll.scrollRectToVisible(scroll.bounds());
        assert!(scroll.visibleRect().size.height >= scroll.bounds().size.height - 1.);
        assert_eq!(plugin_switch(&list, 1).state(), NSControlStateValueOn);
        capture(window, directory, name);
    }
}
