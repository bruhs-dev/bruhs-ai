use super::launch::{init, launch, quit, saved};
use super::*;
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use peel::{Control, Input, Session, Shortcut};
use std::path::Path;

fn finish(ui: &mut Session<impl peel::App>) {
    let mut jobs = ui
        .take_requests()
        .into_iter()
        .filter(|job| job.delay().is_none());
    let result = jobs.next().unwrap().run().unwrap();
    assert!(jobs.next().is_none());
    assert!(ui.complete(result));
}

const SAVED_DOCUMENT: &str = if cfg!(target_os = "macos") {
    "knowledge-title"
} else {
    "knowledge-detail"
};
fn edit_document(ui: &mut Session<impl peel::App>) {
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some(SAVED_DOCUMENT));
        assert!(ui.dialog_bounds().is_none());
    } else {
        assert!(ui.input("knowledge-edit", Input::Activate));
    }
}
fn open(path: &Path) -> Session<impl peel::App> {
    open_record(path, 5, "knowledge-list")
}

fn open_workspace_page(path: &Path, app: u64) -> Session<impl peel::App> {
    let files = FileStore::new(|_, _| unreachable!(), |_| false);
    let services = DesktopServices::from(files)
        .with_desktop_workspace(path.to_owned())
        .with_knowledge_storage(crate::knowledge::Storage(
            path.with_file_name("knowledge-attachments"),
        ));
    let model = desktop_with_files(
        None,
        path.parent(),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )
    .unwrap();
    let mut ui = Session::new(model, 1260., 780.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(app)));
    finish(&mut ui);
    ui
}

fn open_record(path: &Path, app: u64, list: &str) -> Session<impl peel::App> {
    let mut ui = open_workspace_page(path, app);
    let Control::List { rows, .. } = &ui.node(list).unwrap().control else {
        panic!("missing library records")
    };
    let id = rows.items()[0].id;
    assert!(ui.input(list, Input::Open(id)));
    ui
}

#[gpui::test]
async fn knowledge_peel_and_gpui_exchange_revisions_and_source_metadata(
    cx: &mut gpui::TestAppContext,
) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let doc = bruhs_models::KnowledgeDocument::new("Orchard", "First revision", 1);
    let id = doc.id.clone();
    let state = PersistedWorkspaceState {
        knowledge_documents: vec![doc],
        ..Default::default()
    };
    write_desktop_state_atomically(&path, &state).unwrap();

    let mut ui = open(&path);
    edit_document(&mut ui);
    assert!(ui.input(
        "knowledge-body",
        Input::Edit("Second revision 🍊\n\n**ripe**".into())
    ));
    assert!(ui.input(
        "knowledge-tags",
        Input::Edit(" fruit, fruit , harvest ".into())
    ));
    assert!(ui.shortcut(
        Shortcut::character('s', false, false),
        Some("knowledge-body")
    ));
    finish(&mut ui);
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-new-source", Input::Activate));
    for (key, text) in [
        ("clip-title", "Harvest report"),
        ("clip-url", "https://orchard.invalid"),
        ("clip-author", "Sam"),
        ("clip-published", "2026-05-01"),
        ("clip-excerpt", "Picked today."),
    ] {
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    if cfg!(target_os = "macos") {
        assert_eq!(ui.take_focus(), Some("clip-title"));
        assert!(ui.dialog_bounds().is_none());
        let Control::Field { value, .. } = &ui.node("clip-title").unwrap().control else {
            panic!("missing saved source title")
        };
        assert_eq!(value, "Harvest report");
        assert!(!ui.input("knowledge-save", Input::Activate));
    } else {
        assert_eq!(ui.take_focus(), Some("knowledge-detail"));
    }
    drop(ui);

    init(cx);
    let (workspace, cx) = launch(cx, &path);
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(ws.source_clips.len(), 1);
        let source = ws.source_clips[0].id.clone();
        ws.select_source_clip(&source, window, cx);
        assert_eq!(ws.clip_author_input.read(cx).value().to_string(), "Sam");
        assert_eq!(
            ws.clip_published_input.read(cx).value().to_string(),
            "2026-05-01"
        );
        assert_eq!(
            ws.clip_excerpt_input.read(cx).value().to_string(),
            "Picked today."
        );
        ws.select_knowledge_document(&id, window, cx);
        assert_eq!(
            ws.knowledge_body_input.read(cx).value().to_string(),
            "Second revision 🍊\n\n**ripe**"
        );
        assert_eq!(ws.knowledge_documents[0].tags, ["fruit", "harvest"]);
        assert_eq!(
            ws.knowledge_documents[0].versions[0].body_markdown,
            "First revision"
        );
        ws.knowledge_body_input.update(cx, |field, cx| {
            field.set_value("Third revision", window, cx)
        });
        ws.save_current_document(cx);
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);

    let mut ui = open(&path);
    edit_document(&mut ui);
    let Control::Editor { value, .. } = &ui.node("knowledge-body").unwrap().control else {
        panic!("missing document editor")
    };
    assert_eq!(value, "Third revision");
    let state = load_desktop_state_from_path(&path).unwrap().unwrap();
    assert_eq!(state.knowledge_documents[0].id, id);
    assert_eq!(state.knowledge_documents[0].versions.len(), 2);
    assert_eq!(state.source_clips[0].title, "Harvest report");
}

#[gpui::test]
async fn knowledge_peel_and_gpui_exchange_citations_and_restore(cx: &mut gpui::TestAppContext) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let doc = bruhs_models::KnowledgeDocument::new("Orchard", "Field notes", 1);
    let id = doc.id.clone();
    let first = bruhs_models::SourceClip::new("Harvest", "https://orchard.invalid", "Picked", 2);
    let second = bruhs_models::SourceClip::new("Weather", "https://weather.invalid", "Rain", 3);
    let harvest = first.id.clone();
    let weather = second.id.clone();
    let state = PersistedWorkspaceState {
        knowledge_documents: vec![doc],
        source_clips: vec![first, second],
        ..Default::default()
    };
    write_desktop_state_atomically(&path, &state).unwrap();

    init(cx);
    let mut restart = cx.clone();
    let (workspace, cx) = launch(cx, &path);
    workspace.update_in(cx, |ws, window, cx| {
        ws.select_knowledge_document(&id, window, cx);
        ws.add_citation(&harvest, cx);
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);

    let mut ui = open(&path);
    assert!(ui.input("knowledge-citations", Input::Activate));
    assert_eq!(ui.take_focus(), Some("citation-search"));
    let Control::List { rows, .. } = &ui.node("citation-cited").unwrap().control else {
        panic!("missing saved citations")
    };
    assert_eq!(rows.items()[0].label.as_ref(), "Harvest");
    let row = rows.items()[0].id;
    assert!(ui.input("citation-cited", Input::Open(row)));
    assert!(ui.input("citation-search", Input::Edit("Weather".into())));
    assert!(ui.input("citation-search", Input::Down));
    assert!(ui.input("citation-search", Input::Activate));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    let state = load_desktop_state_from_path(&path).unwrap().unwrap();
    let doc = &state.knowledge_documents[0];
    assert_eq!(doc.citations.len(), 1);
    assert_eq!(doc.citations[0].clip_id, weather);
    assert_eq!(doc.versions[0].citations[0].clip_id, harvest);

    assert!(ui.input("knowledge-history", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-versions"));
    assert!(!ui.input("knowledge-save", Input::Activate));
    assert!(ui.input("knowledge-versions", Input::Open(1)));
    ui.resize(390., 600.);
    assert!(ui.node("knowledge-version-preview").is_some());
    assert!(!ui.shortcut(
        Shortcut::character('s', false, false),
        Some("knowledge-versions")
    ));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(SAVED_DOCUMENT));
    drop(ui);

    let (workspace, cx) = launch(&mut restart, &path);
    workspace.update_in(cx, |ws, window, cx| {
        ws.select_knowledge_document(&id, window, cx);
        let doc = &ws.knowledge_documents[0];
        assert_eq!(doc.id, id);
        assert_eq!(doc.body_markdown, "Field notes");
        assert_eq!(doc.citations.len(), 1);
        assert_eq!(doc.citations[0].clip_id, harvest);
        assert_eq!(doc.versions[0].citations[0].clip_id, weather);
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let reopened = load_desktop_state_from_path(&path).unwrap().unwrap();
    let restored = &reopened.knowledge_documents[0];
    assert_eq!(restored.id, id);
    assert_eq!(restored.citations[0].clip_id, harvest);
    assert_eq!(restored.versions[0].citations[0].clip_id, weather);
}

#[gpui::test]
async fn knowledge_peel_and_gpui_exchange_links(cx: &mut gpui::TestAppContext) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let doc = bruhs_models::KnowledgeDocument::new("Garden", "Autumn", 3);
    let record = bruhs_models::KnowledgeDocument::new("Irrigation", "Pump", 1);
    let id = doc.id.clone();
    let target = record.id.clone();
    let state = PersistedWorkspaceState {
        knowledge_documents: vec![doc, record],
        ..Default::default()
    };
    write_desktop_state_atomically(&path, &state).unwrap();
    let mut ui = open(&path);
    assert!(ui.input("knowledge-links", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("citation-search"));
    assert!(ui.input("citation-search", Input::Edit("Irrigation".into())));
    assert!(ui.input("citation-search", Input::Down));
    assert!(ui.input("citation-search", Input::Activate));
    ui.resize(390., 600.);
    assert!(ui.shortcut(
        Shortcut::character('s', false, false),
        Some("citation-search")
    ));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(SAVED_DOCUMENT));
    drop(ui);

    init(cx);
    let (workspace, cx) = launch(cx, &path);
    workspace.update_in(cx, |ws, window, cx| {
        ws.select_knowledge_document(&id, window, cx);
        let candidate = ws
            .knowledge_link_candidates(&id, cx)
            .into_iter()
            .find(|link| link.target_id == target)
            .unwrap();
        let doc = ws
            .knowledge_documents
            .iter()
            .find(|doc| doc.id == id)
            .unwrap();
        assert_eq!(doc.links, [candidate]);
        assert!(doc.versions[0].links.is_empty());
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);

    let mut ui = open(&path);
    assert!(ui.input("knowledge-links", Input::Activate));
    finish(&mut ui);
    let Control::List { rows, .. } = &ui.node("citation-cited").unwrap().control else {
        panic!("missing linked records")
    };
    let row = rows.items()[0].id;
    assert!(ui.input("citation-cited", Input::Open(row)));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    let state = load_desktop_state_from_path(&path).unwrap().unwrap();
    let doc = state
        .knowledge_documents
        .iter()
        .find(|doc| doc.id == id)
        .unwrap();
    assert!(doc.links.is_empty());
    assert_eq!(doc.versions[0].links[0].target_id, target);
}

#[gpui::test]
async fn knowledge_peel_and_gpui_exchange_files_and_deletion(cx: &mut gpui::TestAppContext) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let attachments = dir.path().join("knowledge-attachments");
    let file = dir.path().join("Rain & sun 🍊.MD");
    std::fs::write(&file, b"## Forecast").unwrap();
    let mut doc = bruhs_models::KnowledgeDocument::new("Garden", "Notes", 1);
    let source = bruhs_models::SourceClip::new("Weather", "https://weather.invalid", "Rain", 2);
    let id = doc.id.clone();
    let clip = source.id.clone();
    doc.citations.push(bruhs_models::KnowledgeCitation {
        clip_id: clip.clone(),
        locator: "Page 2".into(),
        note: "Spring".into(),
    });
    let state = PersistedWorkspaceState {
        knowledge_documents: vec![doc],
        source_clips: vec![source],
        ..Default::default()
    };
    write_desktop_state_atomically(&path, &state).unwrap();

    let mut ui = open(&path);
    assert!(ui.input("knowledge-files", Input::Activate));
    assert!(ui.input("knowledge-attach", Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    assert!(ui.complete(prompt.finish(Ok(vec![file.clone()])).unwrap()));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some(SAVED_DOCUMENT));
    std::fs::write(&file, b"local changes").unwrap();
    drop(ui);

    init(cx);
    let mut restart = cx.clone();
    let (workspace, cx) = launch(cx, &path);
    let payload = workspace.update_in(cx, |ws, window, cx| {
        ws.select_knowledge_document(&id, window, cx);
        let doc = &ws.knowledge_documents[0];
        assert_eq!(doc.id, id);
        assert_eq!(doc.attachments.len(), 1);
        let meta = &doc.attachments[0];
        assert_eq!(meta.mime_type, "text/markdown");
        assert_eq!(meta.file_name, "Rain & sun 🍊.MD");
        let stored =
            crate::knowledge_storage::checked_attachment_path(&attachments, &meta.id).unwrap();
        assert_eq!(std::fs::read(&stored).unwrap(), b"## Forecast");
        ws.knowledge_body_input.update(cx, |field, cx| {
            field.set_value("Revised in fallback", window, cx)
        });
        ws.save_current_document(cx);
        stored
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);

    let mut ui = open(&path);
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-sources", Input::Activate));
    let Control::List { rows, .. } = &ui.node("knowledge-list").unwrap().control else {
        panic!("missing source list")
    };
    let row = rows.items()[0].id;
    assert!(ui.input("knowledge-list", Input::Open(row)));
    assert!(ui.input("knowledge-delete", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-cancel"));
    assert!(ui.input("knowledge-confirm-delete", Input::Activate));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
    drop(ui);

    let (workspace, cx) = launch(&mut restart, &path);
    workspace.update_in(cx, |ws, window, cx| {
        ws.select_knowledge_document(&id, window, cx);
        assert!(ws.source_clips.is_empty());
        let doc = &ws.knowledge_documents[0];
        assert!(doc.citations.is_empty());
        assert_eq!(doc.versions[0].citations[0].clip_id, clip);
        assert_eq!(doc.body_markdown, "Revised in fallback");
        assert_eq!(doc.attachments.len(), 1);
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    assert!(payload.exists());

    let mut ui = open(&path);
    assert!(ui.input("knowledge-delete", Input::Activate));
    assert!(ui.input("knowledge-confirm-delete", Input::Activate));
    finish(&mut ui);
    assert!(!payload.exists());
    assert_eq!(std::fs::read(file).unwrap(), b"local changes");
    assert!(load_desktop_state_from_path(&path)
        .unwrap()
        .unwrap()
        .knowledge_documents
        .is_empty());
}

#[gpui::test]
async fn people_peel_and_gpui_exchange_details_and_activity(cx: &mut gpui::TestAppContext) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let person = bruhs_models::PersonProfile::new("Robin");
    let id = person.id.clone();
    let mut state = PersistedWorkspaceState::default();
    state.people_cache.records.push(std::sync::Arc::new(person));
    write_desktop_state_atomically(&path, &state).unwrap();
    let mut ui = open_record(&path, 6, "people-list");
    assert!(ui.input("people-contact", Input::Activate));
    assert_eq!(ui.take_focus(), Some("contact-company"));
    assert!(ui.input("contact-company", Input::Edit(" Orchard ".into())));
    assert!(ui.input("contact-notes", Input::Edit("Spring\n🍊".into())));
    ui.resize(390., 640.);
    assert!(ui.shortcut(
        Shortcut::character('s', false, false),
        Some("contact-notes")
    ));
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("people-back"));
    assert!(ui.input("people-timeline", Input::Activate));
    assert!(ui.input("timeline-reminder", Input::Activate));
    assert!(ui.input("timeline-text", Input::Edit("Check trees".into())));
    assert!(ui.input("timeline-due", Input::Activate));
    assert!(ui.input("timeline-add", Input::Activate));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    drop(ui);

    init(cx);
    let (workspace, cx) = launch(cx, &path);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_person_profile(&id, window, cx);
        let profile = &ws.relationships[0];
        assert_eq!(profile.person_id, id);
        assert_eq!(profile.company, "Orchard");
        assert_eq!(profile.notes, "Spring\n🍊");
        assert_eq!(profile.items.len(), 1);
        assert_eq!(
            profile.items[0].kind,
            bruhs_models::RelationshipItemKind::Reminder
        );
        assert_eq!(profile.items[0].text, "Check trees");
        assert!(profile.items[0].due_at_ms.is_some());
        ws.relationship_role_input
            .update(cx, |field, cx| field.set_value("Coordinator", window, cx));
        ws.save_relationship_details(&id, window, cx);
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);

    let mut ui = open_record(&path, 6, "people-list");
    let Control::Document { text, .. } = &ui.node("people-profile").unwrap().control else {
        panic!("missing profile")
    };
    assert!(text.text().contains("Coordinator"));
    assert!(text.text().contains("Check trees"));
    assert!(ui.input("people-timeline", Input::Activate));
    let Control::List { rows, .. } = &ui.node("timeline-list").unwrap().control else {
        panic!("missing activity")
    };
    let key = rows.items()[0].id;
    assert!(ui.input("timeline-list", Input::Check(key, true)));
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    let state = load_desktop_state_from_path(&path).unwrap().unwrap();
    assert_eq!(state.relationships[0].role, "Coordinator");
    assert!(state.relationships[0].items[0].completed_at_ms.is_some());
    assert_eq!(state.people_cache.records[0].display_name, "Robin");
}

#[gpui::test]
async fn life_peel_and_gpui_exchange_private_entries_and_csv(cx: &mut gpui::TestAppContext) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let state = PersistedWorkspaceState {
        knowledge_documents: vec![bruhs_models::KnowledgeDocument::new(
            "Untouched",
            "Preserve this note",
            1,
        )],
        ..Default::default()
    };
    write_desktop_state_atomically(&path, &state).unwrap();
    let mut ui = open_workspace_page(&path, 7);
    for (section, first, second) in [
        ("life-account", "Orchard", "90071992547409.93"),
        ("life-workout", "Walking", "18"),
    ] {
        if section == "life-workout" {
            assert!(ui.input("life-health", Input::Activate));
        }
        assert!(ui.input(section, Input::Activate));
        assert!(ui.input("life-first", Input::Edit(first.into())));
        assert!(ui.input("life-second", Input::Edit(second.into())));
        assert!(ui.input("life-save", Input::Activate));
        finish(&mut ui);
        assert!(ui.node("life-notice").is_none());
    }
    assert!(ui.input("life-privacy", Input::Activate));
    assert!(ui.input("life-access", Input::Activate));
    finish(&mut ui);
    drop(ui);

    init(cx);
    let (workspace, cx) = launch(cx, &path);
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(
            ws.life_context.finance.accounts[0].balance_minor,
            9_007_199_254_740_993
        );
        assert_eq!(ws.life_context.health.workouts[0].duration_minutes, 18);
        assert!(ws.life_context.health.privacy.allow_agent_context);
        assert!(!ws.life_context.finance.privacy.allow_agent_context);
        assert_eq!(ws.knowledge_documents[0].title, "Untouched");
        ws.life_csv_input.update(cx, |field, cx| {
            field.set_value("Market, Food, -2.35", window, cx)
        });
        ws.import_life_csv(window, cx);
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let mut ui = open_record(&path, 7, "life-records");
    let Control::Document { text, .. } = &ui.node("life-detail").unwrap().control else {
        panic!("missing transaction")
    };
    assert!(text.text().contains("Market"));
    assert!(ui.input("life-action", Input::Activate));
    finish(&mut ui);
    let saved = load_desktop_state_from_path(&path).unwrap().unwrap();
    assert!(saved.life_context.finance.transactions.is_empty());
    assert_eq!(
        saved.life_context.finance.accounts[0].balance_minor,
        9_007_199_254_740_993
    );
    assert_eq!(saved.knowledge_documents[0].title, "Untouched");
    assert!(saved.life_context.health.privacy.allow_agent_context);
}
