use super::*;

fn edit(root: &Path, expected: Option<&AcpInstance>, next: Option<&AcpInstance>) -> io::Result<()> {
    edit_at(root, expected, next, Default::default())
}

#[test]
fn two_registry_additions_with_different_instance_ids_share_one_origin() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let first: AcpInstance=serde_json::from_value(serde_json::json!({"id":"one","name":"One","command":"agent","registry":{"agent_id":"example","version":"1.0.0","distribution":"npm"}})).unwrap();
    let second = AcpInstance {
        id: "two".into(),
        ..first.clone()
    };
    edit(dir.path(), None, Some(&first)).unwrap();
    assert!(edit(dir.path(), None, Some(&second))
        .unwrap_err()
        .to_string()
        .contains("already been added"));
    edit(dir.path(), Some(&first), None).unwrap();
    edit(dir.path(), None, Some(&second)).unwrap();
}

#[test]
fn stale_editor_cannot_overwrite_variable_order() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let original: AcpInstance=serde_json::from_str(r#"{"id":"work","name":"Work","command":"agent","environment":{"B":{"kind":"plain","value":""},"A":{"kind":"plain","value":""}}}"#).unwrap();
    let mut changed = original.clone();
    changed.environment.swap_indices(0, 1);
    let config = bruhs_models::agent_extensions::ExtensionConfig {
        acp: vec![changed],
        ..Default::default()
    };
    super::super::write_config(root.path(), &config).unwrap();
    assert!(edit(root.path(), Some(&original), None).is_err());
    assert_eq!(
        load_config_at(root.path()).unwrap().acp[0]
            .environment
            .get_index(0)
            .unwrap()
            .0,
        "A"
    );
}

#[test]
fn edits_preserve_peers_and_reject_stale_or_conflicting_changes() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let root = root.path();
    let instance = |id: &str| {
        serde_json::from_value::<AcpInstance>(serde_json::json!({
            "id":id,"name":"Work","command":"tool","args":["literal argument",""],"enabled":false,
            "models":["sample"],"mode_config_id":"behavior","modes":{"plan":"readonly"}
        }))
        .unwrap()
    };
    let start = instance("first");
    let second = instance("second");
    edit(root, None, Some(&start)).unwrap();
    edit(root, None, Some(&second)).unwrap();
    assert!(edit(root, None, Some(&start)).is_err());
    assert!(edit(root, Some(&start), Some(&second)).is_err());
    let changed = AcpInstance {
        name: "Renamed".into(),
        ..start.clone()
    };
    edit(root, Some(&start), Some(&changed)).unwrap();
    assert!(edit(root, Some(&start), None).is_err());
    assert_eq!(
        load_config_at(root).unwrap().acp,
        [changed.clone(), second.clone()]
    );
    edit(root, Some(&changed), None).unwrap();
    assert_eq!(load_config_at(root).unwrap().acp, [second]);
}
