use super::*;
use bruhs_models::connections::ServiceProvider;
use proptest::prelude::*;

#[test]
fn seal_and_unseal_reject_duplicate_items_and_backup_service() {
    let key = [0x42u8; 32];
    let random = [0x11u8; 23];

    let dup = vec![
        KeychainItem {
            service: CALENDAR_SERVICE.into(),
            account: CALENDAR_ACCOUNT.into(),
            value: Zeroizing::new("secret-a".into()),
        },
        KeychainItem {
            service: CALENDAR_SERVICE.into(),
            account: CALENDAR_ACCOUNT.into(),
            value: Zeroizing::new("secret-b".into()),
        },
    ];
    assert!(seal_items(&dup, random, &key).is_err());

    // Even if a hostile blob contains duplicates encrypted under the right key,
    // `unseal_items` must refuse it.
    let hostile_json = format!(
        r#"{{"items":[{{"service":"{CALENDAR_SERVICE}","account":"{CALENDAR_ACCOUNT}","value":"YWE="}},{{"service":"{CALENDAR_SERVICE}","account":"{CALENDAR_ACCOUNT}","value":"YmI="}}]}}"#
    );
    let hostile_blob = bruhs_backup::seal(hostile_json.as_bytes(), &Key::from_bytes(key), random);
    assert!(unseal_items(&hostile_blob, &key).is_err());

    let seal_key_item = vec![KeychainItem {
        service: BACKUP_SERVICE.into(),
        account: "staged:0123456789abcdef0123456789abcdef".into(),
        value: Zeroizing::new("raw-key".into()),
    }];
    assert!(seal_items(&seal_key_item, random, &key).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 64,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn prop_seal_items_roundtrips_and_rejects_tampering(
        values in prop::collection::vec(".{0,128}", 0..=4),
        key in prop::array::uniform32(any::<u8>()),
        random in prop::array::uniform23(any::<u8>()),
        flip_seed in any::<usize>(),
        flip_bit in 0u8..8u8,
    ) {
        let accounts: Vec<(&str, &str)> = std::iter::once((CALENDAR_SERVICE, CALENDAR_ACCOUNT))
            .chain(
                ServiceProvider::ALL
                    .iter()
                    .map(|p| (CONNECTIONS_SERVICE, p.id())),
            )
            .collect();
        let items: Vec<KeychainItem> = values
            .iter()
            .zip(accounts.iter())
            .map(|(val, (service, account))| KeychainItem {
                service: (*service).into(),
                account: (*account).into(),
                value: Zeroizing::new(val.clone()),
            })
            .collect();

        let sealed = seal_items(&items, random, &key).expect("seal valid items");
        let opened = unseal_items(&sealed, &key).expect("unseal valid items");
        prop_assert_eq!(opened.len(), items.len());
        for (got, want) in opened.iter().zip(items.iter()) {
            prop_assert_eq!(&got.service, &want.service);
            prop_assert_eq!(&got.account, &want.account);
            prop_assert_eq!(got.value.as_str(), want.value.as_str());
        }

        let mut tampered = sealed;
        let idx = flip_seed % tampered.len();
        tampered[idx] ^= 1u8 << flip_bit;
        prop_assert!(unseal_items(&tampered, &key).is_err());
    }
}
