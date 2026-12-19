use super::{grant_selector, row_key, switches_off, Load};
use bruhs_models::apps::AppsListing;
use bruhs_models::crew::{AppGrantRow, ServiceNotice, APPS_PROTOCOL, VAULT_PROTOCOL};

#[test]
fn app_grant_switches_keep_one_selector_each() {
    assert_eq!(grant_selector("v1-n"), "desktop-bruh-app-grant-v1-n");
    assert!(std::ptr::eq(grant_selector("v1-n"), grant_selector("v1-n")));
    let account = AppGrantRow::Account {
        id: "x".into(),
        label: String::new(),
        on: false,
    };
    let mailbox = AppGrantRow::Mailbox {
        id: "x".into(),
        label: String::new(),
        on: false,
    };
    assert_ne!(row_key(&account), row_key(&mailbox));
}

/// D10, ruling F19: an older service turns every switch off with its
/// reason, from the crew snapshot or the listing's own protocol.
#[test]
fn app_grants_go_off_on_an_older_service() {
    let ready = |protocol| {
        Load::Ready(AppsListing {
            protocol,
            ..AppsListing::default()
        })
    };
    assert_eq!(switches_off(None, &ready(APPS_PROTOCOL)), None);
    assert_eq!(
        switches_off(None, &ready(VAULT_PROTOCOL)),
        Some(ServiceNotice::ServingOld.message())
    );
    assert_eq!(
        switches_off(Some("older"), &ready(APPS_PROTOCOL)),
        Some("older")
    );
    assert_eq!(switches_off(None, &Load::ServingOld), None);
}
