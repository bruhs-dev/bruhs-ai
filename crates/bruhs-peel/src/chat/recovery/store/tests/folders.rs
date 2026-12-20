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

#[test]
fn sidebar_folders_reserve_the_review_number_outside_the_role_width_limit() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut data = workspace();
    let role = "Release readiness coordinator";
    data["roles"] = json!({"roles":[{"id":"writer","name":role,"instructions":"Write plainly."}]});
    data["threads"][0]["role"] = json!("writer");
    data["known_thread_pulls"] = json!({"alpha":{"project":"/alpha","branch":"main","number":12345,"state":"draft","handled":false}});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let ui = window(dir.path(), &path).unwrap();
    let rows = &ui.model().rows;
    let card = &rows.items()[rows.position(key(&ui, "alpha")).unwrap()];
    let tag = card.footer_tag.as_ref().expect("the assigned role");
    assert_eq!(tag.max, 96);
    assert_eq!(
        tag.text.as_ref(),
        role,
        "a role clipped to 96 points must not consume the review number"
    );
    let text = card.secondary_text().unwrap();
    assert!(text.contains(&format!("main, {role}, #12345, ")), "{text}");
    assert_eq!(text.matches("#12345").count(), 1);
}

#[test]
fn sidebar_folders_hover_tracks_handoffs_and_distinct_models_without_message_text() {
    use peel::App;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut data = workspace();
    data["thread_origins"] = json!({"alpha":{"handoff":"beta"},"delta":{"handoff":"removed"}});
    data["threads"][1]["model_id"] = json!("claude-sonnet-4-6");
    let mut messages: Vec<_> = (0..12).map(|i|
        json!({"role":"assistant","content":"Private response","model":format!("sample-{i}")})
    ).collect();
    messages.push(json!({"role":"assistant","content":"Private response","model":"sample-10"}));
    messages.push(json!({"role":"user","content":"Private request","model":"unrelated"}));
    data["threads"][0]["messages"] = json!(messages);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let alpha = key(&ui, "alpha");
    let model = ui.model();
    assert_eq!(
        model.rows.hover_delay(),
        Some(std::time::Duration::from_millis(450))
    );
    let tip = model.row_tooltip("threads", alpha).unwrap();
    assert_eq!(tip.width, 284);
    let lines: Vec<_> = tip.label.lines().collect();
    assert_eq!(
        &lines[..6],
        &[
            "Chat alpha",
            "Alpha nickname",
            "This computer",
            "main",
            "sample-10",
            "Handoff parent model: Claude Sonnet 4.6"
        ]
    );
    assert_eq!(lines.len(), 14);
    assert_eq!(lines[6], "Earlier model: sample-11");
    assert_eq!(lines[7], "Earlier model: sample-9");
    assert_eq!(lines[13], "Earlier model: sample-3");
    assert!(!tip.label.contains("Private"));
    assert!(model
        .row_tooltip("threads", key(&ui, "delta"))
        .unwrap()
        .label
        .ends_with("Handoff thread"));
    assert!(model.row_tooltip("unrelated", alpha).is_none());
    assert!(model
        .row_tooltip("threads", model.rows.items()[0].id)
        .is_none());
    assert!(ui.input("filter", Input::Edit("Chat beta".into())));
    assert!(ui.model().row_tooltip("threads", alpha).is_none());
}

#[test]
fn inactive_handoffs_keep_the_recorded_model_in_the_standard_sidebar() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut data = workspace();
    data["labs_sidebar"]["enabled"] = json!(false);
    data["thread_origins"] = json!({"alpha":{"handoff":"beta"}});
    data["threads"][0]["messages"] =
        json!([{"role":"assistant","content":"answer","model":"claude-sonnet-4-6"}]);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let ui = window(dir.path(), &path).unwrap();
    let rows = &ui.model().rows;
    let card = |id: &str| &rows.items()[rows.position(key(&ui, id)).unwrap()];
    assert_eq!(ui.model().current, "gamma");
    assert_eq!(
        card("alpha").footer.as_deref(),
        Some("Sonnet 4.6"),
        "an inactive handoff must keep the answering model visible"
    );
    assert!(card("beta").footer.is_none());
}

#[test]
fn sidebar_branch_moves_between_the_project_line_and_footer_on_selection() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut data = workspace();
    data["labs_sidebar"]["enabled"] = json!(false);
    data["threads"][0]["branch"] = json!("feature/longer-project-checkout-names");
    data["threads"][1]["branch"] = json!("  ");
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let card = |ui: &Session<Sidebar>, id: &str| {
        let rows = &ui.model().rows;
        rows.items()[rows.position(key(ui, id)).unwrap()].clone()
    };
    let compact = card(&ui, "alpha");
    assert!(compact.footer.is_none());
    assert_eq!(
        compact.secondary_text().as_deref(),
        Some("Alpha nickname, feature/longer-project-checkout-names"),
        "a compact inactive row must keep its branch beside the project"
    );
    assert_eq!(
        card(&ui, "beta").secondary_text().as_deref(),
        Some("Beta nickname")
    );
    ui.dispatch(crate::Action::Open(compact.id));
    let active = card(&ui, "alpha");
    assert!(active.footer.is_some());
    assert_eq!(
        active.footer_lead.as_deref(),
        Some("feature/longer-project-checkout-names")
    );
    assert_eq!(
        active.secondary_text().unwrap().matches("feature/").count(),
        1
    );
    assert_eq!(
        card(&ui, "gamma").secondary_text().as_deref(),
        Some("gamma, main")
    );
    ui.dispatch(crate::Action::Open(card(&ui, "gamma").id));
    assert_eq!(
        card(&ui, "alpha").secondary_text(),
        compact.secondary_text()
    );
}

#[test]
fn sidebar_branch_text_is_shared_across_selection_changes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut data = workspace();
    data["labs_sidebar"]["enabled"] = json!(false);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let id = key(&ui, "alpha");
    let rows = &ui.model().rows;
    let compact = rows.items()[rows.position(id).unwrap()]
        .detail_end
        .as_ref()
        .unwrap()
        .text
        .clone();
    ui.dispatch(crate::Action::Open(id));
    let rows = &ui.model().rows;
    let expanded = rows.items()[rows.position(id).unwrap()]
        .footer_lead
        .as_ref()
        .unwrap();
    assert!(
        std::sync::Arc::ptr_eq(&compact, expanded),
        "selecting a thread copied its existing branch text"
    );
}

#[test]
fn sidebar_project_artwork_replaces_generic_folders_without_changing_row_names() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut data = workspace();
    data["labs_sidebar"]["enabled"] = json!(false);
    data["project_defaults"] = json!({"/alpha":{"artwork":{"emoji":"🍊"}}});
    data["threads"][0]["pinned"] = json!(true);
    data["threads"][3]["project_path"] = json!("");
    data["threads"][3]["project_name"] = json!("");
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let ui = window(dir.path(), &path).unwrap();
    let rows = &ui.model().rows;
    let row = |id: &str| &rows.items()[rows.position(key(&ui, id)).unwrap()];
    assert!(
        row("alpha").detail_icon.is_none(),
        "saved project artwork must replace the generic folder"
    );
    assert!(
        row("beta").detail_icon.is_none(),
        "a named checkout should use its initials"
    );
    assert!(
        row("delta").detail_icon.is_some(),
        "general chat should keep its folder"
    );
    assert_eq!(
        row("alpha").secondary_text().as_deref(),
        Some("Alpha nickname, main, Pinned")
    );
    assert_eq!(row("delta").detail.as_deref(), Some("No project"));
}
