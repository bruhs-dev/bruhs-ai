// The rows and the toggle are `bruhs_models::crew`'s, tested there.
use super::grant_selector;

#[test]
fn vault_grant_switches_keep_one_selector_each() {
    assert_eq!(grant_selector("v1-k"), "desktop-bruh-vault-grant-v1-k");
    assert!(std::ptr::eq(grant_selector("v1-k"), grant_selector("v1-k")));
}
