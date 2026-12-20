use super::*;

fn workspace() -> Value {
    let threads: Vec<_> = ["alpha","beta","gamma","delta"].into_iter().enumerate().map(|(index, name)| {
        json!({"id":name,"title":format!("Chat {name}"),"project_path":format!("/{name}"),
            "project_name":name,"branch":"main","updated_at_ms":index+1,"model_id":"codex/fixture","messages":[]})
    }).collect();
    json!({"active_thread_id":"gamma","threads":threads,"idle_settle_days":0,
        "labs_sidebar":{"enabled":true,"two_lines":true,"future":"preserved"},
        "project_list":{"mode":"manual","entries":[{"path":"/beta","name":"beta"},{"path":"/alpha","name":"alpha"},
           {"path":"/gamma","name":"gamma"},{"path":"/delta","name":"delta"}],
           "titles":{"/alpha":"Alpha nickname","/beta":"Beta nickname"},
           "grouping":{"mode":"repository_path","overrides":{"/gamma":"separate"}}}})
}

fn identify(ui: &mut Session<Sidebar>) {
    let identities: Vec<_> = ["alpha", "beta", "gamma", "delta"]
        .into_iter()
        .map(|name| {
            let relative = if name == "delta" { "tools" } else { "client" };
            (
                format!("/{name}"),
                Some(crate::panel::Repository {
                    repository: "upstream".into(),
                    label: "Orchard".into(),
                    relative_path: relative.into(),
                }),
            )
        })
        .collect();
    ui.dispatch(crate::Action::Panel(crate::panel::Event::Repositories(
        identities.into(),
    )));
}

#[test]
fn sidebar_folders_use_manual_order_grouping_and_the_first_custom_name() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, serde_json::to_vec(&workspace()).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let old = ui.model().rows.items()[0].id;
    identify(&mut ui);
    let headers: Vec<_> = ui
        .model()
        .rows
        .items()
        .iter()
        .filter(|r| r.is_disclosure())
        .map(|r| (r.label.as_ref(), r.trailing.as_deref()))
        .collect();
    assert_eq!(
        headers,
        [
            ("Beta nickname", Some("2")),
            ("gamma", Some("1")),
            ("delta", Some("1"))
        ]
    );
    assert!(ui.model().rows.position(old).is_none());
    ui.dispatch(crate::Action::Open(old));
    assert_eq!(ui.model().rows.items().len(), 7);
    let header = ui.model().rows.items()[0].id;
    assert!(ui.input("threads", Input::Open(header)));
    assert_eq!(ui.model().rows.items().len(), 5);
    assert_eq!(ui.model().current, "gamma");
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    assert_eq!(
        saved["labs_sidebar"]["collapsed"],
        json!(["repo:8:upstreamclient"])
    );
    assert_eq!(saved["project_list"], workspace()["project_list"]);
    let mut ui = window(dir.path(), &path).unwrap();
    identify(&mut ui);
    assert_eq!(ui.model().rows.items()[0].disclosure, Some(false));
    assert!(ui.input("filter", Input::Edit("Chat alpha".into())));
    open_thread(&mut ui, "alpha");
    assert!(ui.input("filter", Input::Edit(String::new())));
    assert_eq!(ui.model().rows.items()[0].disclosure, Some(true));
    assert!(ui.model().rows.position(key(&ui, "beta")).is_some());
}

#[test]
fn sidebar_folders_restrict_scope_and_review_badges_to_matching_checkouts() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut data = workspace();
    data["sidebar_project_filter"] = json!(["/alpha"]);
    data["known_thread_pulls"] = json!({
        "alpha":{"project":"/alpha","branch":"old","number":11,"state":"open","handled":false},
        "beta":{"project":"/alpha","branch":"main","number":22,"state":"open","handled":false}
    });
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    identify(&mut ui);
    assert_eq!(ui.model().rows.items().len(), 3);
    for id in ["alpha", "beta"] {
        let row = &ui.model().rows.items()[ui.model().rows.position(key(&ui, id)).unwrap()];
        assert!(!row.display_text(" ").contains('#'));
    }
    assert!(ui.input("filter", Input::Edit("Chat".into())));
    assert_eq!(ui.model().rows.items().len(), 3);
}

#[test]
fn sidebar_folders_copy_keeps_the_source_and_other_shelves_intact() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let copy = dir.path().join("copy");
    let mut data = workspace();
    data["threads"][0]["pinned"] = json!(true);
    data["threads"][3]["settled"] = json!(true);
    data["labs_sidebar"]["two_lines"] = json!(false);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = Session::new(
        crate::workspace_copy::create_copy(&path, &copy).unwrap(),
        1280.,
        740.,
    );
    let rows = ui.model().rows.items();
    assert_eq!(rows[0].id, key(&ui, "alpha"));
    assert!(rows[0].detail.is_some());
    assert_eq!(rows[1].label.as_ref(), "Beta nickname");
    assert!(rows[2].detail.is_none() && rows[2].footer.is_none());
    assert_eq!(rows.last().unwrap().label.as_ref(), "Settled (1)");
    let header = rows[1].id;
    assert!(ui.input("threads", Input::Open(header)));
    step(&mut ui);
    drop(ui);
    assert_eq!(read(&path), data);
    data["labs_sidebar"]["collapsed"] = json!(["/beta"]);
    assert_eq!(read(&copy), data);
}
