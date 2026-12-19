use super::*;

#[test]
fn defaults_and_overrides() {
    let config = Config::from_settings(Settings::default()).unwrap();
    assert_eq!(config.port, DEFAULT_PORT);

    let config = Config::from_settings(Settings { port: Some("4100") }).unwrap();
    assert_eq!(config.port, 4100);
}

#[test]
fn invalid_settings_are_errors() {
    for port in ["http", "70000", "-1"] {
        assert!(matches!(
            Config::from_settings(Settings { port: Some(port) }),
            Err(ConfigError::Port { .. })
        ));
    }
}
