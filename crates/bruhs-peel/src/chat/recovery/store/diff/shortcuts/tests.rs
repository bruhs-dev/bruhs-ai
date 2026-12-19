use super::*;

#[test]
fn retained_bindings_keep_their_own_metadata_when_a_sibling_moves_or_disappears() {
    let original = RawValue::from_string(
        r#"[
          {"command":"thread.pin","key":"mod+5","when":"terminalFocus","tag":"first"},
          {"command":"thread.pin","key":"mod+7","when":"composerFocus","tag":"second","n":23456789012345678901.23},
          {"command":"thread.pin","key":"mod+9","tag":"third"}
        ]"#.to_owned(),
    )
    .unwrap();
    let mut rules: Vec<Keybinding> = serde_json::from_str(original.get()).unwrap();
    rules.swap(0, 1);
    rules.pop();
    rules[1].key = "mod+6".into();
    rules[1].when = None;
    let result = records(&original, &rules).unwrap();
    assert_eq!(result.len(), 2);
    assert!(result[0].get().contains("23456789012345678901.23"));
    let saved = serde_json::to_value(&result).unwrap();
    assert_eq!(saved[0]["tag"], "second");
    assert_eq!(saved[1]["tag"], "first");
    assert_eq!(saved[1]["key"], "mod+6");
    assert!(saved[1].get("when").is_none());
}

#[test]
fn an_edit_in_an_empty_store_keeps_new_workspace_fields() {
    let root = Object::parse("{}").unwrap();
    let mut edit = ObjectEdit::new();
    edit.set_value(keys::PEEL, &serde_json::json!({"store_version":1}))
        .unwrap();
    let rules = [Keybinding {
        command: "thread.pin".into(),
        key: "mod+6".into(),
        when: None,
    }];
    write(&root, &rules, &mut edit).unwrap();
    let doc = store::edit_root("{}", &edit).unwrap();
    let value: serde_json::Value = serde_json::from_str(&doc).unwrap();
    assert_eq!(value["peel"]["store_version"], 1);
    assert_eq!(value["keybindings"][0]["key"], "mod+6");
    assert_eq!(value["keybinding_schema"], 1);
}
