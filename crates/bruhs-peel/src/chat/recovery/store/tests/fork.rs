use super::*;

fn gpui_fork(path: &Path) {
    let home = Project::from_directory(&bruhs_os::home_dir().unwrap()).unwrap();
    fs::write(
        path,
        serde_json::to_vec(&json!({
            "active_thread_id": "child",
            "threads": [
                {"id": "child", "title": "Plan fork", "project_name": "",
                 "project_path": home.path, "model_id": "codex/fixture",
                 "fresh_session": true, "messages": [],
                 "fork": {"parent": "parent", "title": "Plan", "history": [
                     {"role": "user", "parts": [{"kind": "text", "value": "Earlier question"}]},
                     {"role": "assistant", "parts": [{"kind": "text", "value": "Earlier answer"}],
                      "model": "gpt-5.5"}
                 ]}},
                {"id": "parent", "title": "Plan", "project_name": "",
                 "project_path": home.path, "model_id": "codex/fixture", "messages": []}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn a_gpui_fork_sends_its_history_and_keeps_its_fork_record() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    gpui_fork(&path);
    let before = read(&path)["threads"][0]["fork"].clone();
    let sent = Sent::default();
    let mut ui = launch(dir.path(), &path, None, &sent).unwrap();
    assert_eq!(ui.model().current, "child");
    assert_eq!(
        ui.node("fork-source").map(|n| n.control.name()),
        Some("Forked from Plan")
    );
    send(&mut ui, "Next step");
    let prompt = sent.borrow().last().unwrap().prompt.clone();
    assert!(prompt.contains("Earlier question"), "{prompt}");
    assert!(prompt.contains("Earlier answer"), "{prompt}");
    assert!(prompt.ends_with("Next step"), "{prompt}");
    drop(ui);
    assert_eq!(read(&path)["threads"][0]["fork"], before);
}

#[test]
fn a_fork_made_in_peel_saves_gpuis_fork_record() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut ui = window(dir.path(), &path).unwrap();
    let parent = ui.model().current.clone();
    send(&mut ui, "first question");
    let Some(Control::Document { actions, .. }) = ui.node("reply").map(|n| &n.control) else {
        panic!("transcript");
    };
    let fork = actions
        .iter()
        .find(|a| a.name == "Fork from this response")
        .map(peel::TextAction::id)
        .expect("fork action");
    assert!(ui.input("reply", Input::Open(fork)));
    let child = ui.model().current.clone();
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    let record = saved["threads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == child.as_str())
        .expect("saved fork")
        .clone();
    assert_eq!(record["fork"]["parent"], parent.as_str());
    let history = record["fork"]["history"].as_array().unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[1]["parts"][0]["value"], "answer to first question");
    assert_eq!(history[1]["role"], "assistant");
    let ui = window(dir.path(), &path).unwrap();
    let thread = &ui.model().threads[&child];
    assert_eq!(thread.reply.fork().unwrap().parent, parent);
}

#[test]
fn clearing_a_fork_removes_its_record_from_the_store() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    gpui_fork(&path);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.model().threads["child"].reply.fork().is_some());
    assert!(ui.input("draft", Input::Edit("/clear".into())));
    assert!(ui.input("draft", Input::Activate));
    assert!(ui.input("slash-confirm", Input::Activate));
    assert!(ui.model().threads["child"].reply.fork().is_none());
    save(&mut ui);
    drop(ui);
    assert!(read(&path)["threads"][0]["fork"].is_null());
    let ui = window(dir.path(), &path).unwrap();
    assert!(ui.model().threads["child"].reply.fork().is_none());
}
