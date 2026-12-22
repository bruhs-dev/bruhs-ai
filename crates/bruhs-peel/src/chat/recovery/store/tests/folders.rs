use super::*;

#[cfg(target_os = "macos")]
#[path = "artwork.rs"]
mod artwork;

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

#[test]
fn scratch_chat_never_sends_from_home_when_its_folder_cannot_be_verified() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let id = bruhs_models::Uuid::new_v4().to_string();
    let folder = dir.path().join("scratch").join(&id);
    let doc = json!({"active_thread_id":id, "threads":[{"id":id,"title":"Scratch draft",
        "project_name":"","project_path":folder,"worktree_path":folder,"run_locked":true,
        "model_id":"codex/fixture","messages":[]}]});
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let sent = Sent::default();
    let mut ui = launch(dir.path(), &path, None, &sent).unwrap();
    assert!(ui.input("draft", Input::Edit("inspect files".into())));
    ui.input("send", Input::Activate);
    ui.poll_local(|| {});
    assert!(
        sent.borrow().is_empty(),
        "scratch request escaped into the general chat directory"
    );
    assert_eq!(draft(&ui), "inspect files");
    save(&mut ui);
    assert_eq!(read(&path)["threads"][0]["project_path"], json!(folder));
}

struct Scratch(PathBuf, bool);

impl crate::chat::ScratchHost for Scratch {
    fn managed(&self, path: &Path) -> bool {
        path.parent() == Some(&self.0)
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| bruhs_models::Uuid::parse_str(name).is_ok())
    }

    fn cleanup(
        &self,
        request: &bruhs_models::coordination::worktree::ScratchCleanup,
    ) -> Option<Result<(), String>> {
        let store = self.0.parent().unwrap().join("desktop-state.json");
        let doc = read(&store);
        assert!(doc["pending_scratch_cleanups"]
            .as_array()
            .unwrap()
            .contains(&json!(request)));
        assert!(!doc["threads"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["id"] == request.thread_id.as_str()));
        self.1.then_some(Ok(()))
    }

    fn create(&self, id: &str) -> Result<PathBuf, String> {
        let path = self.0.join(id);
        fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

fn scratch_window(root: &Path, sent: &Sent) -> Session<Sidebar> {
    scratch_host_window(root, sent, false)
}

fn scratch_host_window(root: &Path, sent: &Sent, online: bool) -> Session<Sidebar> {
    let log = sent.clone();
    let mut initial = crate::chat::with_setup(
        None,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        move |request| {
            log.borrow_mut().push(request);
            Box::new(Scripted([crate::chat::Event::Done].into()))
        },
    )
    .unwrap();
    initial.live.as_mut().unwrap().places.scratch =
        Some(Arc::new(Scratch(root.join("scratch"), online)));
    let sidebar = open(initial, root, &root.join("desktop-state.json")).unwrap();
    Session::new(sidebar, 1280., 740.)
}

fn pick_scratch(ui: &mut Session<Sidebar>) {
    assert!(ui.input("new", Input::Activate));
    assert!(ui.input("command-query", Input::Edit("scratch".into())));
    let Control::List { rows, .. } = &ui.node("command-results").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 1);
    assert_eq!(rows.items()[0].label.as_ref(), "New scratch chat");
    assert!(ui.input("command-query", Input::Activate));
}

fn finish_jobs(ui: &mut Session<Sidebar>) {
    for _ in 0..12 {
        let jobs = ui.take_requests();
        if jobs.is_empty() {
            return;
        }
        for job in jobs {
            if let Some(result) = job.run() {
                ui.complete(result);
            }
        }
    }
    panic!("scratch workspace did not settle");
}

#[test]
fn scratch_chat_picker_reopens_in_the_same_folder_and_shortcut_creates_a_fresh_one() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let sent = Sent::default();
    let mut ui = scratch_window(dir.path(), &sent);
    let original = ui.model().current.clone();
    assert!(ui.input("draft", Input::Edit("original draft".into())));
    pick_scratch(&mut ui);
    finish_jobs(&mut ui);
    let id = ui.model().current.clone();
    assert_ne!(id, original);
    let path = dir.path().join("scratch").join(&id);
    assert!(path.is_dir());
    assert!(ui.model().threads[&id].project.is_none());
    assert_eq!(
        ui.model().project_label(&ui.model().threads[&id]),
        "Scratch"
    );
    assert_eq!(ui.model().threads[&original].draft, "original draft");
    assert_eq!(ui.take_focus(), Some("draft"));
    drop(ui);
    let doc = read(&dir.path().join("desktop-state.json"));
    let chat = doc["threads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .unwrap();
    assert_eq!(chat["project_name"], "");
    assert_eq!(chat["worktree_path"], json!(path));
    assert_eq!(chat["project_path"], json!(path));
    assert_eq!(chat["run_locked"], true);
    let mut ui = scratch_window(dir.path(), &sent);
    assert_eq!(ui.model().current, id);
    send(&mut ui, "inspect scratch");
    assert_eq!(sent.borrow().len(), 1);
    assert_eq!(sent.borrow()[0].project_path.as_deref(), path.to_str());
    assert!(!sent.borrow()[0].project_scoped);
    assert!(ui.shortcut(peel::Shortcut::character('n', false, false), Some("draft")));
    finish_jobs(&mut ui);
    let next = &ui.model().current;
    assert_ne!(next, &id);
    assert_eq!(
        ui.model().threads[next].reply.project_path(),
        dir.path().join("scratch").join(next).to_str().unwrap()
    );
}

#[test]
fn scratch_chat_creation_failure_keeps_the_current_thread_and_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    fs::write(dir.path().join("scratch"), "blocked").unwrap();
    let mut ui = scratch_window(dir.path(), &Sent::default());
    let original = ui.model().current.clone();
    assert!(ui.input("draft", Input::Edit("before failure".into())));
    pick_scratch(&mut ui);
    finish_jobs(&mut ui);
    assert_eq!(ui.model().current, original);
    assert_eq!(ui.model().threads.len(), 1);
    assert_eq!(draft(&ui), "before failure");
}

#[test]
fn scratch_chat_completion_does_not_steal_a_different_thread() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = scratch_window(dir.path(), &Sent::default());
    pick_scratch(&mut ui);
    ui.dispatch(crate::Action::NewThread {
        inherit_project: true,
    });
    let other = ui.model().current.clone();
    assert!(ui.input("draft", Input::Edit("stay here".into())));
    finish_jobs(&mut ui);
    assert_eq!(ui.model().current, other);
    assert_eq!(draft(&ui), "stay here");
    assert_eq!(
        ui.model()
            .threads
            .values()
            .filter(|t| t.is_scratch())
            .count(),
        1
    );
}

#[test]
fn scratch_chat_mismatched_paths_and_read_only_windows_cannot_create_or_redirect() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let id = bruhs_models::Uuid::new_v4().to_string();
    let folder = dir.path().join("scratch").join(&id);
    let doc = json!({"active_thread_id":id,"threads":[{"id":id,"title":"Scratch",
        "project_name":"","project_path":dir.path(),"worktree_path":folder,
        "model_id":"codex/fixture","messages":[]}]});
    fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
    let sent = Sent::default();
    let mut ui = scratch_window(dir.path(), &sent);
    assert!(ui.input("draft", Input::Edit("blocked".into())));
    ui.dispatch(crate::Action::Submit);
    assert!(sent.borrow().is_empty());
    let mut second = scratch_window(dir.path(), &sent);
    assert!(!second.model().supports_scratch());
    second.dispatch(crate::Action::NewThread {
        inherit_project: true,
    });
    finish_jobs(&mut second);
    assert!(!folder.exists());
    assert_eq!(second.model().current, id);
}

#[test]
fn scratch_chat_delete_persists_cleanup_only_when_enabled() {
    use crate::{archive::Event, Action};
    for enabled in [true, false] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let store = dir.path().join("desktop-state.json");
        let doc = json!({"threads":[],"cleanup_deleted_worktrees":enabled});
        fs::write(&store, serde_json::to_vec(&doc).unwrap()).unwrap();
        let mut ui = scratch_window(dir.path(), &Sent::default());
        pick_scratch(&mut ui);
        finish_jobs(&mut ui);
        let id = ui.model().current.clone();
        let key = key(&ui, &id);
        ui.dispatch(Action::Archive(Event::AskRemove(key)));
        ui.dispatch(Action::Archive(Event::Remove));
        assert!(!ui.model().threads.contains_key(&id));
        finish_jobs(&mut ui);
        let saved = read(&store);
        let pending = saved["pending_scratch_cleanups"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        assert_eq!(
            pending.len(),
            usize::from(enabled),
            "scratch deletion lost the cleanup policy"
        );
        if enabled {
            assert_eq!(pending[0]["thread_id"], id);
            assert_eq!(
                pending[0]["path"],
                json!(dir.path().join("scratch").join(id))
            );
        }
    }
}

#[test]
fn scratch_chat_side_chats_and_forks_keep_the_parent_directory() {
    for fork in [false, true] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let store = dir.path().join("desktop-state.json");
        let id = bruhs_models::Uuid::new_v4().to_string();
        let folder = dir.path().join("scratch").join(&id);
        let doc = json!({"active_thread_id":id,"threads":[{"id":id,"title":"Plan",
            "project_name":"","project_path":folder,"worktree_path":folder,"run_locked":true,
            "model_id":"codex/fixture","messages":[{"role":"user","content":"earlier"},
            {"role":"assistant","content":"response"}]}]});
        fs::write(&store, serde_json::to_vec(&doc).unwrap()).unwrap();
        let sent = Sent::default();
        let mut ui = scratch_window(dir.path(), &sent);
        if fork {
            let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
                panic!()
            };
            let key = actions
                .iter()
                .find(|a| a.name == "Fork from this response")
                .map(peel::TextAction::id)
                .unwrap();
            assert!(ui.input("reply", Input::Open(key)));
        } else {
            assert!(ui.input("details-toggle", Input::Activate));
            assert!(ui.input("detail-new-side-chat", Input::Activate));
        }
        let child = ui.model().current.clone();
        assert_ne!(child, id);
        let thread = &ui.model().threads[&child];
        assert_eq!(
            thread.reply.project_path(),
            folder.to_str().unwrap(),
            "child chat escaped its scratch directory"
        );
        finish_jobs(&mut ui);
        drop(ui);
        let mut reopened = scratch_window(dir.path(), &sent);
        assert_eq!(reopened.model().current, child);
        send(&mut reopened, "continue");
        assert_eq!(sent.borrow()[0].project_path.as_deref(), folder.to_str());
        assert!(!sent.borrow()[0].project_scoped);
    }
}

#[test]
fn scratch_chat_cleanup_resumes_once_after_a_saved_deletion_and_waits_for_shared_chats() {
    use crate::{archive::Event, Action};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let store = dir.path().join("desktop-state.json");
    let doc = json!({"threads":[],"cleanup_deleted_worktrees":true});
    fs::write(&store, serde_json::to_vec(&doc).unwrap()).unwrap();
    let mut ui = scratch_window(dir.path(), &Sent::default());
    pick_scratch(&mut ui);
    finish_jobs(&mut ui);
    let original = ui.model().current.clone();
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-new-side-chat", Input::Activate));
    let child = ui.model().current.clone();
    for id in [&original, &child] {
        let key = key(&ui, id);
        ui.dispatch(Action::Archive(Event::AskRemove(key)));
        ui.dispatch(Action::Archive(Event::Remove));
        assert!(!ui.model().threads.contains_key(id));
        finish_jobs(&mut ui);
        let saved = read(&store);
        assert_eq!(
            saved["pending_scratch_cleanups"]
                .as_array()
                .map_or(0, Vec::len),
            usize::from(*id == child)
        );
    }
    drop(ui);
    let mut reopened = scratch_host_window(dir.path(), &Sent::default(), true);
    finish_jobs(&mut reopened);
    assert_eq!(read(&store)["pending_scratch_cleanups"], json!([]));
}

fn select_project(ui: &mut Session<Sidebar>, path: &str) {
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-projects", Input::Activate));
    let index = ui
        .model()
        .projects
        .iter()
        .position(|p| p.path == path)
        .unwrap();
    assert!(ui.input("settings-project-list", Input::Open(index as u64)));
}

#[test]
fn settings_projects_preserve_other_checkout_metadata_when_naming_grouping_and_editing_commands() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop-state.json");
    let mut data = workspace();
    data["project_list"]["future"] = json!({"read_only":true});
    data["project_list"]["grouping"]["future"] = json!(123);
    data["project_actions"] = json!({"":[{"name":"Environment","command":"echo global","id":"one"}],
       "/alpha":[{"id":"test","name":"Check","command":"echo check","future":42}],
       "/beta":[{"id":"test","name":"Other","command":"echo other"}]});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(root.path(), &path).unwrap();
    select_project(&mut ui, "/alpha");
    assert!(ui.input(
        "settings-project-name",
        Input::Edit("  Field notes  ".into())
    ));
    assert!(ui.input("settings-project-name-save", Input::Activate));
    assert!(ui.input("settings-project-grouping-override", Input::Activate));
    let current = ui.node("settings-project-rules").unwrap().selected.unwrap();
    assert!(ui.input("settings-project-rules", Input::Open(current + 1)));
    assert!(ui.input("settings-project-edit", Input::Activate));
    assert!(ui.input("script-command", Input::Edit("echo updated".into())));
    assert!(ui.input("script-shortcut", Input::Edit("bad".into())));
    assert!(ui.input("script-save", Input::Activate));
    assert!(ui.node("script-error").is_some());
    assert!(ui.input("script-shortcut", Input::Edit("".into())));
    assert!(ui.input("script-save", Input::Activate));
    assert!(ui.node("script-error").is_none());
    save(&mut ui);
    drop(ui);
    let saved = read(&path);
    data["project_list"]["titles"]["/alpha"] = json!("Field notes");
    data["project_list"]["grouping"]["overrides"]["/alpha"] = json!("repository");
    assert_eq!(saved["project_list"], data["project_list"]);
    assert_eq!(
        saved["project_actions"]["/alpha"][0]["command"],
        "echo updated"
    );
    assert_eq!(saved["project_actions"]["/alpha"][0]["future"], 42);
    assert_eq!(
        saved["project_actions"]["/beta"],
        data["project_actions"]["/beta"]
    );
    assert_eq!(saved["project_actions"][""], data["project_actions"][""]);
    let mut ui = window(root.path(), &path).unwrap();
    select_project(&mut ui, "/alpha");
    assert_eq!(
        ui.node("settings-project-heading").unwrap().control.name(),
        "Field notes"
    );
    assert!(ui.input("settings-project-name", Input::Edit("".into())));
    assert!(ui.input("settings-project-name-save", Input::Activate));
    assert!(ui.input("settings-project-grouping-override", Input::Activate));
    let current = ui.node("settings-project-rules").unwrap().selected.unwrap();
    assert!(ui.input("settings-project-rules", Input::Open(current - 1)));
    assert!(ui.input("settings-project-edit", Input::Activate));
    assert!(ui.input("script-delete", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.input("settings-project-edit", Input::Activate));
    assert!(ui.input("script-delete", Input::Activate));
    assert!(ui.input("script-delete", Input::Activate));
    assert!(ui.node("settings-project-edit").is_none());
    save(&mut ui);
    let saved = read(&path);
    assert!(saved["project_list"]["titles"].get("/alpha").is_none());
    assert!(saved["project_list"]["grouping"]["overrides"]
        .get("/alpha")
        .is_none());
    assert_eq!(saved["project_list"]["titles"]["/beta"], "Beta nickname");
    assert_eq!(saved["project_actions"]["/alpha"], json!([]));
    assert_eq!(saved["project_actions"][""], data["project_actions"][""]);
}

#[test]
fn project_reassignment_retains_the_original_task_and_reopens_both_occurrences() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = fixture(dir.path());
    let mut data = read(&path);
    data["task_view_mode"] = json!("list");
    data["projects"] = json!([{"id":"field","name":"Orchard"},{"id":"team","name":"Crew"}]);
    data["work_items"] = json!([
        {"id":"original","title":"Inspect fruit","description":"Original","project_id":"field","status":"todo",
         "priority":"urgent","updated_at":15,"custom":"keep","due_date":"2026-12-18",
         "planning":{"recurrence":"weekdays","future":987,"dependency_ids":["other"],"time_block_event_ids":["visit"]}},
        {"id":"other","title":"Inspect fruit","description":"Other","project_id":"team","status":"todo",
         "priority":"low","updated_at":22}
    ]);
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    let tasks = |ui: &mut Session<Sidebar>| {
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
    };
    tasks(&mut ui);
    #[cfg(target_os = "macos")]
    {
        let timers = ui.take_requests();
        assert_eq!(timers.len(), 1);
        assert_eq!(timers[0].key(), Some("task-midnight"));
        assert!(timers[0].delay().is_some());
    }
    assert!(ui.input("task-projects", Input::Open(0)));
    assert!(ui.input("task-list", Input::Open(0)));
    assert!(ui.input("task-change-project", Input::Activate));
    assert!(ui.input("task-project-options", Input::Open(2)));
    assert!(ui.node("task-empty").is_some());
    assert!(
        ui.node("task-body").is_some(),
        "moving the open task to another project closed its editor"
    );
    assert!(ui.input("task-body", Input::Edit("Review on site".into())));
    assert!(ui.input("task-done", Input::Activate));
    assert!(ui.input("task-body", Input::Edit("Visit complete".into())));
    assert!(ui.input("task-mode-board", Input::Activate));
    assert!(ui.input("task-reveal", Input::Activate));
    assert_eq!(ui.take_focus(), Some("board-done"));
    assert_eq!(ui.node("board-done").unwrap().selected, Some(0));
    save(&mut ui);
    drop(ui);
    let stored = read(&path);
    let items = stored["work_items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["custom"], "keep");
    assert_eq!(items[0]["planning"], data["work_items"][0]["planning"]);
    assert_eq!(items[0]["project_id"], "team");
    assert_eq!(items[0]["status"], "done");
    assert_eq!(items[1], data["work_items"][1]);
    assert_eq!(items[2]["project_id"], "team");
    assert_eq!(items[2]["due_date"], "2026-12-21");
    assert_eq!(items[2]["planning"]["dependency_ids"], json!(["other"]));
    assert_eq!(items[2]["planning"]["time_block_event_ids"], json!([]));
    let mut ui = window(dir.path(), &path).unwrap();
    tasks(&mut ui);
    assert!(ui.node("task-body").is_none());
    for (column, key, description) in [
        ("board-todo", 2, "Review on site"),
        ("board-todo", 1, "Other"),
        ("board-done", 0, "Visit complete"),
    ] {
        assert!(ui.input(column, Input::Open(key)));
        let Control::Editor { value, .. } = &ui.node("task-body").unwrap().control else {
            panic!("missing task editor")
        };
        assert_eq!(value, description);
    }
}

#[test]
fn workspace_hero_can_leave_project_and_keep_the_restored_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let project = dir.path().canonicalize().unwrap().join("Orchard");
    fs::create_dir(&project).unwrap();
    let state = json!({"active_thread_id":"new","threads":[{
        "id":"new", "title":"New thread", "project_name":"Orchard",
        "project_path":project, "model_id":"codex/fixture", "messages":[]
    }]});
    fs::write(&path, state.to_string()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.node("hero-project").is_some());
    assert!(ui.input("draft", Input::Edit("Keep this draft 🍊".into())));
    save(&mut ui);
    drop(ui);
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(
        ui.input("hero-clear-project", Input::Activate),
        "cold project chat is missing Start without a project"
    );
    assert_eq!(ui.model().current, "new");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("choose").is_some());
    assert_eq!(draft(&ui), "Keep this draft 🍊");
    save(&mut ui);
    drop(ui);
    let ui = window(dir.path(), &path).unwrap();
    assert_eq!(ui.model().current, "new");
    assert!(ui.node("choose").is_some());
    assert_eq!(draft(&ui), "Keep this draft 🍊");
}

#[test]
fn workspace_hero_picker_is_anchored_filtered_and_keeps_project_identity() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, workspace().to_string()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    let anchor = ui.node("hero-project").unwrap().bounds;
    assert!(ui.input("hero-project", Input::Activate));
    let bounds = ui.dialog_bounds().unwrap();
    assert_eq!(
        bounds.width, 264.,
        "project heading should open the compact project menu"
    );
    assert_eq!(bounds.x, anchor.x);
    assert_eq!(bounds.y, anchor.y + anchor.height + 4.);
    assert_eq!(ui.take_focus(), Some("project-filter"));
    assert!(ui.input("project-filter", Input::Edit("nickname be".into())));
    assert!(ui.input("project-filter", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    let current = ui.model().current.clone();
    assert_eq!(current, "gamma");
    assert_eq!(
        ui.model().project_name(&ui.model().threads[&current]),
        "beta"
    );
    assert_eq!(draft(&ui), "unsent");
    assert!(ui.input("hero-project", Input::Activate));
    assert!(ui.input("project-filter", Input::Activate));
    assert!(ui.node("browse-project").is_some());
    assert!(ui.input("cancel-project", Input::Activate));
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.node("browse-project").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(draft(&ui), "unsent");
}

#[test]
fn workspace_hero_groups_restore_their_expansion_and_reject_filtered_or_stale_actions() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    fs::write(&path, workspace().to_string()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    identify(&mut ui);
    let gamma = key(&ui, "gamma");
    let menu = |ui: &Session<Sidebar>| {
        let Control::List { rows, .. } = &ui.node("projects").expect("project menu").control else {
            panic!("expected options")
        };
        rows.items()
            .iter()
            .map(|row| (row.id, row.label.to_string(), row.disclosure))
            .collect::<Vec<_>>()
    };
    for width in [1280., 680., 390.] {
        ui.resize(width, 640.);
        assert!(ui.input("hero-project", Input::Activate));
        let bounds = ui.dialog_bounds().unwrap();
        assert!(bounds.x >= 8. && bounds.x + bounds.width <= width - 8.);
        let rows = menu(&ui);
        assert_eq!(rows[1].1, "Beta nickname");
        assert_eq!(rows[1].2, Some(false));
        assert!(ui.input("projects", Input::Open(rows[1].0)));
        let expanded = menu(&ui);
        assert_eq!(expanded[1].2, Some(true));
        assert_eq!(expanded[2].1, "Beta nickname");
        assert_eq!(expanded[3].1, "Alpha nickname");
        assert!(ui.input("project-filter", Input::Edit("alpha".into())));
        assert_eq!(menu(&ui), [expanded[3].clone()]);
        ui.dispatch(crate::Action::HeroChoice(expanded[2].0));
        assert!(ui.dialog_bounds().is_some());
        assert!(ui.input("project-filter", Input::Edit(String::new())));
        assert_eq!(menu(&ui), expanded);
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.model().current, "gamma");
    }
    ui.resize(1280., 640.);
    open_thread(&mut ui, "beta");
    ui.dispatch(crate::Action::HeroClear(gamma));
    assert_eq!(ui.model().project_name(&ui.model().threads["beta"]), "beta");
    let second = window(dir.path(), &path).unwrap();
    assert!(second.model().live.as_ref().unwrap().read_only_store());
    assert!(second.node("hero-clear-project").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn projects_picker_scratch_opens_a_separate_chat_without_moving_the_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let sent = Sent::default();
    let mut ui = scratch_window(dir.path(), &sent);
    let origin = ui.model().current.clone();
    assert!(ui.input("draft", Input::Edit("keep my text".into())));
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(
        ui.input("new-scratch-chat", Input::Activate),
        "missing scratch option in project picker"
    );
    finish_jobs(&mut ui);
    let model = ui.model();
    assert!(model.picker.is_none());
    assert_ne!(model.current, origin);
    assert!(model.threads[&model.current].is_scratch());
    assert_eq!(model.threads[&origin].draft, "keep my text");
    assert!(model.threads[&model.current].draft.is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn projects_picker_reserves_space_for_wide_project_titles() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let widths = |name: &str| {
        let project = dir.path().canonicalize().unwrap().join(name);
        fs::create_dir(&project).unwrap();
        let state = json!({"active_thread_id":"new","threads":[{
            "id":"new", "title":"New thread", "project_name":name,
            "project_path":project, "model_id":"codex/fixture", "messages":[]
        }]});
        fs::write(&path, state.to_string()).unwrap();
        let ui = window(dir.path(), &path).unwrap();
        (
            ui.node("hero-project").unwrap().bounds.width,
            ui.node("project-crumb").unwrap().bounds.width,
        )
    };
    let single = widths("Café A");
    let wide = widths("Café 🍊");
    assert!(
        wide.0 > single.0 && wide.1 > single.1,
        "wide project names lost their last glyph"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_project_icon_changes_one_checkout_and_survives_restart_and_reset() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let mut data = workspace();
    data["project_defaults"] = json!({
        "/alpha":{"permissions":"plan","future":{"flag":42},"artwork":{"emoji":"🥝"}},
        "/beta":{"artwork":{"emoji":"🌱"}}
    });
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(dir.path(), &path).unwrap();
    select_project(&mut ui, "/alpha");
    assert!(ui.input("settings-project-name", Input::Edit("unsaved".into())));
    assert!(
        ui.input("choose-project-emoji", Input::Activate),
        "Project settings need an icon chooser for the selected checkout"
    );
    assert_eq!(ui.take_focus(), Some("custom-project-emoji"));
    assert!(ui.input("custom-project-emoji", Input::Edit("two".into())));
    assert!(ui.input("apply-project-emoji", Input::Activate));
    assert_eq!(
        ui.node("project-icon-error").unwrap().control.name(),
        "Choose one emoji or symbol."
    );
    assert!(ui.input("custom-project-emoji", Input::Edit("  👩🏽‍💻 ".into())));
    assert!(ui.input("custom-project-emoji", Input::Activate));
    assert_eq!(ui.take_focus(), Some("choose-project-emoji"));
    assert!(ui.node("custom-project-emoji").is_none());
    assert!(
        matches!(&ui.node("settings-project-name").unwrap().control,Control::Field{value,..} if value.as_str()=="unsaved")
    );
    assert_eq!(
        ui.model().project_marks.folder("/alpha").unwrap().text,
        "👩🏽‍💻"
    );
    assert_eq!(ui.model().project_marks.folder("/beta").unwrap().text, "🌱");
    save(&mut ui);
    drop(ui);
    data["project_defaults"]["/alpha"]["artwork"] = json!({"emoji":"👩🏽‍💻"});
    assert_eq!(read(&path)["project_defaults"], data["project_defaults"]);
    let mut ui = window(dir.path(), &path).unwrap();
    assert_eq!(
        ui.model().project_marks.folder("/alpha").unwrap().text,
        "👩🏽‍💻"
    );
    select_project(&mut ui, "/alpha");
    assert!(ui.input("choose-project-emoji", Input::Activate));
    assert!(ui.input("reset-project-icon", Input::Activate));
    assert_eq!(
        ui.model().project_marks.folder("/alpha").unwrap().text,
        "AL"
    );
    save(&mut ui);
    drop(ui);
    data["project_defaults"]["/alpha"]
        .as_object_mut()
        .unwrap()
        .remove("artwork");
    assert_eq!(read(&path)["project_defaults"], data["project_defaults"]);
}

#[cfg(target_os = "macos")]
#[test]
fn settings_projects_render_inherited_commands_once_and_edit_only_local_actions() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop-state.json");
    let mut data = workspace();
    data["project_actions"] = json!({"":[{"id":"shared","name":"Check environment","command":"echo environment"}],
       "/alpha":[{"id":"shared","name":"Check orchard","command":"echo synthetic"}]});
    fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = window(root.path(), &path).unwrap();
    select_project(&mut ui, "/alpha");
    for (width, height) in [(1280., 900.), (880., 760.)] {
        ui.resize(width, height);
        assert!(
            ui.node("settings-project-actions").is_none(),
            "Project actions must not duplicate the selected command in a separate table"
        );
        assert_eq!(
            ui.node("settings-environment-detail")
                .unwrap()
                .control
                .name(),
            "Environment action: echo environment"
        );
        assert_eq!(
            ui.node("settings-environment-run")
                .unwrap()
                .control
                .accessibility_label(),
            Some("Run Check environment")
        );
        assert!(ui.node("settings-environment-edit").is_none());
        assert_eq!(
            ui.node("settings-project-edit")
                .unwrap()
                .control
                .accessibility_label(),
            Some("Edit Check orchard")
        );
        assert!(ui.input("settings-project-edit", Input::Activate));
        assert!(
            matches!(&ui.node("script-command").unwrap().control,Control::Field{value,..} if value.as_str()=="echo synthetic")
        );
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("settings-project-edit"));
    }
    assert!(ui.take_requests().is_empty());
    assert_eq!(read(&path)["project_actions"], data["project_actions"]);
}

#[cfg(target_os = "macos")]
#[path = "project_commands.rs"]
mod project_commands;
