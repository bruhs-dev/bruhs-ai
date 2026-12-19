use super::{read, sync, Keybinding, ResultState};
#[test]
fn an_empty_file_keeps_all_shipped_keys_and_removal_survives_reload() {
    use bruhs_models::logic::keybindings::{default_keybindings, KeybindingEdit};
    let folder = bruhs_os::temp::tempdir().unwrap();
    let state = folder.path().join("desktop-state.json");
    std::fs::write(folder.path().join("keybindings.json"), "[]").unwrap();
    let rules = super::environment_rules(&state, None).unwrap();
    assert_eq!(rules, default_keybindings());
    let first = rules
        .iter()
        .find(|r| r.command == "branch.menu")
        .unwrap()
        .clone();
    let second = Keybinding {
        key: "alt+8".into(),
        ..first.clone()
    };
    let add = KeybindingEdit::Upsert {
        rule: second.clone(),
        replace: None,
    };
    super::environment_rules(&state, Some(&add)).unwrap();
    for rule in [first, second] {
        let remove = KeybindingEdit::Remove { rule };
        for _ in 0..2 {
            super::environment_rules(&state, Some(&remove)).unwrap();
        }
    }
    let restored = super::environment_rules(&state, None).unwrap();
    let branches = restored
        .iter()
        .filter(|r| r.command == "branch.menu")
        .collect::<Vec<_>>();
    assert_eq!(branches.len(), 1);
    assert!(branches[0].key.is_empty());
}

#[test]
fn external_edits_survive_races_and_invalid_json() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("keybindings.json");
    let rule = |key: &str| Keybinding {
        command: "settings.open".into(),
        key: key.into(),
        when: None,
    };
    let ResultState::Data(first) = sync(&file, None, Some(vec![rule("ctrl+k")]), true).unwrap()
    else {
        panic!("new file")
    };
    assert!(matches!(
        read(&file, Some(first.revision)).unwrap(),
        ResultState::Unchanged
    ));
    let external = serde_json::to_vec(&vec![rule("ctrl+l")]).unwrap();
    std::fs::write(&file, &external).unwrap();
    assert!(matches!(
        sync(
            &file,
            Some(first.revision),
            Some(vec![rule("ctrl+p")]),
            false
        )
        .unwrap(),
        ResultState::Conflict
    ));
    assert_eq!(std::fs::read(&file).unwrap(), external);
    std::fs::write(&file, b"[").unwrap();
    assert!(sync(&file, Some(first.revision), Some(vec![]), true).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"[");
}
