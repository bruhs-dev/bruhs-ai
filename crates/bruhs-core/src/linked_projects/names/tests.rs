use super::*;

#[test]
fn older_workspace_save_preserves_a_newer_pending_rename() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let state = root.path().join("desktop.json");
    let checkout = root.path().join("repo").to_str().unwrap().to_owned();
    let snapshot = |title: Option<&str>| {
        let titles: BTreeMap<_, _> = title.into_iter().map(|t| (&checkout, t)).collect();
        fs::write(
            &state,
            serde_json::to_vec(&serde_json::json!({"project_list":{
                "entries":[{"path":checkout,"name":"repo"}],"titles":titles
            }}))
            .unwrap(),
        )
        .unwrap();
    };
    snapshot(None);
    let edit = |expected: Option<&str>, title: &str| Rename {
        expected: [(checkout.clone(), expected.map(str::to_owned))].into(),
        title: Some(title.to_owned()),
    };
    rename(&state, &edit(None, "First"), false).unwrap();
    rename(&state, &edit(Some("First"), "Second"), false).unwrap();
    snapshot(Some("First"));
    acknowledge(&state, |_| Some(Some("First".into()))).unwrap();
    assert_eq!(
        pending(&state).unwrap()[&checkout].as_deref(),
        Some("Second")
    );
    snapshot(Some("Second"));
    acknowledge(&state, |_| Some(Some("Second".into()))).unwrap();
    assert!(pending(&state).unwrap().is_empty());
}
