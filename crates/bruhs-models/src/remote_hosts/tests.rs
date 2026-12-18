use super::*;
#[test]
fn profiles_cannot_inject_options_commands_or_privileged_forwards() {
    let mut profile = RemoteHostProfile {
        id: Uuid::new_v4(),
        name: "Dev box".into(),
        host: "me@devbox".into(),
        ssh_port: 22,
        local_port: 45001,
        remote_port: 45000,
        connect_timeout_seconds: 15,
    };
    assert!(profile.validate().is_ok());
    for host in [
        "-F/tmp/config",
        "me@host;whoami",
        "me@host $(id)",
        "host\nProxyCommand=evil",
    ] {
        profile.host = host.into();
        assert!(profile.validate().is_err());
    }
    profile.host = "devbox".into();
    profile.local_port = 22;
    assert!(profile.validate().is_err());
}
