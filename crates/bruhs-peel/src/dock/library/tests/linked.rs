use super::*;
use bruhs_models::{logic::knowledge_library::PAGE_SIZE, PEOPLE_PAGE_SIZE};
use peel::{App, Control};
use std::fs;

struct Links {
    sidebar: Sidebar,
    rejected: bool,
}

impl App for Links {
    type Action = Action;

    fn view(&self) -> View<Action> {
        self.sidebar.view()
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.sidebar.view_for(bounds)
    }

    fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        self.sidebar.dialog(bounds)
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        if let Action::Dock(Event::Pick(key)) = action {
            let (page, id) = match key {
                5 => (Page::Knowledge, "target"),
                6 => (Page::People, "target"),
                7 => (Page::Knowledge, ""),
                _ => (Page::Tasks, "target"),
            };
            self.rejected = self.sidebar.open_library_record(page, id, cx).is_err();
        } else {
            self.sidebar.update(action, cx);
        }
    }
}

fn linked(path: &Path) -> Session<Links> {
    let mut sidebar = Sidebar::fixture();
    sidebar.dock.library.source = Some(path.to_owned());
    sidebar.dock.library.writable = true;
    Session::new(
        Links {
            sidebar,
            rejected: false,
        },
        390.,
        740.,
    )
}

fn load(ui: &mut Session<Links>) {
    let mut work = ui.take_requests();
    assert_eq!(work.len(), 1);
    assert!(ui.complete(work.pop().unwrap().run().unwrap()));
}

fn fixture(path: &Path) {
    let mut documents = vec![KnowledgeDocument::new("Linked document", "Full detail", 1)];
    documents[0].id = "target".into();
    documents.extend((0..PAGE_SIZE).map(|_| KnowledgeDocument::new("Other", "Unrelated", 5)));
    let mut people = vec![PersonProfile {
        id: "target".into(),
        updated_at: 1,
        ..PersonProfile::new("Linked person")
    }];
    people.extend((0..PEOPLE_PAGE_SIZE).map(|_| PersonProfile {
        updated_at: 5,
        ..PersonProfile::new("Other")
    }));
    let bytes = serde_json::to_vec(&serde_json::json!({
        "people_cache":{"records":people},
        "knowledge_documents":documents,
    }))
    .unwrap();
    fs::write(path, bytes).unwrap();
}

pub(super) const DOCUMENT: Key = if cfg!(target_os = "macos") {
    "knowledge-title"
} else {
    "knowledge-detail"
};
pub(super) const CLOSE: Key = if cfg!(target_os = "macos") {
    "knowledge-back"
} else {
    "knowledge-cancel"
};
pub(super) const DISCARDED: Key = if cfg!(target_os = "macos") {
    "knowledge-list"
} else {
    DOCUMENT
};
pub(super) fn edit_document(ui: &mut Session<Sidebar>) {
    if cfg!(target_os = "macos") {
        assert!(ui.node("knowledge-body").is_some());
        assert!(ui.dialog_bounds().is_none());
    } else {
        assert!(ui.input("knowledge-edit", Input::Activate));
    }
}

fn detail(ui: &Session<Links>, key: Key, phrase: &str) {
    if cfg!(target_os = "macos") && key == DOCUMENT {
        assert!(
            matches!(&ui.node("knowledge-body").unwrap().control,Control::Editor{value,..} if value.contains(phrase))
        );
        return;
    }
    let Control::Document { text, .. } = &ui.node(key).unwrap().control else {
        panic!("Expected a selectable detail");
    };
    assert!(text.text().contains(phrase));
}

#[test]
fn cold_links_find_later_pages_and_warm_links_reset_excluding_filters() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    fixture(&path);
    let mut ui = linked(&path);
    for (id, key, phrase, back, search) in [
        (
            5,
            DOCUMENT,
            "Full detail",
            "knowledge-back",
            "knowledge-search",
        ),
        (
            6,
            "people-profile",
            "Linked person",
            "people-back",
            "people-search",
        ),
    ] {
        ui.dispatch(action(Event::Pick(id)));
        assert!(ui.node("library-loading").is_some());
        load(&mut ui);
        assert_eq!(ui.take_focus(), Some(key));
        detail(&ui, key, phrase);
        assert!(ui.input(back, Input::Activate));
        assert!(ui.input(search, Input::Edit("no matches".into())));
        ui.dispatch(action(Event::Pick(id)));
        assert!(ui.take_requests().is_empty());
        assert_eq!(ui.take_focus(), Some(key));
        detail(&ui, key, phrase);
        ui.resize(1280., 720.);
        detail(&ui, key, phrase);
        ui.resize(390., 740.);
    }
}

#[test]
fn missing_documents_do_not_fall_back_to_sources_and_retry_after_read_failure() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    fs::write(&path, b"broken").unwrap();
    let mut ui = linked(&path);
    ui.dispatch(action(Event::Pick(5)));
    load(&mut ui);
    assert_eq!(ui.take_focus(), Some("library-reload"));
    let mut clip = SourceClip::new("Wrong record", "https://example.invalid", "Do not show", 1);
    clip.id = "target".into();
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"source_clips":[clip]})).unwrap(),
    )
    .unwrap();
    assert!(ui.input("library-reload", Input::Activate));
    load(&mut ui);
    assert!(ui.node("library-error").is_some());
    assert!(ui.node(DOCUMENT).is_none());
    assert_eq!(ui.take_focus(), Some("library-reload"));
    fixture(&path);
    assert!(ui.input("library-reload", Input::Activate));
    load(&mut ui);
    assert_eq!(ui.take_focus(), Some(DOCUMENT));
    detail(&ui, DOCUMENT, "Full detail");
}

#[test]
fn late_links_and_invalid_destinations_cannot_replace_a_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    fixture(&path);
    let mut ui = linked(&path);
    for key in [7, 8] {
        ui.dispatch(action(Event::Pick(key)));
        assert!(ui.model().rejected);
        assert!(ui.take_requests().is_empty());
    }
    ui.dispatch(action(Event::Pick(6)));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    ui.dispatch(action(Event::Pick(5)));
    assert!(!ui.complete(stale));
    load(&mut ui);
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-new-document", Input::Activate));
    assert!(ui.input("knowledge-title", Input::Edit("Unsaved notes".into())));
    ui.dispatch(action(Event::Pick(6)));
    assert!(ui.model().rejected);
    assert!(ui.take_requests().is_empty());
    let Control::Field { value, .. } = &ui.node("knowledge-title").unwrap().control else {
        panic!("Draft lost");
    };
    assert_eq!(value.as_str(), "Unsaved notes");
}

#[test]
fn meeting_follow_up_reopens_the_surviving_contact_after_chained_merges() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let survivor = PersonProfile {
        id: "current".into(),
        ..PersonProfile::new("Maya")
    };
    let other = PersonProfile {
        id: "another".into(),
        ..PersonProfile::new("Maya")
    };
    let mut profile = bruhs_models::RelationshipProfile::new("current", 42);
    profile.company = "Orchard".into();
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "people_cache":{"records":[other,survivor],"merge_archives":{
                "target":{"target_id":"earlier","source_was_pending":false},
                "earlier":{"target_id":"current","source_was_pending":false}}},
            "relationships":[profile]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut ui = linked(&path);
    ui.dispatch(action(Event::Pick(6)));
    load(&mut ui);
    assert!(
        ui.node("people-profile").is_some(),
        "follow-up lost its merged contact"
    );
    detail(&ui, "people-profile", "Orchard");
    assert_eq!(ui.take_focus(), Some("people-profile"));
    assert!(ui.input("people-contact", Input::Activate));
    let Control::Field { value, .. } = &ui.node("contact-company").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Orchard");
}

#[cfg(target_os = "macos")]
#[test]
fn linked_document_conflict_announces_failure_and_reloads_only_after_discard() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut index = KnowledgeDocument::new("Orchard", "Planning", 3);
    index.tags = vec!["spring".into()];
    let mut note = KnowledgeDocument::new("Citrus", "Grafting", 1);
    note.links.push(bruhs_models::KnowledgeLink {
        kind: bruhs_models::KnowledgeLinkKind::Document,
        target_id: index.id.clone(),
        label: index.title.clone(),
    });
    let mut state = serde_json::json!({"knowledge_documents":[index,note]});
    fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let mut ui = editable(&path);
    assert!(ui.input("knowledge-search", Input::Edit("#spring".into())));
    let open_link = |ui: &mut Session<Sidebar>| {
        assert_eq!(value(ui, "knowledge-search"), "#spring");
        assert!(ui.input("knowledge-search", Input::Activate));
        assert!(ui.input("knowledge-backlinks", Input::Activate));
        assert!(ui.input("knowledge-related-search", Input::Activate));
    };
    open_link(&mut ui);
    assert_eq!(value(&ui, "knowledge-body"), "Grafting");
    let link = &ui.node("knowledge-first-link").unwrap().control;
    assert_eq!(link.accessibility_label(), Some("Linked record Orchard"));
    assert!(ui.input("knowledge-body", Input::Edit("My edit 🍊".into())));
    state["knowledge_documents"][1]["body_markdown"] = "Other edit".into();
    let changed = serde_json::to_vec(&state).unwrap();
    fs::write(&path, &changed).unwrap();
    ui.take_announcements();
    assert!(ui.input("knowledge-save", Input::Activate));
    finish(&mut ui);
    let error = ui
        .node("knowledge-edit-error")
        .unwrap()
        .control
        .name()
        .to_owned();
    assert!(error.contains("Changed on disk"));
    assert_eq!(
        ui.take_announcements(),
        [error],
        "Knowledge lost the save conflict announcement"
    );
    ui.resize(354., 390.);
    assert!(
        ui.node("knowledge-body").unwrap().bounds.height >= 48.,
        "The recovery notice squeezes the draft below a readable line"
    );
    assert_eq!(
        ui.node("knowledge-save-line").unwrap().control.name(),
        "Not saved. Your changes are kept."
    );
    ui.resize(1240., 780.);
    assert_eq!(value(&ui, "knowledge-body"), "My edit 🍊");
    assert!(ui.input(CLOSE, Input::Activate));
    assert!(ui.input("knowledge-resume", Input::Activate));
    assert_eq!(value(&ui, "knowledge-body"), "My edit 🍊");
    assert!(ui.take_announcements().is_empty());
    assert!(ui.input(CLOSE, Input::Activate));
    assert!(ui.input("knowledge-discard", Input::Activate));
    assert_eq!(value(&ui, "knowledge-title"), "Orchard");
    assert!(ui.input(CLOSE, Input::Activate));
    assert_eq!(value(&ui, "knowledge-search"), "#spring");
    assert!(ui.input("library-reload", Input::Activate));
    finish(&mut ui);
    open_link(&mut ui);
    assert_eq!(value(&ui, "knowledge-body"), "Other edit");
    assert_eq!(fs::read(path).unwrap(), changed);
}
