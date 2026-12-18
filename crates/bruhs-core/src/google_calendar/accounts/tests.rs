use super::*;

#[test]
fn slots_name_their_keychain_accounts_and_directories() {
    let root = Path::new("/state");
    assert_eq!(AccountSlot::Legacy.keychain_account(), "google-calendar");
    assert_eq!(AccountSlot::Legacy.dir(root), root);
    let slot = AccountSlot::for_subject("1234567890");
    let AccountSlot::Account(key) = &slot else {
        panic!("{slot:?}");
    };
    assert_eq!(key.len(), 16);
    assert_eq!(slot.keychain_account(), format!("google-calendar:{key}"));
    assert_eq!(slot.dir(root), root.join("accounts").join(key));
    assert_eq!(AccountSlot::from_id(slot.id()), Some(slot.clone()));
    assert_eq!(AccountSlot::from_id("default"), Some(AccountSlot::Legacy));
    assert_eq!(AccountSlot::from_id("../x"), None);
    assert_eq!(AccountSlot::from_id("0123456789ABCDEF"), None);
}

#[test]
fn keychain_accounts_are_recognized() {
    assert!(AccountSlot::is_keychain_account("google-calendar"));
    assert!(AccountSlot::is_keychain_account(
        "google-calendar:0123456789abcdef"
    ));
    assert!(!AccountSlot::is_keychain_account("google-calendar:"));
    assert!(!AccountSlot::is_keychain_account("google-calendar:xyz"));
    assert!(!AccountSlot::is_keychain_account("google-calendarx"));
    assert!(!AccountSlot::is_keychain_account("gmail"));
}

#[test]
fn the_registry_names_its_keychain_accounts() {
    let tmp = bruhs_os::temp::tempdir().unwrap();
    assert!(registry_keychain_accounts(tmp.path()).unwrap().is_empty());
    std::fs::write(
        tmp.path().join(ACCOUNTS_FILENAME),
        r#"[{"key":"0123456789abcdef","subject":"s","email":null},{"key":"bad","subject":"t"}]"#,
    )
    .unwrap();
    assert_eq!(
        registry_keychain_accounts(tmp.path()).unwrap(),
        vec!["google-calendar:0123456789abcdef".to_owned()]
    );
    std::fs::write(tmp.path().join(ACCOUNTS_FILENAME), b"nope").unwrap();
    assert!(registry_keychain_accounts(tmp.path()).is_err());
}
