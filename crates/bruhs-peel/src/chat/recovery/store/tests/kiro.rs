use super::*;

const OPUS: &str = "acp/kiro/claude-opus-5";

fn thread(fields: Value) -> view::Thread {
    view::Thread {
        id: "t".into(),
        fields: fields.as_object().unwrap().clone(),
        messages: Vec::new(),
        archived: None,
    }
}

fn views(before: Value, after: Value) -> (view::View, view::View) {
    let view = |fields| view::View {
        threads: vec![thread(fields)],
        ..view::View::default()
    };
    (view(before), view(after))
}

#[test]
fn gpui_kiro_choices_load_onto_the_thread_and_stay_on_disk() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let home = Project::from_directory(&bruhs_os::home_dir().unwrap()).unwrap();
    let choices = json!({"agents": {"kiro": "planner"}, "efforts": {OPUS: "max"}});
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "active_thread_id": "kiro",
            "threads": [{"id": "kiro", "title": "Kiro", "project_name": "",
                "project_path": home.path, "model_id": OPUS, "messages": [],
                "kiro_choices": choices}]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let kiro = &ui.model().threads["kiro"].model.kiro;
    assert_eq!(kiro.agents["kiro"], "planner");
    assert_eq!(kiro.efforts[OPUS], "max");
    assert!(ui.input("draft", Input::Edit("kept".into())));
    save(&mut ui);
    drop(ui);
    assert_eq!(read(&path)["threads"][0]["kiro_choices"], choices);
}

#[test]
fn kiro_choices_replace_the_saved_record_whole() {
    let doc = json!({"threads": [{"id": "t", "kiro_choices": {
        "agents": {"kiro": "planner", "other": "builder"},
        "efforts": {OPUS: "max"}
    }}]})
    .to_string();
    let saved =
        json!({"agents": {"kiro": "planner", "other": "builder"}, "efforts": {OPUS: "max"}});
    let (before, after) = views(
        json!({"kiro_choices": saved}),
        json!({"kiro_choices": {"agents": {"kiro": "builder"}, "efforts": {}}}),
    );
    let next: Value = serde_json::from_str(&diff::apply(&doc, &before, &after).unwrap()).unwrap();
    assert_eq!(
        next["threads"][0]["kiro_choices"],
        json!({"agents": {"kiro": "builder"}, "efforts": {}})
    );
    let (before, after) = views(json!({"kiro_choices": saved}), json!({"kiro_choices": {}}));
    let cleared: Value =
        serde_json::from_str(&diff::apply(&doc, &before, &after).unwrap()).unwrap();
    assert_eq!(cleared["threads"][0]["kiro_choices"], json!({}));
}

#[test]
fn a_new_thread_without_kiro_choices_leaves_the_key_out() {
    let created = diff::created(&thread(json!({
        "title": "New", "project_name": "", "project_path": "/x", "model_id": OPUS,
        "updated_at_ms": 1, "kiro_choices": {}
    })))
    .unwrap();
    let doc = json!({"threads": []}).to_string();
    let upsert = bruhs_models::logic::desktop_store::ThreadUpsert {
        id: "t".into(),
        edit: created,
        insert: bruhs_models::logic::desktop_store::Insert::Back,
    };
    let saved: Value = serde_json::from_str(
        &bruhs_models::logic::desktop_store::upsert_threads(&doc, &[upsert]).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["threads"][0]["title"], "New");
    assert!(saved["threads"][0].get("kiro_choices").is_none());
}
