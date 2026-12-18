use super::{entry_kind, never_opened};

#[test]
fn memories_secrets_and_credentials_json_are_never_opened() {
    for name in [
        "memories/secrets.json",
        "memories/credentials.json",
        "memories/SECRETS.JSON",
        "memories\\credentials.json",
    ] {
        assert_eq!(entry_kind(name), None, "must never open {name}");
    }
    assert!(never_opened("secrets.json"));
    assert!(never_opened("credentials.yaml"));
}
