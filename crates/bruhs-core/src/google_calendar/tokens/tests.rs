use super::*;

#[test]
fn is_expiring_soon_within_buffer() {
    let t = TokenSet {
        access_token: "x".into(),
        refresh_token: "r".into(),
        expires_at_ms: 100_000,
        email: None,
        obtained_at_ms: 0,
        subject: None,
    };
    // 100s - 40s = 60s left → at the buffer boundary, should refresh
    assert!(t.is_expiring_soon(40_000));
    // 100s - 1s = 99s left → still fresh
    assert!(!t.is_expiring_soon(1_000));
}

fn sample() -> TokenSet {
    TokenSet {
        access_token: "at".into(),
        refresh_token: "rt".into(),
        expires_at_ms: 1_700_000_000_000,
        email: Some("a@b.c".into()),
        obtained_at_ms: 1_699_999_000_000,
        subject: None,
    }
}

#[tokio::test]
async fn in_memory_store_round_trips_across_clones() {
    let store = TokenStore::in_memory();
    assert!(matches!(store.get().await, Err(TokenError::NotFound)));
    store.put(&sample()).await.unwrap();
    let other = store.clone();
    let back = other.get().await.unwrap();
    assert_eq!(back.refresh_token, "rt");
    other.delete().await.unwrap();
    assert!(matches!(store.get().await, Err(TokenError::NotFound)));
    // Deleting again is not an error.
    store.delete().await.unwrap();
}

#[tokio::test]
async fn separate_in_memory_stores_are_isolated() {
    let a = TokenStore::in_memory();
    let b = TokenStore::in_memory();
    a.put(&sample()).await.unwrap();
    assert!(matches!(b.get().await, Err(TokenError::NotFound)));
}

#[tokio::test]
async fn each_account_has_its_own_entry() {
    let legacy = TokenStore::in_memory();
    let other = legacy.for_slot(&AccountSlot::Account("0123456789abcdef".into()));
    legacy.put(&sample()).await.unwrap();
    assert!(matches!(other.get().await, Err(TokenError::NotFound)));
    other.put(&sample()).await.unwrap();
    other.delete().await.unwrap();
    assert!(
        legacy.get().await.is_ok(),
        "deleting one account keeps the other"
    );
    // The same slot from another clone reaches the same entry.
    let again = legacy.clone().for_slot(&AccountSlot::Legacy);
    assert!(again.get().await.is_ok());
}

/// Tokens saved before several accounts could connect have no subject.
#[test]
fn old_tokens_read_without_a_subject() {
    let old = r#"{"access_token":"a","refresh_token":"r","expires_at_ms":1,"email":"a@b.c","obtained_at_ms":0}"#;
    let t: TokenSet = serde_json::from_str(old).unwrap();
    assert_eq!(t.subject, None);
}

#[test]
fn tokenset_serde_roundtrip() {
    let t = TokenSet {
        access_token: "at".into(),
        refresh_token: "rt".into(),
        expires_at_ms: 1_700_000_000_000,
        email: Some("a@b.c".into()),
        obtained_at_ms: 1_699_999_000_000,
        subject: None,
    };
    let json = serde_json::to_string(&t).unwrap();
    let back: TokenSet = serde_json::from_str(&json).unwrap();
    assert_eq!(t.access_token, back.access_token);
    assert_eq!(t.refresh_token, back.refresh_token);
    assert_eq!(t.expires_at_ms, back.expires_at_ms);
    assert_eq!(t.email, back.email);
}
