use super::*;

/// Run in release too (`cargo test --release -p bruhs-core --lib --
/// secret_store_choice`): a release build refuses every choice.
#[test]
fn secret_store_choices() {
    let debug = |choice: SecretChoice| {
        if cfg!(debug_assertions) {
            choice
        } else {
            SecretChoice::Os
        }
    };
    assert_eq!(secret_store_choice(None), SecretChoice::Os);
    assert_eq!(
        secret_store_choice(Some("memory")),
        debug(SecretChoice::Memory)
    );
    assert_eq!(
        secret_store_choice(Some("file:/x")),
        debug(SecretChoice::File("/x".into()))
    );
    for ignored in ["os", "Memory", "file:", "file:relative/keys", "File:/x"] {
        assert_eq!(
            secret_store_choice(Some(ignored)),
            SecretChoice::Os,
            "{ignored}"
        );
    }
}
