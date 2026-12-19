use super::*;
use serde_json::json;

fn catalog(version: &str) -> Catalog {
    let data = json!({"agents":[{"id":"example","name":"Example","version":version,
            "distribution":{"npx":{"package":"example@2.0.0","args":["new"],
            "env":{"DEFAULT":"new", "OVERRIDE":"new","REMOVED":"new","SECRET":"new","ADDED":"new"}}}}]});
    Catalog {
        agents: super::super::parse(&serde_json::to_vec(&data).unwrap(), "test", true, false)
            .unwrap(),
        cached: false,
    }
}

fn instance() -> AcpInstance {
    serde_json::from_value(json!({"id":"work","name":"My agent","command":"absent","enabled":true,
            "accent_color":"#123456","modes":{"default":"ask"},"models":["custom"],
            "registry":{"agent_id":"example","version":"v1.2.3","distribution":"npm",
            "defaults":{"args":["old"],"environment":{"DEFAULT":"old","OVERRIDE":"old","REMOVED":"old","OBSOLETE":"old","SECRET":"old"}}},
            "args":["old"],"environment":{"DEFAULT":{"kind":"plain","value":"old"},"OVERRIDE":{"kind":"plain","value":"mine"},
            "OBSOLETE":{"kind":"plain","value":"old"},"SECRET":{"kind":"one_password","source":"work","reference":"op://vault/item/value"}}})).unwrap()
}

fn upgrade(i: &AcpInstance) -> AcpInstance {
    let agent = &catalog("2.0.0").agents[0];
    let launch = agent.origin().defaults.unwrap();
    upgraded(
        i,
        agent,
        Prepared {
            command: "new-launcher".into(),
            args: launch.args,
            environment: launch.environment,
        },
    )
}

#[test]
fn registry_check_offline_missing_repair_and_semantic_versions() {
    let i = instance();
    assert!(matches!(classify(&i, None), State::Installed));
    assert!(matches!(
        classify(
            &i,
            Some(&Catalog {
                agents: Vec::new(),
                cached: false
            })
        ),
        State::Unavailable
    ));
    assert!(matches!(
        classify(&i, Some(&catalog("1.3.0-rc.1"))),
        State::Update(_)
    ));
    assert!(matches!(
        classify(&i, Some(&catalog("1.2.3-rc.1"))),
        State::Ahead
    ));
    assert!(matches!(
        classify(&i, Some(&catalog("next"))),
        State::UnknownVersion
    ));
    assert!(matches!(
        classify(&i, Some(&catalog("1.2.3"))),
        State::Repair(_)
    ));
    let mut i = i;
    i.command = std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(matches!(
        classify(&i, Some(&catalog("1.2.3+build.5"))),
        State::Current
    ));
}

#[test]
fn upgrade_merges_launch_defaults_and_preserves_custom_settings_and_secret_bindings() {
    let mut i = instance();
    let origin = i.registry.as_mut().unwrap();
    origin.executable_override = Some("custom-agent".into());
    origin.auth_method_id = Some("work".into());
    let n = upgrade(&i);
    assert_eq!(n.executable(), "custom-agent");
    assert_eq!(n.command, "new-launcher");
    assert_eq!(
        n.registry.as_ref().unwrap().auth_method_id.as_deref(),
        Some("work")
    );
    let plain = |s: &str| AcpVariable::Plain { value: s.into() };
    assert_eq!(n.args, ["new"]);
    assert_eq!(
        n.environment.keys().map(String::as_str).collect::<Vec<_>>(),
        ["DEFAULT", "OVERRIDE", "SECRET", "ADDED"]
    );
    assert_eq!(n.environment["DEFAULT"], plain("new"));
    assert_eq!(n.environment["OVERRIDE"], plain("mine"));
    assert_eq!(n.environment["SECRET"], i.environment["SECRET"]);
    assert_eq!(n.environment["ADDED"], plain("new"));
    assert_eq!(n.registry.unwrap().version, "2.0.0");
    assert_eq!(n.models, i.models);
    assert_eq!(n.modes, i.modes);
    assert_eq!(n.accent_color, i.accent_color);
    assert_eq!(n.enabled, i.enabled);
    i.args = vec!["user flag".into()];
    assert_eq!(upgrade(&i).args, i.args);
    i.registry.as_mut().unwrap().defaults = None;
    let n = upgrade(&i);
    assert_eq!(n.args, i.args);
    assert_eq!(n.environment.as_slice(), i.environment.as_slice());
}
