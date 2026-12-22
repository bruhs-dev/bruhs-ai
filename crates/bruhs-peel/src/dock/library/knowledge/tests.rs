use super::*;
use crate::dock::library::Edit as LibraryEdit;
use bruhs_models::{logic::knowledge_library::PAGE_SIZE, KnowledgeCitation};
use peel::{App, Control, Input, Session};

struct Reader {
    state: State,
    content: Arc<Content>,
    reload: Arc<Content>,
}

impl App for Reader {
    type Action = Action;
    fn start(&mut self, cx: &mut Context<Action>) {
        self.state.load(self.content.clone(), cx);
    }
    fn view(&self) -> View<Action> {
        self.state.view(390., false, Access::default())
    }
    fn view_for(&self, bounds: Rect) -> View<Action> {
        if bounds.width >= 960. {
            row([
                self.state.sidebar().width(220),
                self.state
                    .view(bounds.width - 220., true, Access::default()),
            ])
            .gap(0)
        } else {
            self.state.view(bounds.width, false, Access::default())
        }
    }
    fn cancel(&self, _: Key) -> Option<Action> {
        self.state.cancel()
    }
    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        match action {
            Action::Dock(Event::Library(LibraryEdit::Knowledge(edit))) => {
                self.state.update(edit, cx)
            }
            Action::Dock(Event::Library(LibraryEdit::Reload)) => {
                self.state.load(self.reload.clone(), cx)
            }
            _ => panic!("unexpected action outside the read-only library"),
        }
    }
}

fn content(documents: Vec<KnowledgeDocument>, sources: Vec<SourceClip>) -> Arc<Content> {
    Arc::new(Content::Knowledge(Documents {
        document_index: Index::documents(&documents),
        source_index: Index::sources(&sources),
        documents,
        sources,
    }))
}

fn reader(data: Arc<Content>, reload: Arc<Content>) -> Session<Reader> {
    Session::new(
        Reader {
            state: State::default(),
            content: data,
            reload,
        },
        1200.,
        720.,
    )
}

fn document_record(n: i64) -> KnowledgeDocument {
    let mut doc = KnowledgeDocument::new(
        format!("Note {n}"),
        format!("# Heading\n\nDetails {n}\n\n🍊"),
        n,
    );
    doc.id = n.to_string();
    doc
}

fn source(n: i64) -> SourceClip {
    let mut clip = SourceClip::new(
        format!("Source {n}"),
        format!("https://local.invalid/p/{n}"),
        "Full local excerpt",
        n,
    );
    clip.id = n.to_string();
    clip
}

fn rows(ui: &Session<Reader>) -> &Rows {
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!("expected results")
    };
    rows
}

fn detail(ui: &Session<Reader>) -> &TextSnapshot {
    let Control::Document { text, actions, .. } = &ui.node(DETAIL).unwrap().control else {
        panic!("expected selectable text")
    };
    assert!(actions.is_empty());
    text
}

fn query(ui: &Session<Reader>) -> &str {
    let Control::Field { value, .. } = &ui.node(SEARCH).unwrap().control else {
        panic!("expected search")
    };
    value
}

#[test]
fn knowledge_search_filters_full_bodies_urls_and_exact_tags_without_external_actions() {
    let mut doc = document_record(4);
    doc.tags = vec!["Rust".into()];
    let mut clip = source(4);
    clip.tags = vec!["Rustic".into()];
    clip.source_name = "Reading list".into();
    clip.published_on = Some("2026-01-02".into());
    clip.author = "Ada".into();
    let data = content(vec![doc], vec![clip]);
    let mut ui = reader(data.clone(), data);
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert_eq!(rows(&ui).items().len(), 2);
    let before = rows(&ui).items()[0].id;
    for term in ["dEtAiLs 4", " #RUST "] {
        assert!(ui.input(SEARCH, Input::Edit(term.into())));
        assert_eq!(rows(&ui).items().len(), 1);
        assert_eq!(rows(&ui).items()[0].label.as_ref(), "Note 4");
    }
    assert!(ui.input("knowledge-sources", Input::Activate));
    assert!(ui.node("knowledge-empty").is_some());
    assert!(ui.input(SEARCH, Input::Cancel));
    assert_eq!(query(&ui), "");
    assert!(ui.input(SEARCH, Input::Edit("LOCAL.INVALID".into())));
    assert_eq!(rows(&ui).items().len(), 1);
    ui.dispatch(change(Edit::Open(before)));
    assert!(ui.node(DETAIL).is_none());
    assert!(ui.input(SEARCH, Input::Activate));
    let text = detail(&ui).text();
    for value in [
        "Source 4",
        "#Rustic",
        "https://local.invalid/p/4",
        "Reading list",
        "2026-01-02",
        "Ada",
        "Full local excerpt",
    ] {
        assert!(text.contains(value), "{value}");
    }
    assert!(ui.input(DETAIL, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(query(&ui), "LOCAL.INVALID");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn knowledge_keyboard_selection_and_citations_survive_compact_layout_changes() {
    let mut doc = document_record(1);
    doc.tags = vec!["Topic".into()];
    doc.citations = vec![
        KnowledgeCitation {
            clip_id: "missing".into(),
            locator: String::new(),
            note: "unavailable".into(),
        },
        KnowledgeCitation {
            clip_id: "2".into(),
            locator: "p. 5".into(),
            note: "Primary evidence".into(),
        },
    ];
    let records = content(vec![doc, document_record(2)], vec![source(2)]);
    let mut ui = reader(records.clone(), records);
    assert!(ui.input("knowledge-documents", Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit("heading".into())));
    let list = rows(&ui).clone();
    let selected = list.items()[1].id;
    assert!(ui.input(SEARCH, Input::Down));
    assert!(ui.input(SEARCH, Input::Activate));
    assert_eq!(ui.take_focus(), Some(DETAIL));
    let snapshot = detail(&ui).clone();
    assert!(snapshot.starts_at_top());
    for text in [
        "Note 1",
        "#Topic",
        "Details 1",
        "🍊",
        "Citations",
        "Source 2",
        "https://local.invalid/p/2",
        "p. 5",
        "Primary evidence",
    ] {
        assert!(snapshot.text().contains(text), "{text}");
    }
    assert!(!snapshot.text().contains("unavailable"));
    ui.resize(360., 640.);
    assert!(ui.node(LIST).is_none());
    assert!(detail(&ui).same_document(&snapshot));
    ui.resize(1080., 720.);
    assert!(detail(&ui).same_document(&snapshot));
    assert!(rows(&ui).same_snapshot(&list));
    assert_eq!(ui.node(LIST).unwrap().selected, Some(selected));
    assert_eq!(query(&ui), "heading");
    ui.resize(360., 640.);
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some(LIST));
    assert_eq!(ui.node(LIST).unwrap().selected, Some(selected));
    assert_eq!(query(&ui), "heading");
    assert!(ui.node("knowledge-sources").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn knowledge_pages_are_independent_bounded_and_reveal_the_changed_section() {
    let records = content(
        (0..26).map(document_record).collect(),
        (0..27).map(source).collect(),
    );
    let mut ui = reader(records.clone(), records);
    assert_eq!(rows(&ui).items().len(), PAGE_SIZE * 2);
    assert_eq!(rows(&ui).items()[0].label.as_ref(), "Note 25");
    assert_eq!(rows(&ui).items()[PAGE_SIZE].label.as_ref(), "Source 26");
    assert!(!ui.input("knowledge-document-prev", Input::Activate));
    assert!(ui.input("knowledge-document-next", Input::Activate));
    assert_eq!(rows(&ui).items().len(), PAGE_SIZE + 2);
    assert_eq!(rows(&ui).items()[0].label.as_ref(), "Note 1");
    assert!(ui.input("knowledge-source-next", Input::Activate));
    assert_eq!(rows(&ui).items().len(), 5);
    assert_eq!(
        ui.node(LIST).unwrap().selected,
        Some(rows(&ui).items()[2].id)
    );
    assert_eq!(rows(&ui).items()[2].label.as_ref(), "Source 2");
    assert!(!ui.input("knowledge-source-next", Input::Activate));
    assert!(ui.input("knowledge-documents", Input::Activate));
    assert_eq!(rows(&ui).items().len(), 2);
    assert!(ui.node("knowledge-source-prev").is_none());
    assert!(ui.input("knowledge-all", Input::Activate));
    assert_eq!(rows(&ui).items().len(), 5);
    assert!(ui.input("knowledge-source-prev", Input::Activate));
    assert_eq!(rows(&ui).items().len(), PAGE_SIZE + 2);
    assert!(ui.input(SEARCH, Input::Edit("🍊".into())));
    assert_eq!(rows(&ui).items().len(), PAGE_SIZE);
    assert_eq!(rows(&ui).items()[0].label.as_ref(), "Note 25");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn knowledge_reload_matches_identity_across_pages_and_drops_missing_details() {
    for keep in [true, false] {
        let original = content(vec![document_record(0)], vec![]);
        let mut next: Vec<_> = (1..30).map(document_record).collect();
        if keep {
            let mut changed = document_record(0);
            changed.body_markdown = "Updated heading".into();
            next.push(changed);
        }
        let mut ui = reader(original, content(next, vec![]));
        assert!(ui.input(SEARCH, Input::Edit("heading".into())));
        assert!(ui.input(SEARCH, Input::Activate));
        assert!(detail(&ui).text().contains("Details 0"));
        ui.dispatch(super::super::edit(LibraryEdit::Reload));
        assert_eq!(query(&ui), "heading");
        if keep {
            assert!(detail(&ui).text().contains("Updated heading"));
            assert_eq!(rows(&ui).items().len(), 6);
            assert_eq!(ui.take_focus(), Some(DETAIL));
        } else {
            assert!(ui.node(DETAIL).is_none());
            assert_eq!(ui.take_focus(), Some(SEARCH));
        }
    }
}

fn points_to(id: &str) -> bruhs_models::KnowledgeLink {
    bruhs_models::KnowledgeLink {
        kind: bruhs_models::KnowledgeLinkKind::Document,
        target_id: id.into(),
        label: "Old title".into(),
    }
}

fn related(ui: &Session<Reader>) -> &Rows {
    let Control::List { rows, .. } = &ui.node("knowledge-related").unwrap().control else {
        panic!("Expected a list of related records")
    };
    rows
}

#[test]
fn knowledge_backlinks_follow_only_documents_and_return_to_the_filtered_page() {
    let mut docs: Vec<_> = (0..26).map(document_record).collect();
    for doc in &mut docs {
        doc.tags = vec!["orchard".into()];
    }
    docs[0].links.push(points_to("0"));
    docs[1].links.push(bruhs_models::KnowledgeLink {
        kind: bruhs_models::KnowledgeLinkKind::Project,
        ..points_to("0")
    });
    let mut linking = document_record(42);
    linking.links = vec![points_to("0"), points_to("0")];
    linking.title = "Été 🍊".into();
    docs.push(linking);
    let mut other = document_record(50);
    other.links = vec![points_to("0")];
    docs.push(other);
    let data = content(docs, vec![source(42)]);
    let mut ui = reader(data.clone(), data);
    assert!(ui.input("knowledge-documents", Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit("#Orchard".into())));
    assert!(ui.input("knowledge-document-next", Input::Activate));
    assert!(ui.input(LIST, Input::Open(rows(&ui).items()[1].id)));
    assert!(detail(&ui).text().contains("Details 0"));
    assert!(
        ui.input("knowledge-backlinks", Input::Activate),
        "Knowledge cannot follow an incoming document link"
    );
    assert_eq!(ui.take_focus(), Some("knowledge-related-search"));
    assert_eq!(related(&ui).items().len(), 2);
    assert_eq!(related(&ui).items()[0].label.as_ref(), "Note 50");
    assert!(ui.input("knowledge-related-search", Input::Edit("été".into())));
    assert_eq!(related(&ui).items().len(), 1);
    ui.resize(360., 650.);
    assert!(ui.input("knowledge-related-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some(DETAIL));
    assert!(detail(&ui).text().contains("Details 42"));
    assert!(ui.node("knowledge-edit").is_none());
    assert!(ui.input(DETAIL, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(DETAIL));
    assert!(detail(&ui).text().contains("Details 0"));
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(query(&ui), "#Orchard");
    assert_eq!(rows(&ui).items().len(), 2);
    assert_eq!(
        ui.node(LIST).unwrap().selected,
        Some(rows(&ui).items()[1].id)
    );
    assert!(ui.take_requests().is_empty());
}

#[test]
fn knowledge_related_documents_and_citations_resolve_exact_current_typed_targets() {
    let mut doc = document_record(4);
    doc.links = vec![points_to("2"), points_to("missing")];
    doc.citations = vec![KnowledgeCitation {
        clip_id: "2".into(),
        locator: "p. 17".into(),
        note: "Evidence".into(),
    }];
    let data = content(vec![doc, document_record(2)], vec![source(2)]);
    let mut ui = reader(data.clone(), data);
    assert!(ui.input(LIST, Input::Open(0)));
    assert!(ui.input("knowledge-backlinks", Input::Activate));
    assert!(ui
        .node("knowledge-related-empty")
        .unwrap()
        .control
        .name()
        .contains("Nothing links here"));
    assert!(ui.input("knowledge-linked-documents", Input::Activate));
    assert_eq!(related(&ui).items().len(), 1);
    assert_eq!(related(&ui).items()[0].label.as_ref(), "Note 2");
    assert!(ui.input("knowledge-related", Input::Open(related(&ui).items()[0].id)));
    assert!(detail(&ui).text().contains("Details 2"));
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-backlinks", Input::Activate));
    assert!(ui.input("knowledge-linked-sources", Input::Activate));
    assert_eq!(related(&ui).items()[0].label.as_ref(), "Source 2");
    assert!(ui.input("knowledge-related", Input::Open(related(&ui).items()[0].id)));
    assert!(detail(&ui).text().contains("Full local excerpt"));
    assert!(ui.input("knowledge-backlinks", Input::Activate));
    assert_eq!(related(&ui).items().len(), 1);
    assert!(ui.input("knowledge-related", Input::Open(related(&ui).items()[0].id)));
    assert!(detail(&ui).text().contains("Details 4"));
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(detail(&ui).text().contains("Full local excerpt"));
    assert!(ui.input(DETAIL, Input::Cancel));
    assert!(detail(&ui).text().contains("Details 4"));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn knowledge_related_refresh_invalidates_old_results_and_drops_missing_targets() {
    let a = document_record(7);
    let mut b = document_record(1);
    b.links.push(points_to("7"));
    let mut c = document_record(2);
    c.links.push(points_to("7"));
    let before = content(vec![a.clone(), b], vec![source(1)]);
    let after = content(vec![a, c], vec![source(1)]);
    let mut ui = reader(before.clone(), after.clone());
    assert!(ui.input(LIST, Input::Open(0)));
    assert!(ui.input("knowledge-backlinks", Input::Activate));
    assert!(ui.input("knowledge-related-search", Input::Edit("Note".into())));
    let stale = related(&ui).items()[0].id;
    ui.dispatch(super::super::edit(LibraryEdit::Reload));
    assert_eq!(ui.take_focus(), Some("knowledge-related-search"));
    assert_eq!(related(&ui).items()[0].label.as_ref(), "Note 2");
    assert!(!ui.input("knowledge-related", Input::Open(stale)));
    assert!(ui.input("knowledge-related-search", Input::Cancel));
    assert!(detail(&ui).text().contains("Details 7"));
    let mut ui = reader(before, after);
    assert!(ui.input(LIST, Input::Open(0)));
    assert!(ui.input("knowledge-backlinks", Input::Activate));
    assert!(ui.input("knowledge-related-search", Input::Activate));
    assert!(detail(&ui).text().contains("Details 1"));
    ui.dispatch(super::super::edit(LibraryEdit::Reload));
    assert_eq!(ui.take_focus(), Some(DETAIL));
    assert!(detail(&ui).text().contains("Details 7"));
    assert!(ui.input(DETAIL, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(LIST));
}

#[test]
fn knowledge_filter_counts_follow_exact_tag_matches_across_all_pages() {
    let mut docs: Vec<_> = (0..30).map(document_record).collect();
    for doc in &mut docs[4..] {
        doc.tags = vec!["citrus".into()];
    }
    let mut clipped = source(1);
    clipped.tags = vec!["citrus".into()];
    let records = content(docs, vec![source(2), clipped]);
    let mut ui = reader(records.clone(), records);
    assert!(ui.input(SEARCH, Input::Edit("#Citrus".into())));
    assert!(
        ui.node("knowledge-match-count").is_some(),
        "Knowledge search has no document and source match counts"
    );
    let count = |ui: &Session<Reader>| {
        ui.node("knowledge-match-count")
            .unwrap()
            .control
            .name()
            .to_owned()
    };
    assert_eq!(count(&ui), "26 documents · 1 source");
    assert!(ui.input("knowledge-document-next", Input::Activate));
    assert_eq!(count(&ui), "26 documents · 1 source");
    assert!(ui.input("knowledge-sources", Input::Activate));
    assert_eq!(count(&ui), "1 source");
    assert!(ui.input(SEARCH, Input::Edit("#cit".into())));
    assert_eq!(count(&ui), "0 sources");
    assert!(ui.input(SEARCH, Input::Cancel));
    assert!(ui.node("knowledge-match-count").is_none());
}

#[cfg(target_os = "macos")]
fn reopen_fixture(path: &std::path::Path) -> Session<Sidebar> {
    let data = serde_json::json!({"threads":[],"knowledge_documents":[document_record(1),document_record(2)],"source_clips":[source(1),source(2)]});
    std::fs::write(path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = crate::dock::library::tests::editable(path);
    ui.resize(1280., 820.);
    ui
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_reopen_source_keeps_a_live_results_column_and_protects_unsaved_edits() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = reopen_fixture(&path);
    let before = std::fs::read(&path).unwrap();
    assert!(ui.input("knowledge-sources", Input::Activate));
    assert!(ui.input(SEARCH, Input::Activate));
    assert_eq!(ui.take_focus(), Some("clip-title"));
    let list = ui
        .node(LIST)
        .expect("The saved source hides its wide Knowledge results");
    assert!(list.bounds.width <= 320.);
    assert!(list.bounds.x + list.bounds.width < ui.node("clip-title").unwrap().bounds.x);
    assert!(ui.input("knowledge-documents", Input::Activate));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert!(ui.node("clip-title").is_some());
    assert!(ui.input(SEARCH, Input::Edit("Details 2".into())));
    assert!(ui.node("clip-title").is_some());
    assert!(ui.input(SEARCH, Input::Activate));
    assert!(ui.node("knowledge-body").is_some());
    assert!(ui.node("clip-title").is_none());
    assert!(ui.input("knowledge-sources", Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit("Source 1".into())));
    assert!(ui.input(SEARCH, Input::Activate));
    assert!(ui.input("clip-title", Input::Edit("Unsent".into())));
    assert!(ui.node(SEARCH).is_none());
    assert!(ui.node(LIST).is_none());
    ui.dispatch(change(Edit::Filter(Kind::All)));
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-resume", Input::Activate));
    let Control::Field { value, .. } = &ui.node("clip-title").unwrap().control else {
        panic!()
    };
    assert_eq!(value.as_str(), "Unsent");
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_reopen_search_keeps_the_selected_document_outside_the_current_filter() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = reopen_fixture(&path);
    assert!(ui.input(SEARCH, Input::Activate));
    let Control::Editor {
        document_id, value, ..
    } = &ui.node("knowledge-body").unwrap().control
    else {
        panic!()
    };
    let opened = *document_id;
    assert!(value.contains("Details 2"));
    assert!(ui.input(SEARCH, Input::Edit("invisible keyword".into())));
    let selected = ui
        .node("knowledge-body")
        .expect("Filtering the wide library dismissed the open document");
    let Control::Editor {
        document_id, value, ..
    } = &selected.control
    else {
        panic!()
    };
    assert_eq!(opened, *document_id);
    assert!(value.contains("Details 2"));
    assert!(ui.node(LIST).is_none());
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some(SEARCH));
    assert!(ui.input(SEARCH, Input::Edit("Note 1".into())));
    assert!(ui.input(SEARCH, Input::Activate));
    assert!(ui.input("knowledge-sources", Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit(String::new())));
    assert!(ui.node("knowledge-body").is_some());
    assert!(ui.input("knowledge-all", Input::Activate));
    ui.resize(390., 570.);
    assert!(ui.node(LIST).is_none());
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some(LIST));
    let list = ui.node(LIST).unwrap();
    let Control::List { rows, .. } = &list.control else {
        panic!()
    };
    assert_eq!(list.selected, Some(rows.items()[1].id));
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_reopen_ignores_a_delayed_row_from_the_previous_workspace_read() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = reopen_fixture(&path);
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!()
    };
    let old = rows.items()[0].id;
    assert!(ui.input("library-chat", Input::Activate));
    let data = serde_json::json!({"threads":[],"knowledge_documents":[document_record(7)]});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(5)));
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
    ui.dispatch(change(Edit::Open(old)));
    assert!(
        ui.node("knowledge-body").is_none(),
        "A previous Knowledge row opened a different document after reopening"
    );
    assert!(ui.input(SEARCH, Input::Activate));
    let Control::Editor { value, .. } = &ui.node("knowledge-body").unwrap().control else {
        panic!()
    };
    assert!(value.contains("Details 7"));
}

#[cfg(target_os = "macos")]
#[test]
fn split_knowledge_preserves_filters_when_saving_a_hidden_source_and_drops_deleted_records() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let mut ui = reopen_fixture(&path);
    assert!(ui.input("knowledge-sources", Input::Activate));
    assert!(ui.input(SEARCH, Input::Activate));
    assert!(ui.input("knowledge-documents", Input::Activate));
    assert!(ui.input(SEARCH, Input::Edit("Details 1".into())));
    assert!(ui.input("clip-title", Input::Edit("Changed while hidden".into())));
    assert!(ui.input("knowledge-save", Input::Activate));
    let complete = |ui: &mut Session<Sidebar>| {
        let mut jobs = ui.take_requests();
        assert_eq!(jobs.len(), 1);
        assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
    };
    complete(&mut ui);
    let Control::Field { value, .. } = &ui.node(SEARCH).unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Details 1");
    let Control::Field { value, .. } = &ui.node("clip-title").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Changed while hidden");
    let mut data: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(data["knowledge_documents"][1]["title"], "Note 2");
    assert_eq!(data["source_clips"][1]["title"], "Changed while hidden");
    data["source_clips"] = serde_json::json!([source(1)]);
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(ui.input("library-reload", Input::Activate));
    complete(&mut ui);
    assert!(ui.node("clip-title").is_none());
    assert_eq!(ui.take_focus(), Some(SEARCH));
}

#[cfg(target_os = "macos")]
#[test]
fn split_knowledge_paging_keeps_the_open_record_and_restores_its_typed_selection() {
    let data = content((0..28).map(document_record).collect(), vec![source(26)]);
    let mut ui = reader(data.clone(), data);
    let id = rows(&ui).items()[1].id;
    assert!(ui.input(LIST, Input::Open(id)));
    let original = detail(&ui).clone();
    assert!(ui.input("knowledge-document-next", Input::Activate));
    assert!(detail(&ui).same_document(&original));
    ui.dispatch(change(Edit::Open(id)));
    assert!(detail(&ui).same_document(&original));
    assert!(ui.input("knowledge-document-prev", Input::Activate));
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(
        ui.node(LIST).unwrap().selected,
        Some(rows(&ui).items()[1].id)
    );
}
