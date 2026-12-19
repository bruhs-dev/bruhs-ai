use super::*;

#[test]
fn posix_variables_in_order_without_repeats() {
    let env = |name: &str| {
        match name {
            "LANGUAGE" => Some("fr_CA:de::en_US.UTF-8"),
            "LC_ALL" => Some(""),
            "LC_MESSAGES" => Some("de"),
            "LANG" => Some("pt_BR.UTF-8@euro"),
            _ => None,
        }
        .map(str::to_owned)
    };
    assert_eq!(from_posix_env(env), ["fr-CA", "de", "", "en-US", "pt-BR"]);
    assert!(from_posix_env(|_| None).is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn macos_lists_at_least_one_language() {
    assert!(!preferred_languages().is_empty());
}
