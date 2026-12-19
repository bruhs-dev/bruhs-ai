use super::*;

use bruhs_models::agent_extensions::AcpEnvironment;

fn instance() -> AcpInstance {
    serde_json::from_value(serde_json::json!({"id":"work","name":"Work","command":"agent"}))
        .unwrap()
}

#[test]
fn portable_config_cannot_copy_or_rename_a_saved_device_key() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut original = instance();
    let key = AcpVariable::Device {
        revision: Uuid::new_v4(),
    };
    original.environment.insert("TOKEN".into(), key.clone());
    let before = ExtensionConfig {
        acp: vec![original],
        ..Default::default()
    };
    write_config(root.path(), &before).unwrap();
    for new_name in ["TOKEN", "RENAMED_TOKEN"] {
        let mut after = before.clone();
        if new_name == "TOKEN" {
            after.acp[0].id = "peer".into();
        }
        after.acp[0].environment = AcpEnvironment::from([(new_name.into(), key.clone())]);
        assert!(persist(root.path(), &before, &after, Default::default()).is_err());
        assert_eq!(load_config_at(root.path()).unwrap().acp, before.acp);
    }
}

#[test]
fn removing_a_source_preserves_other_variables_and_drops_its_references() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut agent = instance();
    let field = |id: &str| AcpVariable::OnePassword {
        source: id.into(),
        reference: "op://vault/item/field".into(),
    };
    agent.environment = AcpEnvironment::from([
        ("A".into(), field("old")),
        ("B".into(), field("other")),
        ("C".into(), AcpVariable::Plain { value: "".into() }),
    ]);
    write_config(
        root.path(),
        &ExtensionConfig {
            acp: vec![agent.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    unset_source_at(root.path(), "old").unwrap();
    unset_source_at(root.path(), "old").unwrap();
    agent.environment.shift_remove("A");
    assert_eq!(load_config_at(root.path()).unwrap().acp, [agent]);
}

#[cfg(unix)]
#[tokio::test]
async fn variables_apply_to_one_child_and_managed_secrets_take_precedence() {
    let mut instance = instance();
    instance.environment = AcpEnvironment::from([
        (
            "PROFILE".into(),
            AcpVariable::Plain {
                value: "  $HOME ; test  ".into(),
            },
        ),
        (
            "EMPTY".into(),
            AcpVariable::Plain {
                value: String::new(),
            },
        ),
        (
            "TOKEN".into(),
            AcpVariable::Device {
                revision: Uuid::new_v4(),
            },
        ),
    ]);
    let mut cmd = tokio::process::Command::new("/usr/bin/env");
    cmd.env_clear();
    apply(&mut cmd, &instance, &[("TOKEN".into(), "managed".into())])
        .await
        .unwrap();
    let out = cmd.output().await.unwrap();
    assert!(out.status.success());
    let output = String::from_utf8(out.stdout).unwrap();
    let actual = output.lines().collect::<BTreeSet<_>>();
    assert_eq!(
        actual,
        BTreeSet::from(["PROFILE=  $HOME ; test  ", "EMPTY=", "TOKEN=managed"])
    );
    let mut peer = tokio::process::Command::new("/usr/bin/env");
    peer.env_clear();
    instance.environment.clear();
    apply(&mut peer, &instance, &[]).await.unwrap();
    assert!(peer.output().await.unwrap().stdout.is_empty());
}
