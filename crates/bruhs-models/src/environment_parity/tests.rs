use super::*;

#[test]
fn simlock_host_validation_rejects_bad_origins_and_limits() {
    let mut host = SimlockHostSpec {
        label: "Lab Studio".into(),
        origin: "https://simlock.tailnet.ts.net:4700".into(),
        max_devices: 4,
        lease_minutes: 30,
        ..Default::default()
    };
    assert!(host.validate().is_ok());

    host.origin = "ftp://bad.host".into();
    assert!(host.validate().is_err());

    host.origin = "https://user:pass@simlock.test".into();
    assert!(host.validate().is_err());

    host.origin = "https://simlock.test".into();
    host.max_devices = 0;
    assert!(host.validate().is_err());

    host.max_devices = 2;
    host.lease_minutes = 999;
    assert!(host.validate().is_err());
}

#[test]
fn relay_config_requires_https_when_enabled() {
    let mut cfg = RelayConfig::default();
    assert!(cfg.validate().is_ok());

    cfg.enabled = true;
    assert!(cfg.validate().is_err());

    cfg.relay_url = "http://insecure.example".into();
    assert!(cfg.validate().is_err());

    cfg.relay_url = "https://relay.bruhs.example".into();
    assert!(cfg.validate().is_ok());
}
