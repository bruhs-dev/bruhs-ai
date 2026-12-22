use super::*;
use peel::{Input, Session};

fn open(path: &Path, width: f64) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.to_owned());
    let mut ui = Session::new(model, width, 720.);
    assert!(matches!(ui.model().dock.library.status, Status::Closed));
    assert!(ui.take_requests().iter().all(|job| job.delay().is_some()));
    ui
}

fn launch(ui: &mut Session<Sidebar>, id: u64) {
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(id)));
    assert!(ui.node("library-loading").is_some());
}

fn finish(ui: &mut Session<Sidebar>) {
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
}

#[test]
fn library_launch_is_lazy_and_navigation_preserves_the_draft_and_original_source() {
    let data = bruhs_os::temp::tempdir().unwrap();
    let path = data.path().join("workspace.json");
    let bytes =
        br#"{"threads":[],"private":{"unknown":"untouched"},"people_cache":{"records":[]}}"#;
    std::fs::write(&path, bytes).unwrap();
    let mut ui = open(&path, 1280.);
    assert!(ui.input("draft", Input::Edit("leave this draft".into())));
    launch(&mut ui, 5);
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
    assert!(ui.input("knowledge-search", Input::Edit("orchard".into())));
    ui.resize(390., 720.);
    assert!(ui.node("knowledge-search").is_some());
    ui.resize(1280., 720.);
    assert!(ui.take_requests().is_empty());
    launch(&mut ui, 6);
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("people-search"));
    assert!(ui.node("knowledge-search").is_none());
    assert!(ui.input("library-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "leave this draft"
    );
    assert!(ui.take_requests().is_empty());
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn library_close_and_reopen_suppress_late_results_and_refresh_bad_input() {
    let data = bruhs_os::temp::tempdir().unwrap();
    let path = data.path().join("workspace.json");
    std::fs::write(&path, b"{}").unwrap();
    let mut ui = open(&path, 390.);
    launch(&mut ui, 5);
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("library-chat", Input::Activate));
    ui.resize(1280., 720.);
    std::fs::write(&path, b"invalid workspace").unwrap();
    launch(&mut ui, 5);
    assert!(!ui.complete(stale));
    finish(&mut ui);
    assert!(ui.node("library-error").is_some());
    assert_eq!(ui.take_focus(), Some("library-reload"));
    std::fs::write(&path, b"{}").unwrap();
    assert!(ui.input("library-reload", Input::Activate));
    assert!(!ui.input("library-reload", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("knowledge-search").is_some());
}

#[test]
fn library_completion_cannot_request_focus_behind_the_app_picker() {
    let data = bruhs_os::temp::tempdir().unwrap();
    let path = data.path().join("workspace.json");
    let mut ui = open(&path, 1280.);
    launch(&mut ui, 6);
    assert!(ui.input("apps", Input::Activate));
    assert_eq!(ui.take_focus(), Some("apps-list"));
    finish(&mut ui);
    assert!(ui.node("apps-list").is_some());
    assert_eq!(ui.take_focus(), None);
    assert!(ui.input("apps-list", Input::Cancel));
    assert!(ui.node("people-search").is_some());
}

pub(super) fn editable(path: &Path) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.to_owned());
    model.dock.library.writable = true;
    let mut ui = Session::new(model, 1240., 780.);
    ui.take_requests();
    launch(&mut ui, 5);
    finish(&mut ui);
    ui
}

fn value(ui: &Session<Sidebar>, key: Key) -> &str {
    match &ui.node(key).unwrap().control {
        peel::Control::Editor { value, .. } | peel::Control::Field { value, .. } => value,
        _ => panic!("expected an editor for {key}"),
    }
}

#[test]
fn library_read_only_import_does_not_allow_editing_even_after_navigation() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut ui = open(&path, 1200.);
    launch(&mut ui, 5);
    finish(&mut ui);
    assert!(ui.node("knowledge-new-source").is_none());
    assert!(ui.node("knowledge-folder").is_none());
    ui.dispatch(editor::new_note());
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.take_requests().is_empty());
    assert!(!path.exists());
}

#[test]
fn library_edit_before_save_and_discard_keep_disk_unchanged() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-new-document", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-title"));
    assert!(ui.input("knowledge-title", Input::Edit("Field notes".into())));
    ui.resize(350., 480.);
    assert!(ui.input("knowledge-body", Input::Edit("Line 🍊\nMore".into())));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("knowledge-resume"));
    assert!(ui.dismiss_dialog());
    assert_eq!(value(&ui, "knowledge-body"), "Line 🍊\nMore");
    assert_eq!(value(&ui, "knowledge-title"), "Field notes");
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert!(ui.input("knowledge-discard", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
    assert!(ui.take_requests().is_empty());
    assert!(!path.exists());
}

#[test]
fn library_write_is_single_flight_and_reopens_new_record_past_stale_filters() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Edit("no matches".into())));
    assert!(ui.input("knowledge-new-source", Input::Activate));
    assert_eq!(
        ui.node("knowledge-save").unwrap().control.name(),
        "Save clip"
    );
    assert!(ui.input("knowledge-save", Input::Activate));
    assert_eq!(ui.take_focus(), Some("clip-title"));
    assert!(ui.node("knowledge-edit-error").is_some());
    for (key, text) in [
        ("clip-title", " Orchard "),
        ("clip-url", "https://orchard.invalid"),
        ("clip-excerpt", "Round trip 🍊"),
    ] {
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    let save = peel::Shortcut::character('s', false, false);
    assert!(ui.shortcut(save, Some("clip-excerpt")));
    assert!(!ui.shortcut(save, None));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("knowledge-saving").is_some());
    assert!(!path.exists());
    finish(&mut ui);
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some("clip-title"));
        assert!(ui.dialog_bounds().is_none());
    } else {
        assert_eq!(ui.take_focus(), Some("knowledge-detail"));
        assert!(ui.input("knowledge-edit", Input::Activate));
    }
    assert_eq!(value(&ui, "clip-title"), "Orchard");
    assert_eq!(
        ui.node("knowledge-save").unwrap().control.name(),
        "Save source"
    );
    assert!(!ui.input("knowledge-save", Input::Activate));
    assert_eq!(value(&ui, "clip-excerpt"), "Round trip 🍊");
    assert!(ui.input("clip-author", Input::Edit("Orion".into())));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(saved["source_clips"].as_array().unwrap().len(), 1);
    assert_eq!(saved["source_clips"][0]["author"], "Orion");
}

#[test]
fn library_save_conflict_keeps_both_edits_visible_to_their_owners() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-new-document", Input::Activate));
    assert!(ui.input("knowledge-body", Input::Edit("First".into())));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("knowledge-edit", Input::Activate));
    assert!(!ui.input("knowledge-save", Input::Activate));
    assert!(ui.input("knowledge-body", Input::Edit("My changes".into())));
    let lock = bruhs_os::state_file::acquire_lock(&path).unwrap();
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    drop(lock);
    assert!(ui
        .node("knowledge-edit-error")
        .unwrap()
        .control
        .name()
        .contains("busy"));
    assert_eq!(value(&ui, "knowledge-body"), "My changes");
    let mut data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    data["knowledge_documents"][0]["body_markdown"] = "Another change".into();
    let changed = serde_json::to_vec(&data).unwrap();
    std::fs::write(&path, &changed).unwrap();
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert!(ui
        .node("knowledge-edit-error")
        .unwrap()
        .control
        .name()
        .contains("Changed"));
    assert_eq!(value(&ui, "knowledge-body"), "My changes");
    assert_eq!(std::fs::read(&path).unwrap(), changed);
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert!(ui.input("knowledge-discard", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-detail"));
}

#[test]
fn knowledge_links_cancel_obsolete_reads_and_keep_a_failed_load_read_only() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let original = serde_json::to_vec(&serde_json::json!({
        "threads": [],
        "knowledge_documents": [KnowledgeDocument::new("Garden", "Plan", 1)],
    }))
    .unwrap();
    std::fs::write(&path, &original).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-list", Input::Open(0)));
    assert!(ui.input("knowledge-links", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-cancel"));
    assert!(!ui.input("knowledge-save", Input::Activate));
    let old = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-detail"));
    std::fs::write(&path, b"{").unwrap();
    assert!(ui.input("knowledge-links", Input::Activate));
    assert!(!ui.complete(old));
    finish(&mut ui);
    assert!(ui.node("knowledge-edit-error").is_some());
    assert!(ui.node("citation-search").is_none());
    assert!(!ui.input("knowledge-save", Input::Activate));
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert_eq!(std::fs::read(&path).unwrap(), b"{");
    std::fs::write(&path, &original).unwrap();
    assert!(ui.input("knowledge-links", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("citation-search"));
    assert!(ui.node("citation-sources").is_none());
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert_eq!(std::fs::read(&path).unwrap(), original);
}

mod files;

#[test]
fn people_live_record_protects_the_draft_and_retains_the_selected_person_on_save() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let person = PersonProfile::new("Riley");
    let mut relationship = bruhs_models::RelationshipProfile::new(&person.id, 1);
    relationship.role = "Editor".into();
    let mut data = serde_json::json!({
        "threads": [],
        "people_cache": {"records":[person]},
        "relationships":[relationship],
        "private": {"keep": 42}
    });
    let write = |workspace: &serde_json::Value| {
        std::fs::write(&path, serde_json::to_vec(&workspace).unwrap()).unwrap();
    };
    write(&data);
    let mut ui = editable(&path);
    launch(&mut ui, 6);
    finish(&mut ui);
    assert!(ui.input("people-list", Input::Down));
    assert!(ui.input("people-list", Input::Activate));
    assert!(ui.input("people-contact", Input::Activate));
    assert_eq!(value(&ui, "contact-role"), "Editor");
    assert!(ui.input("contact-role", Input::Edit("Writer".into())));
    ui.resize(390., 580.);
    data["relationships"][0]["role"] = "Designer".into();
    write(&data);
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("knowledge-edit-error").is_some());
    assert_eq!(value(&ui, "contact-role"), "Writer");
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-resume"));
    assert!(ui.input("knowledge-resume", Input::Activate));
    assert_eq!(value(&ui, "contact-role"), "Writer");
    assert!(ui.input("contact-role", Input::Edit("Editor".into())));
    assert!(ui.input(
        "contact-email",
        Input::Edit("person@example.invalid".into())
    ));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("people-back"));
    assert!(ui.input("people-contact", Input::Activate));
    assert_eq!(value(&ui, "contact-role"), "Designer");
    assert_eq!(value(&ui, "contact-email"), "person@example.invalid");
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some("people-profile"));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["private"], data["private"]);
    assert_eq!(saved["people_cache"], data["people_cache"]);
    let mut readonly = open(&path, 390.);
    launch(&mut readonly, 6);
    finish(&mut readonly);
    assert!(readonly.input("people-list", Input::Down));
    assert!(readonly.input("people-list", Input::Activate));
    assert!(readonly.node("people-contact").is_none());
    assert!(readonly.node("people-timeline").is_none());
    readonly.dispatch(edit(Edit::Editor(editor::Command::ShowContact)));
    assert!(readonly.node("contact-role").is_none());
}

mod linked;

#[test]
fn apple_palette_library_pages_restore_search_focus_and_preserve_the_draft() {
    let data = bruhs_os::temp::tempdir().unwrap();
    let path = data.path().join("workspace.json");
    std::fs::write(&path, b"{}").unwrap();
    let mut ui = open(&path, 1280.);
    assert!(ui.input("draft", Input::Edit("Keep 🍊".into())));
    for (query, key, back) in [
        ("Knowledge", "knowledge-search", "library-chat"),
        ("People", "people-search", "library-chat"),
        ("Life", "life-chat", "life-chat"),
    ] {
        assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some("draft")));
        assert_eq!(ui.take_focus(), Some("command-query"));
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing palette destination {query}"
        );
        finish(&mut ui);
        assert!(ui.node(key).is_some(), "{query}");
        if query != "Life" {
            assert_eq!(ui.take_focus(), Some(key));
        }
        assert!(ui.input(back, Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert_eq!(ui.model().threads[&ui.model().current].draft, "Keep 🍊");
        ui.resize(650., 720.);
    }
}

#[test]
fn apple_palette_create_document_and_web_clip_use_the_workspace_editor() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.clone());
    model.dock.library.writable = true;
    let mut ui = Session::new(model, 1280., 760.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    let palette = peel::Shortcut::character('k', false, false);
    assert!(ui.shortcut(palette, Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Knowledge".into())));
    let peel::Control::List { rows, .. } = &ui.node("command-results").unwrap().control else {
        panic!("missing Knowledge palette results")
    };
    let labels = rows
        .items()
        .iter()
        .map(|item| item.label.as_ref())
        .collect::<Vec<_>>();
    assert_eq!(
        labels,
        ["Knowledge", "New document", "Save web clip"],
        "missing Knowledge creation actions"
    );
    assert!(ui.input("command-query", Input::Down));
    assert!(ui.input("command-query", Input::Activate));
    assert!(ui.node("library-loading").is_some());
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("knowledge-title"));
    assert!(ui.input("knowledge-title", Input::Edit("Log".into())));
    assert!(ui.input("knowledge-body", Input::Edit("Field notes".into())));
    assert!(!ui.shortcut(palette, Some("knowledge-body")));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("knowledge-resume"));
    assert!(ui.dismiss_dialog());
    assert_eq!(value(&ui, "knowledge-body"), "Field notes");
    assert!(!path.exists());
    assert!(ui.shortcut(
        peel::Shortcut::character('s', false, false),
        Some("knowledge-body")
    ));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("knowledge-detail"));

    ui.resize(560., 720.);
    for cancel in [true, false] {
        assert!(ui.shortcut(palette, Some("knowledge-detail")));
        assert!(ui.input("command-query", Input::Edit("Save web clip".into())));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing palette action Save web clip"
        );
        assert_eq!(ui.take_focus(), Some("clip-title"));
        if cancel {
            assert!(ui.dismiss_dialog());
            assert_eq!(ui.take_focus(), Some("knowledge-detail"));
        }
    }
    assert!(ui.input("clip-title", Input::Edit("Forecast".into())));
    assert!(ui.input("clip-url", Input::Edit("https://forecast.invalid".into())));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert_eq!(
        ui.take_focus(),
        Some(if cfg!(target_os = "macos") {
            "clip-title"
        } else {
            "knowledge-detail"
        })
    );
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        saved["knowledge_documents"][0]["body_markdown"],
        "Field notes"
    );
    assert_eq!(saved["source_clips"][0]["title"], "Forecast");
    assert!(ui.input("library-chat", Input::Activate));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "keep 🍊");
}

#[test]
fn apple_palette_create_knowledge_requires_write_access_and_a_good_read() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let palette = peel::Shortcut::character('k', false, false);
    let unavailable = |ui: &mut Session<Sidebar>, focus| {
        assert!(ui.shortcut(palette, Some(focus)));
        for query in ["New document", "Save web clip"] {
            assert!(ui.input("command-query", Input::Edit(query.into())));
            assert!(ui.node("command-empty").is_some());
            assert!(!ui.input("command-query", Input::Activate));
        }
        assert!(ui.input("command-query", Input::Cancel));
        assert_eq!(ui.take_focus(), Some(focus));
    };
    unavailable(&mut open(&path, 1180.), "draft");
    let mut model = Sidebar::fixture();
    model.dock.library.writable = true;
    let mut ui = Session::new(model, 1280., 760.);
    unavailable(&mut ui, "draft");
    assert!(!path.exists());

    let mut ui = editable(&path);
    assert!(ui.input("library-chat", Input::Activate));
    std::fs::write(&path, b"bad data").unwrap();
    assert!(ui.shortcut(palette, Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Save web clip".into())));
    assert!(ui.input("command-query", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("library-reload"));
    assert!(ui.node("library-error").is_some());
    unavailable(&mut ui, "library-reload");
    assert_eq!(std::fs::read(&path).unwrap(), b"bad data");
    std::fs::write(&path, b"{}").unwrap();
    assert!(ui.input("library-reload", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
    assert!(ui.dialog_bounds().is_none());
}

#[test]
fn apple_palette_create_knowledge_drops_obsolete_requests_and_respects_an_open_dialog() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut ui = editable(&path);
    let palette = peel::Shortcut::character('k', false, false);
    let create = |ui: &mut Session<Sidebar>, query: &str| {
        assert!(ui.input("library-chat", Input::Activate));
        assert!(ui.shortcut(palette, Some("draft")));
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(ui.input("command-query", Input::Activate));
        assert!(ui.node("library-loading").is_some());
    };
    create(&mut ui, "New document");
    let obsolete = ui.take_requests().pop().unwrap().run().unwrap();
    create(&mut ui, "Save web clip");
    assert!(!ui.complete(obsolete));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("clip-title"));
    assert!(ui.dismiss_dialog());

    create(&mut ui, "New document");
    assert!(ui.shortcut(palette, Some("library-chat")));
    assert_eq!(ui.take_focus(), Some("command-query"));
    finish(&mut ui);
    assert!(ui.node("command-query").is_some());
    assert!(ui.input("command-query", Input::Cancel));
    assert!(ui.dialog_bounds().is_none());
    assert!(!path.exists());
}

#[test]
fn global_capture_shortcut_saves_a_linked_backlog_task_without_touching_chat() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    std::fs::write(&path, br#"{"threads":[]}"#).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    app.dock.library.writable = true;
    let mut ui = Session::new(app, 920., 720.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("keep this".into())));
    assert!(
        ui.shortcut(peel::Shortcut::character(' ', true, false), Some("draft")),
        "Global Capture is missing from the writable workspace"
    );
    assert_eq!(ui.take_focus(), Some("capture-text"));
    assert!(ui.input("capture-text", Input::Edit("Check logs\nFirst pass".into())));
    assert!(ui.input("capture-save", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(ui.model().threads[&ui.model().current].draft, "keep this");
    let disk: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let task = &ui.model().dock.board.items[0];
    assert_eq!(task.status, "backlog");
    assert_eq!(task.title, "Check logs");
    assert_eq!(task.description.as_deref(), Some("First pass"));
    assert_eq!(disk["captures"][0]["target_id"], task.id);
    assert_eq!(disk["work_items"][0]["id"], task.id);
}

#[test]
fn local_inbox_palette_import_opens_a_saved_conversation_without_a_mail_service() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("desktop.json");
    std::fs::write(&path, br#"{"threads":[]}"#).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    app.dock.library.writable = true;
    let mut ui = Session::new(app, 1120., 750.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("keep this".into())));
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Import conversation".into())));
    assert!(
        ui.input("command-query", Input::Activate),
        "Import conversation is missing from the writable workspace"
    );
    assert_eq!(ui.take_focus(), Some("local-from"));
    assert!(ui.input("local-from", Input::Edit("Avery".into())));
    assert!(ui.input("local-subject", Input::Edit("Inspection".into())));
    assert!(ui.input("local-body", Input::Edit("Are we ready?".into())));
    assert!(ui.input("local-import-save", Input::Activate));
    let jobs = ui.take_requests();
    assert!(!jobs.is_empty());
    for job in jobs {
        if let Some(result) = job.run() {
            ui.complete(result);
        }
    }
    assert!(ui.node("local-reply").is_some());
    let disk: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        disk["inbox_conversations"][0]["messages"][0]["body"],
        "Are we ready?"
    );
    assert!(ui.input("local-back", Input::Activate));
    assert!(ui.node("local-threads").is_some());
    assert_eq!(ui.model().threads[&ui.model().current].draft, "keep this");
}

#[test]
fn knowledge_document_status_and_linked_revision_survive_a_busy_retry() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut index = KnowledgeDocument::new("Orchard", "Planning", 3);
    index.tags = vec!["spring".into()];
    let mut doc = KnowledgeDocument::new("Citrus", "Grafting", 1);
    doc.links.push(bruhs_models::KnowledgeLink {
        kind: bruhs_models::KnowledgeLinkKind::Document,
        target_id: index.id.clone(),
        label: index.title.clone(),
    });
    let bytes =
        serde_json::to_vec(&serde_json::json!({"knowledge_documents":[index,doc]})).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Edit("#spring".into())));
    assert!(ui.input("knowledge-search", Input::Activate));
    assert!(ui.input("knowledge-edit", Input::Activate));
    assert!(
        ui.node("knowledge-save-line").is_some(),
        "The Knowledge editor does not distinguish saved and unsaved changes"
    );
    let status = |ui: &Session<Sidebar>| {
        ui.node("knowledge-save-line")
            .unwrap()
            .control
            .name()
            .to_owned()
    };
    assert_eq!(status(&ui), "Saved locally");
    assert!(ui.input("knowledge-cancel", Input::Activate));
    assert!(ui.input("knowledge-backlinks", Input::Activate));
    assert!(ui.input("knowledge-related-search", Input::Activate));
    assert!(ui.input("knowledge-edit", Input::Activate));
    assert_eq!(value(&ui, "knowledge-body"), "Grafting");
    assert!(ui.input("knowledge-body", Input::Edit("Cuttings 🍊".into())));
    assert_eq!(status(&ui), "Unsaved changes");
    let lock = bruhs_os::state_file::acquire_lock(&path).unwrap();
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    drop(lock);
    assert_eq!(value(&ui, "knowledge-body"), "Cuttings 🍊");
    assert!(ui
        .node("knowledge-edit-error")
        .unwrap()
        .control
        .name()
        .contains("busy"));
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(ui.shortcut(
        peel::Shortcut::character('s', false, false),
        Some("knowledge-body")
    ));
    finish(&mut ui);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved["knowledge_documents"][1]["versions"][0]["body_markdown"],
        "Grafting"
    );
    assert_eq!(
        saved["knowledge_documents"][1]["body_markdown"],
        "Cuttings 🍊"
    );
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-detail"));
    assert_eq!(value(&ui, "knowledge-search"), "#spring");
    assert!(ui.input("knowledge-edit", Input::Activate));
    assert_eq!(value(&ui, "knowledge-title"), "Orchard");
}

#[cfg(target_os = "macos")]
#[test]
fn apple_knowledge_reopens_the_typed_selection_using_current_workspace_data() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut clip =
        bruhs_models::SourceClip::new("Weather", "https://forecast.invalid", "Mild overnight", 4);
    let mut doc = bruhs_models::KnowledgeDocument::new("Forecast", "Unrelated document", 1);
    doc.id.clone_from(&clip.id);
    let save = |clips: &[bruhs_models::SourceClip]| {
        let data =
            serde_json::json!({"threads":[],"knowledge_documents":[doc],"source_clips":clips});
        std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    };
    save(std::slice::from_ref(&clip));
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-sources", Input::Activate));
    assert!(ui.input("knowledge-search", Input::Edit("forecast".into())));
    assert!(ui.input("knowledge-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("clip-title"));
    assert!(ui.input("library-chat", Input::Activate));
    let old = clip.id.clone();
    clip =
        bruhs_models::SourceClip::new("Weather", "https://forecast.invalid", "Snow overnight", 5);
    clip.id = old;
    let newer =
        bruhs_models::SourceClip::new("Another forecast", "https://other.invalid", "Wrong row", 9);
    save(&[newer, clip]);
    launch(&mut ui, 5);
    finish(&mut ui);
    assert_eq!(
        value(&ui, "knowledge-search"),
        "forecast",
        "Reopening Knowledge dropped the previous search"
    );
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
    assert!(ui.node("knowledge-detail").is_none());
    assert!(ui.input("knowledge-search", Input::Activate));
    assert_eq!(value(&ui, "clip-excerpt"), "Snow overnight");
    assert!(ui.input("library-chat", Input::Activate));
    save(&[]);
    launch(&mut ui, 5);
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
    assert!(ui.node("knowledge-detail").is_none());
    assert_eq!(
        ui.node("knowledge-sources-count").unwrap().control.name(),
        "0"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn apple_knowledge_opens_only_an_explicit_current_web_source() {
    use crate::panel::{Backend, Page as PanelPage, Read, Snapshot};
    use std::{future::Future, pin::Pin, sync::Mutex};
    #[derive(Default)]
    struct Links(Mutex<Vec<String>>);
    impl Backend for Links {
        fn read(&self, _: &str, _: Read) -> Result<PanelPage, String> {
            unreachable!()
        }
        fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
            Box::pin(std::future::pending())
        }
        fn stop(&self, _: &str) -> Result<(), String> {
            unreachable!()
        }
        fn dismiss(&self, _: &str) -> Result<(), String> {
            unreachable!()
        }
        fn open_preview(&self, url: &str) -> Result<(), String> {
            let mut opened = self.0.lock().unwrap();
            opened.push(url.into());
            if opened.len() != 2 {
                Err("private service error".into())
            } else {
                Ok(())
            }
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let url = "https://forecast.invalid/spring?q=orchard#details";
    let clips = [
        ("Forecast", url),
        ("Invalid", "file:///etc/hosts"),
        ("Credentials", "https://name:pass@forecast.invalid/"),
    ]
    .map(|(title, link)| bruhs_models::SourceClip::new(title, link, "Local report", 3));
    let data = serde_json::to_vec(&serde_json::json!({"threads":[],"source_clips":clips})).unwrap();
    std::fs::write(&path, &data).unwrap();
    let service = Arc::new(Links::default());
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.clone());
    model.panel.service = Some(service.clone());
    let mut ui = Session::new(model, 1140., 730.);
    ui.take_requests();
    launch(&mut ui, 5);
    finish(&mut ui);
    let show = |ui: &mut Session<Sidebar>, query: &str| {
        assert!(ui.input("knowledge-search", Input::Edit(query.into())));
        assert!(ui.input("knowledge-search", Input::Activate));
        assert!(ui.node("knowledge-detail").is_some());
    };
    show(&mut ui, "orchard");
    assert!(service.0.lock().unwrap().is_empty());
    assert!(
        ui.input("knowledge-original", Input::Activate),
        "A saved web clip needs Open original"
    );
    finish(&mut ui);
    assert_eq!(
        ui.node("knowledge-open-error").unwrap().control.name(),
        "Couldn’t open the original link."
    );
    assert!(ui.input("knowledge-original", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("knowledge-open-error").is_none());
    assert!(ui.input("knowledge-original", Input::Activate));
    let pending = ui.take_requests().pop().unwrap();
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(value(&ui, "knowledge-search"), "orchard");
    assert!(ui.input("knowledge-search", Input::Activate));
    assert!(ui.node("knowledge-detail").is_some());
    assert!(ui.complete(pending.run().unwrap()));
    assert!(ui.node("knowledge-open-error").is_none());
    assert_eq!(*service.0.lock().unwrap(), [url, url, url]);
    for query in ["etc/hosts", "Credentials"] {
        assert!(ui.input("knowledge-back", Input::Activate));
        show(&mut ui, query);
        assert!(ui.node("knowledge-original").is_none());
    }
    assert!(ui.take_requests().is_empty());
    assert_eq!(std::fs::read(path).unwrap(), data);
}

#[cfg(target_os = "macos")]
#[test]
fn saved_clip_page_edits_the_typed_record_inline_and_can_save_again() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let clip =
        bruhs_models::SourceClip::new("Weather", "https://forecast.invalid", "Mild overnight", 4);
    let other = bruhs_models::SourceClip::new("Weather", "https://second.invalid", "Different", 6);
    let mut doc = bruhs_models::KnowledgeDocument::new("Weather", "Different document", 1);
    doc.id.clone_from(&clip.id);
    let mut data =
        serde_json::json!({"threads":[],"source_clips":[other,clip],"knowledge_documents":[doc]});
    data["source_clips"][1]["extension"] = serde_json::json!({"retain": true});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Edit("forecast.invalid".into())));
    assert!(ui.input("knowledge-search", Input::Activate));
    assert!(
        ui.node("clip-title").is_some() && !ui.model().dock.open(),
        "Opening a saved source still required a separate Edit dialog"
    );
    assert_eq!(ui.take_focus(), Some("clip-title"));
    assert_eq!(value(&ui, "clip-excerpt"), "Mild overnight");
    assert!(!ui.input("knowledge-save", Input::Activate));
    for (key, text) in [
        ("clip-source-name", "Journal"),
        ("clip-author", "Farmer"),
        ("clip-published", "Today"),
        ("clip-tags", "sky, soil"),
        ("clip-excerpt", "Sunny"),
    ] {
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    assert!(ui.dialog_bounds().is_none());
    let peel::Control::Button { action, .. } = &ui.node("knowledge-save").unwrap().control else {
        panic!("missing source save")
    };
    let stale = action.clone();
    assert!(ui.shortcut(
        peel::Shortcut::character('s', false, false),
        Some("clip-excerpt")
    ));
    finish(&mut ui);
    assert_eq!(value(&ui, "clip-author"), "Farmer");
    assert_eq!(value(&ui, "clip-excerpt"), "Sunny");
    assert!(ui.input("clip-title", Input::Edit("Forecast".into())));
    ui.dispatch(stale);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(value(&ui, "knowledge-search"), "forecast.invalid");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(saved["knowledge_documents"], data["knowledge_documents"]);
    assert_eq!(saved["source_clips"][0], data["source_clips"][0]);
    let result = &saved["source_clips"][1];
    assert_eq!(result["extension"], data["source_clips"][1]["extension"]);
    assert_eq!(result["id"], clip.id);
    assert_eq!(result["title"], "Forecast");
    assert_eq!(result["source_name"], "Journal");
    assert_eq!(result["published_on"], "Today");
    assert_eq!(result["author"], "Farmer");
    assert_eq!(result["tags"], serde_json::json!(["sky", "soil"]));
}

#[cfg(target_os = "macos")]
#[test]
fn saved_clip_page_ignores_a_previous_source_delete_confirmation() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let clips = ["One", "Two"]
        .map(|name| bruhs_models::SourceClip::new(name, "https://example.invalid", "Excerpt", 1));
    let data = serde_json::to_vec(&serde_json::json!({"threads":[],"source_clips":clips})).unwrap();
    std::fs::write(&path, &data).unwrap();
    let mut ui = editable(&path);
    let remove = |ui: &mut Session<Sidebar>, title: &str| {
        assert!(ui.input("knowledge-search", Input::Edit(title.into())));
        assert!(ui.input("knowledge-search", Input::Activate));
        assert!(ui.input("knowledge-delete", Input::Activate));
    };
    remove(&mut ui, "One");
    let peel::Control::Button { action, .. } =
        &ui.node("knowledge-confirm-delete").unwrap().control
    else {
        panic!("missing confirmation")
    };
    let stale = action.clone();
    assert!(ui.dismiss_dialog());
    assert!(ui.input("knowledge-back", Input::Activate));
    remove(&mut ui, "Two");
    ui.dispatch(stale);
    assert!(
        ui.take_requests().is_empty(),
        "A stale delete confirmation targeted a different saved source"
    );
    assert_eq!(std::fs::read(&path).unwrap(), data);
    assert!(ui.input("knowledge-confirm-delete", Input::Activate));
    finish(&mut ui);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(saved["source_clips"], serde_json::json!([clips[0]]));
}

#[cfg(target_os = "macos")]
#[test]
fn saved_clip_page_guards_dirty_navigation_and_preserves_conflicting_changes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let clip = bruhs_models::SourceClip::new("Weather", "https://forecast.invalid", "Mild", 4);
    let mut data = serde_json::json!({"threads":[],"source_clips":[clip]});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Activate));
    ui.resize(350., 380.);
    assert!(
        ui.input("clip-excerpt", Input::Edit("Draft".into())),
        "A saved excerpt was not editable directly"
    );
    assert!(!ui.input("library-chat", Input::Activate));
    assert!(!ui.input("knowledge-delete", Input::Activate));
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-resume", Input::Activate));
    assert_eq!(value(&ui, "clip-excerpt"), "Draft");
    data["source_clips"][0]["title"] = serde_json::json!("External change");
    let external = serde_json::to_vec(&data).unwrap();
    std::fs::write(&path, &external).unwrap();
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("knowledge-edit-error").is_some());
    assert_eq!(value(&ui, "clip-excerpt"), "Draft");
    assert_eq!(std::fs::read(&path).unwrap(), external);
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-discard", Input::Activate));
    assert!(ui.node("knowledge-search").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn saved_clip_page_receives_calendar_updates_without_allowing_stale_navigation() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let clip = bruhs_models::SourceClip::new("Forecast", "https://forecast.invalid", "Mild", 1);
    let bytes =
        serde_json::to_vec(&serde_json::json!({"threads":[],"source_clips":[clip]})).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Activate));
    if ui.node("clip-excerpt").is_none() {
        assert!(ui.input("knowledge-edit", Input::Activate));
    }
    assert!(ui.input("clip-excerpt", Input::Edit("New forecast".into())));
    let event = serde_json::from_value(serde_json::json!({
        "id":"appointment","title":"Visit","calendar_id":"primary:a","source":"google",
        "google_event_id":"visit","start_at_ms":100000,"end_at_ms":200000,
        "all_day":false,"created_at":0,"updated_at":110
    }))
    .unwrap();
    let update = inbox::CalendarUpdates {
        events: vec![bruhs_models::CalendarSyncEvent::EventUpserted {
            event: Box::new(event),
        }],
        unreadable: false,
    };
    ui.dispatch(action(Event::Inbox(inbox::Edit::Events(Some(Arc::new(
        update,
    ))))));
    assert_eq!(
        ui.model().dock.agenda.google_events.len(),
        1,
        "Editing a saved source dropped a calendar subscription update"
    );
    assert_eq!(ui.model().dock.agenda.google_events[0].id, "appointment");
    for navigation in [
        Action::Back,
        Action::Open(ui.model().threads[&ui.model().current].key),
        Action::Alert(crate::alerts::Event::Banner(ui.model().current.clone())),
        action(Event::OpenSearch),
        action(Event::Chat),
        action(Event::Apps),
        action(Event::Pick(6)),
        Action::NewThread {
            inherit_project: false,
        },
    ] {
        ui.dispatch(navigation);
        assert!(
            ui.node("clip-excerpt").is_some(),
            "Stale navigation abandoned unsaved source changes"
        );
        assert_eq!(value(&ui, "clip-excerpt"), "New forecast");
    }
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_nav_counts_saved_records_while_filtering_and_opening_a_source() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let clip = SourceClip::new("Weather", "https://forecast.invalid", "Mild", 4);
    let first = KnowledgeDocument::new("Garden", "Spring", 1);
    let second = KnowledgeDocument::new("Orchard", "Plans", 3);
    let data = serde_json::json!({"threads":[],"source_clips":[clip],"knowledge_documents":[first,second]});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Edit("forecast.invalid".into())));
    let totals = |ui: &Session<Sidebar>| {
        for (key, title, count) in [
            ("knowledge-all", "All", "3"),
            ("knowledge-documents", "Documents", "2"),
            ("knowledge-sources", "Sources", "1"),
        ] {
            let control = &ui.node(key).unwrap().control;
            assert_eq!(
                control.accessibility_label(),
                Some(format!("{title}, {count}").as_str()),
                "The Knowledge sidebar reported matches instead of saved totals"
            );
            let peel::Control::Button {
                style: Some(style), ..
            } = control
            else {
                panic!("sidebar style")
            };
            assert_eq!(style.trailing_caption.as_ref().unwrap().0, count);
        }
    };
    totals(&ui);
    assert_eq!(
        ui.node("knowledge-list").unwrap().control.name(),
        "Knowledge results, 0 documents · 1 source"
    );
    assert!(ui.input("knowledge-sources", Input::Activate));
    assert!(ui.input("knowledge-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("clip-title"));
    totals(&ui);
    assert!(ui.node("clip-title").unwrap().bounds.width <= 720.);
    assert!(ui.input("knowledge-all", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
    assert_eq!(value(&ui, "knowledge-search"), "forecast.invalid");
    let empty = serde_json::json!({"threads":[],"knowledge_documents":[first]});
    std::fs::write(&path, serde_json::to_vec(&empty).unwrap()).unwrap();
    assert!(ui.input("library-reload", Input::Activate));
    finish(&mut ui);
    assert_eq!(
        ui.node("knowledge-sources").unwrap().control.name(),
        "Sources"
    );
    assert!(ui
        .node("knowledge-sources")
        .unwrap()
        .control
        .accessibility_label()
        .is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_nav_project_picker_links_documents_without_retargeting_chat() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut doc = KnowledgeDocument::new("Plan", "Citrus", 1);
    doc.links.push(bruhs_models::KnowledgeLink {
        kind: bruhs_models::KnowledgeLinkKind::Project,
        target_id: "p".into(),
        label: "Former title".into(),
    });
    let mut other = KnowledgeDocument::new("Plan", "Unrelated", 3);
    other.links.push(bruhs_models::KnowledgeLink {
        kind: bruhs_models::KnowledgeLinkKind::Task,
        target_id: "p".into(),
        label: "Task".into(),
    });
    let data = serde_json::json!({"threads":[],"projects":[{"id":"p","name":"Grove"}],"knowledge_documents":[other,doc]});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.clone());
    model.dock.library.writable = true;
    let previous = model.threads[&model.current].project;
    model.projects = vec![crate::projects::Project {
        name: "Grove".into(),
        path: "/not-mounted/Grove".into(),
    }];
    model
        .dock
        .board
        .checkout_preferences()
        .entries
        .push(crate::dock::Checkout {
            path: "/not-mounted/Grove".into(),
            project_id: "p".into(),
            name: "Grove".into(),
            ..Default::default()
        });
    let mut ui = Session::new(model, 1280., 820.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("Leave my chat alone".into())));
    launch(&mut ui, 5);
    finish(&mut ui);
    assert!(
        ui.input("knowledge-folder", Input::Activate),
        "Knowledge had no workspace project picker"
    );
    assert_eq!(ui.take_focus(), Some("project-filter"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("knowledge-folder"));
    assert!(ui.input("knowledge-folder", Input::Activate));
    assert!(ui.input("projects", Input::Open(0)));
    assert_eq!(
        ui.node("knowledge-project-name").unwrap().control.name(),
        "Grove"
    );
    let peel::Control::List { rows, .. } = &ui.node("knowledge-project-docs").unwrap().control
    else {
        panic!("linked docs")
    };
    assert_eq!(rows.items().len(), 1);
    assert!(ui.input("knowledge-search", Input::Edit("Unrelated".into())));
    assert!(ui.input("knowledge-project-docs", Input::Activate));
    let peel::Control::Document { text, .. } = &ui.node("knowledge-detail").unwrap().control else {
        panic!("linked doc")
    };
    assert!(text.text().contains("Citrus"));
    ui.resize(540., 640.);
    assert!(ui.input("knowledge-project-menu", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-project-back"));
    assert!(ui.input("knowledge-project-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-project-menu"));
    assert!(ui.input("knowledge-project-menu", Input::Activate));
    assert!(ui.input("knowledge-project-new", Input::Activate));
    assert!(ui.input("knowledge-title", Input::Edit("Linked".into())));
    let mut removed = data.clone();
    removed["projects"] = serde_json::json!([]);
    let bytes = serde_json::to_vec(&removed).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("knowledge-edit-error").is_some());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(value(&ui, "knowledge-title"), "Linked");
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let linked = saved["knowledge_documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["title"] == "Linked")
        .unwrap();
    assert_eq!(
        linked["links"],
        serde_json::json!([{"kind":"project","target_id":"p","label":"Grove"}])
    );
    assert!(ui.input("library-chat", Input::Activate));
    assert_eq!(ui.model().threads[&ui.model().current].project, previous);
    assert_eq!(value(&ui, "draft"), "Leave my chat alone");
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_nav_compact_access_keeps_folder_selection_out_of_chat() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut ui = editable(&path);
    ui.resize(354., 390.);
    assert!(
        ui.input("knowledge-folder", Input::Activate),
        "Hiding the sidebar removed the Knowledge folder action"
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("knowledge-folder"));
    assert!(ui.input("knowledge-new-source", Input::Activate));
    assert!(ui.input("clip-title", Input::Edit("Draft".into())));
    assert!(!ui.input("knowledge-folder", Input::Activate));
    assert_eq!(value(&ui, "clip-title"), "Draft");
    assert!(!path.exists());
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_results_keep_document_cards_and_sources_in_one_keyboard_list() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut doc = KnowledgeDocument::new("Orchard plan", "Prune fruit trees", 8);
    let source = SourceClip::new("Weather", "https://forecast.invalid", "Mild overnight", 4);
    doc.id.clone_from(&source.id);
    doc.tags = vec!["spring".into()];
    let data =
        serde_json::json!({"threads":[],"knowledge_documents":[doc],"source_clips":[source]});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = editable(&path);
    let peel::Control::List { rows, .. } = &ui.node("knowledge-list").unwrap().control else {
        panic!("results")
    };
    assert_eq!(rows.items().len(), 2);
    assert!(
        rows.header_height_at(0) > 0 && rows.header_height_at(1) > 0,
        "The result list omitted document or source section headings"
    );
    assert!(rows.cell_height_at(0).unwrap() > rows.header_height_at(0) + 60);
    for (row, expected) in [
        (
            0,
            [
                "Documents, 1",
                "Open document Orchard plan",
                "Prune fruit trees",
                "#spring",
            ],
        ),
        (
            1,
            [
                "Sources, 1",
                "Open source Weather",
                "forecast.invalid",
                "Mild overnight",
            ],
        ),
    ] {
        let text = rows.items()[row].display_text(", ");
        for phrase in expected {
            assert!(text.contains(phrase), "{text} omitted {phrase}");
        }
    }
    let source_id = rows.items()[1].id;
    let wide_height = rows.cell_height_at(1).unwrap();
    assert!(ui.input("knowledge-search", Input::Down));
    ui.resize(354., 390.);
    let list = ui.node("knowledge-list").unwrap();
    assert_eq!(list.selected, Some(source_id));
    let peel::Control::List { rows, .. } = &list.control else {
        panic!("compact results")
    };
    assert!(rows.cell_height_at(1).unwrap() < wide_height);
    assert!(f64::from(rows.cell_height_at(1).unwrap()) <= list.bounds.height);
    assert!(ui.input("knowledge-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some("clip-title"));
    assert_eq!(value(&ui, "clip-title"), "Weather");
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-list"));
    assert_eq!(ui.node("knowledge-list").unwrap().selected, Some(source_id));
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_results_empty_sections_reflow_without_becoming_keyboard_stops() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let doc = KnowledgeDocument::new("Orchard", "Prune fruit trees", 8);
    let source = SourceClip::new("Weather", "https://forecast.invalid", "Mild overnight", 4);
    let data =
        serde_json::json!({"threads":[],"knowledge_documents":[doc],"source_clips":[source]});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Edit("fruit".into())));
    let empty = ui
        .node("knowledge-empty-sources")
        .expect("A document hit hid the empty Sources section");
    assert_eq!(empty.control.name(), "Save a web source to cite it later.");
    assert_eq!(
        ui.node("knowledge-sources-count").unwrap().control.name(),
        "0"
    );
    let list = ui.node("knowledge-list").unwrap().bounds;
    assert!(empty.bounds.y >= list.y + list.height);
    ui.resize(354., 390.);
    assert!(ui.input("knowledge-search", Input::Edit("forecast".into())));
    let docs = ui.node("knowledge-empty-documents").unwrap();
    assert_eq!(docs.control.name(), "No documents match yet.");
    let list = ui.node("knowledge-list").unwrap();
    assert!(docs.bounds.y + docs.bounds.height <= list.bounds.y);
    assert!(list.bounds.height >= 48.);
    let peel::Control::List { rows, .. } = &list.control else {
        panic!("results")
    };
    assert_eq!(rows.items().len(), 1);
    assert!(f64::from(rows.cell_height_at(0).unwrap()) <= list.bounds.height);
    assert!(ui.input("knowledge-search", Input::Activate));
    assert_eq!(value(&ui, "clip-title"), "Weather");
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-search", Input::Edit("no match".into())));
    assert!(ui.node("knowledge-list").is_none());
    for key in ["knowledge-empty-documents", "knowledge-empty-sources"] {
        let rect = ui.node(key).unwrap().bounds;
        assert!(rect.y >= 0. && rect.y + rect.height <= 390. && rect.height >= 20.);
    }
    assert!(ui.input("knowledge-documents", Input::Activate));
    assert!(ui.node("knowledge-empty-sources").is_none());
    assert!(ui.node("knowledge-empty-documents").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_results_counts_cover_all_pages_and_reject_old_page_actions() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let docs: Vec<_> = (0..27)
        .map(|n| {
            let mut doc = KnowledgeDocument::new(format!("Fruit {n}"), "Plan", n);
            if n != 0 {
                doc.tags = vec!["orchard".into()];
            }
            doc
        })
        .collect();
    let mut clip = SourceClip::new("Weather", "https://forecast.invalid", "Mild overnight", 4);
    clip.tags = vec!["orchard".into()];
    let data = serde_json::json!({"threads":[],"knowledge_documents":docs,"source_clips":[clip]});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Edit("#orchard".into())));
    let peel::Control::List { rows, .. } = &ui.node("knowledge-list").unwrap().control else {
        panic!("results")
    };
    assert_eq!(
        rows.items().len(),
        bruhs_models::logic::knowledge_library::PAGE_SIZE + 1
    );
    assert!(
        rows.items()[0].display_text(", ").contains("Documents, 26"),
        "The document section did not announce the filtered total across pages"
    );
    assert_eq!(rows.header_height_at(1), 0);
    let old = rows.items()[0].id;
    assert!(ui.input("knowledge-document-next", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-list"));
    ui.dispatch(edit(Edit::Knowledge(knowledge::Edit::Open(old))));
    assert!(ui.node("knowledge-detail").is_none());
    let list = ui.node("knowledge-list").unwrap();
    let peel::Control::List { rows, .. } = &list.control else {
        panic!("results")
    };
    assert_eq!(rows.items().len(), 3);
    assert_eq!(list.selected, Some(rows.items()[0].id));
    assert!(rows.items()[0].display_text(", ").contains("Documents, 26"));
    assert!(rows.items()[2].display_text(", ").contains("Sources, 1"));
}

#[cfg(target_os = "macos")]
#[test]
fn people_directory_enter_saves_one_pending_contact_and_resets_the_filter() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    std::fs::write(
        &path,
        r#"{"private":42,"people_cache":{"records":[],"future":17}}"#,
    )
    .unwrap();
    let mut ui = editable(&path);
    launch(&mut ui, 6);
    finish(&mut ui);
    assert!(ui.input("people-search", Input::Edit("other".into())));
    assert!(
        ui.input("people-create-name", Input::Edit("  Ren García  ".into())),
        "People has no inline contact name input"
    );
    assert!(ui.input("people-create-name", Input::Activate));
    assert!(!ui.input("people-create", Input::Activate));
    finish(&mut ui);
    assert_eq!(value(&ui, "people-create-name"), "");
    assert_eq!(value(&ui, "people-search"), "");
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let cache = &data["people_cache"];
    assert_eq!(data["private"], 42);
    assert_eq!(cache["future"], 17);
    assert_eq!(cache["records"].as_array().unwrap().len(), 1);
    assert_eq!(cache["records"][0]["display_name"], "Ren García");
    assert_eq!(
        cache["pending_creates"],
        serde_json::json!([cache["records"][0]["id"]])
    );
    assert!(ui.input("people-list", Input::Activate));
    let people = &ui.model().dock.library.people;
    assert_eq!(people.selected_person().unwrap().display_name, "Ren García");
    assert!(ui.node("people-retry").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn people_directory_blank_name_and_short_window_keep_drafts_and_reject_read_only_writes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    std::fs::write(&path, "{}").unwrap();
    let mut ui = editable(&path);
    launch(&mut ui, 6);
    finish(&mut ui);
    ui.resize(356., 388.);
    assert!(
        ui.input("people-create", Input::Activate),
        "Compact People has no Add person action"
    );
    assert_eq!(ui.take_focus(), Some("people-create-name"));
    assert_eq!(
        ui.node("people-create-status").unwrap().control.name(),
        bruhs_models::people_copy::CREATE_BLANK
    );
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("people-create-name", Input::Edit("In progress".into())));
    ui.resize(1240., 780.);
    launch(&mut ui, 5);
    finish(&mut ui);
    launch(&mut ui, 6);
    finish(&mut ui);
    assert_eq!(value(&ui, "people-create-name"), "In progress");
    let mut viewer = open(&path, 1280.);
    launch(&mut viewer, 6);
    finish(&mut viewer);
    assert!(viewer.node("people-create-name").is_none());
    assert!(!viewer.input("people-create", Input::Activate));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}");
}

#[cfg(target_os = "macos")]
#[test]
fn people_directory_pending_retry_rechecks_the_reviewed_identity_before_sync() {
    struct Offline;
    impl PeopleHost for Offline {
        fn change(
            &self,
            _: &PersonProfile,
            _: &PersonChange,
        ) -> Result<PersonProfile, &'static str> {
            panic!("Retry must not edit a person")
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let person = PersonProfile::new("Pending");
    let mut data =
        serde_json::json!({"people_cache":{"records":[person],"pending_creates":[person.id]}});
    std::fs::write(&path, data.to_string()).unwrap();
    let mut model = Sidebar::fixture();
    model.dock.library.source = Some(path.clone());
    model.dock.library.writable = true;
    model.dock.library.people_host = Some(Arc::new(Offline));
    let mut ui = Session::new(model, 1280., 720.);
    ui.take_requests();
    launch(&mut ui, 6);
    finish(&mut ui);
    assert!(ui.input("people-list", Input::Activate));
    assert!(ui.take_requests().is_empty());
    assert!(
        ui.input("people-retry", Input::Activate),
        "Pending People contact has no explicit retry"
    );
    data["people_cache"]["records"][0]["display_name"] = "Changed".into();
    std::fs::write(&path, data.to_string()).unwrap();
    finish(&mut ui);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), data.to_string());
    assert!(ui
        .node("people-create-status")
        .unwrap()
        .control
        .name()
        .contains("Refresh"));
}

#[cfg(target_os = "macos")]
#[test]
fn people_directory_short_mac_title_fits_with_the_window_buttons_and_paging() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let people: Vec<_> = (0..26).map(|_| PersonProfile::new("Example")).collect();
    std::fs::write(
        &path,
        serde_json::json!({"people_cache":{"records":people}}).to_string(),
    )
    .unwrap();
    let mut model = Sidebar::fixture();
    model.title_inset = 88;
    model.dock.library.source = Some(path);
    model.dock.library.writable = true;
    let mut ui = Session::new(model, 1280., 720.);
    ui.take_requests();
    launch(&mut ui, 6);
    finish(&mut ui);
    ui.resize(354., 390.);
    assert!(
        ui.node("library-title").unwrap().bounds.width >= 68.,
        "Compact People title clips beside the window buttons"
    );
    for key in ["library-reload", "library-chat"] {
        assert!(ui.node(key).unwrap().bounds.width >= 28.);
    }
    assert!(ui.input("people-create", Input::Activate));
    assert!(ui.node("people-list").unwrap().bounds.height >= 52.);
    assert!(ui.input("people-next", Input::Activate));
    assert!(ui.input("people-previous", Input::Activate));
}
