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
