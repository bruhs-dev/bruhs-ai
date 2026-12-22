use super::*;
use bruhs_models::{AttachmentMeta, KnowledgeCitation, KnowledgeLink, KnowledgeLinkKind};
use peel::{App, Control, Input, Session};

struct Draft(Form);

impl App for Draft {
    type Action = Action;

    fn view(&self) -> View<Action> {
        self.0.view(640., 420.)
    }

    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.0.view(bounds.width, bounds.height)
    }

    fn cancel(&self, _: Key) -> Option<Action> {
        self.0.previewing().then(|| field(Field::Preview(false)))
    }

    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        let Action::Dock(Event::Library(Edit::Editor(Command::Note(field)))) = action else {
            panic!("editing a document must not save or dispatch a workspace action")
        };
        self.0.update(field, cx);
    }
}

fn saved(form: &Form, now: i64) -> (Option<Arc<KnowledgeDocument>>, KnowledgeDocument) {
    let Change::Document { original, next } = form.change(now).unwrap() else {
        panic!("expected a document change")
    };
    (original, next)
}

#[test]
fn knowledge_document_fields_keep_markdown_and_editor_identity_when_resized() {
    let mut ui = Session::new(Draft(Form::new(None, 247)), 260., 185.);
    assert!(!ui.model().0.dirty());
    assert!(
        matches!(&ui.node(FIRST).unwrap().control, Control::Field {value,select_on_focus:true,..} if value==UNTITLED)
    );
    let (_, blank) = saved(&ui.model().0, 10);
    assert_eq!(blank.title, UNTITLED);
    assert!(blank.versions.is_empty());
    assert!(ui.input(FIRST, Input::Edit("  Notebook 🍊  ".into())));
    assert!(ui.input(FIRST, Input::Activate));
    assert_eq!(ui.take_focus(), Some(BODY));
    let body = "# Heading\n\n```rust\nlet number = 3;\n```\n\n日本語  \n";
    assert!(ui.input(BODY, Input::Edit(body.into())));
    assert!(!ui.input(BODY, Input::Activate));
    assert!(ui.input(TAGS, Input::Edit("  #Notes, notes, #RÜST, , #".into())));
    assert!(ui.model().0.dirty());
    for (width, height) in [(260., 185.), (680., 490.), (300., 200.)] {
        ui.resize(width, height);
        let editor = ui.node(BODY).unwrap();
        assert!(
            matches!(&editor.control,Control::Editor {document_id:247,value,submit:None,..} if value==body)
        );
        assert!(editor.bounds.height >= 80.);
        assert!(ui.node(TAGS).unwrap().bounds.y + ui.node(TAGS).unwrap().bounds.height <= height);
    }
    let (original, next) = saved(&ui.model().0, 12);
    assert!(original.is_none());
    assert_eq!(next.title, "Notebook 🍊");
    assert_eq!(next.body_markdown, body);
    assert_eq!(next.tags, ["notes", "rüst"]);
    assert_eq!(next.created_at_ms, 12);
    assert_eq!(next.updated_at_ms, 12);
    assert!(next.versions.is_empty());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn knowledge_document_normalized_noops_keep_timestamp_and_history() {
    let mut doc = KnowledgeDocument::new("", "before", 10);
    assert!(doc.revise("", "unchanged", vec!["One".into(), "two".into()], 20));
    let original = Arc::new(doc);
    let mut ui = Session::new(Draft(Form::new(Some(original.clone()), 18)), 420., 300.);
    assert!(
        matches!(&ui.node(TAGS).unwrap().control,Control::Field {value,..} if value=="one, two")
    );
    assert!(!ui.model().0.dirty());
    assert!(ui.input(FIRST, Input::Edit("  ".into())));
    assert!(ui.input(TAGS, Input::Edit(" #ONE, Two, one , , ##TWO".into())));
    assert!(!ui.model().0.dirty());
    assert!(ui.input(BODY, Input::Edit("unchanged\n".into())));
    assert!(ui.model().0.dirty());
    assert!(ui.input(BODY, Input::Edit("unchanged".into())));
    assert!(!ui.model().0.dirty());
    let (prior, next) = saved(&ui.model().0, 50);
    assert!(Arc::ptr_eq(&original, &prior.unwrap()));
    assert_eq!(original.as_ref(), &next);
}

#[test]
fn knowledge_document_revisions_retain_metadata_and_only_checkpoint_on_change() {
    let mut doc = KnowledgeDocument::new("Title", "initial", 0);
    doc.links.push(KnowledgeLink {
        kind: KnowledgeLinkKind::Project,
        target_id: "42".into(),
        label: "Project".into(),
    });
    doc.citations.push(KnowledgeCitation {
        clip_id: "a".into(),
        locator: "p. 7".into(),
        note: "primary".into(),
    });
    doc.attachments.push(AttachmentMeta {
        id: "paper".into(),
        file_name: "paper.pdf".into(),
        mime_type: "application/pdf".into(),
        size_bytes: 873,
    });
    for n in 1..=52 {
        assert!(doc.revise("Title", format!("Revision {n}"), vec!["Work".into()], n));
    }
    let source = Arc::new(doc);
    let mut ui = Session::new(Draft(Form::new(Some(source.clone()), 55)), 620., 480.);
    assert!(ui.input(FIRST, Input::Edit("  New title ".into())));
    assert!(ui.input(BODY, Input::Edit("Revision 53".into())));
    assert!(ui.input(TAGS, Input::Edit("New, #Work".into())));
    let form = &ui.model().0;
    assert!(form.dirty());
    let (original, next) = saved(form, 75);
    assert!(Arc::ptr_eq(&source, &original.unwrap()));
    assert_eq!(source.body_markdown, "Revision 52");
    assert_eq!(next.id, source.id);
    assert_eq!(next.title, "New title");
    assert_eq!(next.tags, ["new", "work"]);
    assert_eq!(next.created_at_ms, 0);
    assert_eq!(next.updated_at_ms, 75);
    assert_eq!(next.versions.len(), 50);
    assert_eq!(next.versions[0].recorded_at_ms, 52);
    assert_eq!(next.versions[0].body_markdown, source.body_markdown);
    assert_eq!(next.versions[0].tags, source.tags);
    assert_eq!(next.versions[0].links, source.links);
    assert_eq!(next.versions[0].citations, source.citations);
    assert_eq!(next.versions[1], source.versions[0]);
    assert_eq!(next.attachments, source.attachments);
    assert_eq!(next.links, source.links);
    assert_eq!(next.citations, source.citations);
}

fn preview(ui: &Session<Draft>) -> &TextSnapshot {
    let Control::Document { text, actions, .. } = &ui.node(PREVIEW).unwrap().control else {
        panic!("expected a selectable preview")
    };
    assert!(actions.is_empty());
    text
}

#[test]
fn knowledge_preview_renders_unsaved_markdown_without_executing_html_or_fetching_images() {
    let original = KnowledgeDocument::new("Old title", "Saved body", 1);
    let body = "# Draft 🍊\n\n<script>bad()</script>\n\n![Plot](https://assets.invalid/image.png) and **bold**\n\n<img src=\"file:///private/image.png\">\n\n```html\n<b>literal</b>\n```";
    for source in [None, Some(Arc::new(original))] {
        let mut ui = Session::new(Draft(Form::new(source, 48)), 260., 185.);
        assert!(ui.input(BODY, Input::Edit(body.to_owned())));
        assert_eq!(ui.node(TOGGLE).unwrap().control.name(), "Preview");
        assert!(ui.input(TOGGLE, Input::Activate));
        assert_eq!(ui.take_focus(), Some(PREVIEW));
        assert!(ui.node(BODY).is_none());
        let snapshot = preview(&ui);
        let text = snapshot.text();
        assert!(snapshot.starts_at_top());
        assert!(text.contains("Draft 🍊") && text.contains("Plot and bold"));
        assert!(!text.contains("Saved body"));
        for excluded in [
            "# Draft",
            "**bold**",
            "<script>",
            "<img",
            "assets.invalid",
            "file:///",
        ] {
            assert!(!text.contains(excluded), "{excluded}");
        }
        let runs = snapshot.runs();
        let style = |part: &str| {
            let offset = text.find(part).unwrap();
            runs.iter()
                .find(|run| run.bytes.contains(&offset))
                .unwrap()
                .style
        };
        let prose = appearance::prose();
        assert!(style("Draft").font == prose.heading);
        assert!(style("Plot").underline);
        assert!(style("bold").font == prose.strong);
        assert!(style("<b>literal</b>").font == prose.code);
        assert!(ui.node(PREVIEW).unwrap().bounds.height >= 80.);
        assert!(ui.node(FIRST).unwrap().bounds.width >= 150.);
        let toggle = ui.node(TOGGLE).unwrap();
        assert!(toggle.bounds.x + toggle.bounds.width <= 260.);
        assert_eq!(toggle.control.name(), "Edit");
        ui.dispatch(field(Field::Body("stale native event".into())));
        let (_, next) = saved(&ui.model().0, 13);
        assert_eq!(next.body_markdown, body);
        assert!(ui.input(TOGGLE, Input::Activate));
        assert_eq!(ui.take_focus(), Some(BODY));
        assert!(
            matches!(&ui.node(BODY).unwrap().control,Control::Editor {value,document_id:48,..} if value==body)
        );
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn knowledge_preview_only_reparses_body_edits_and_escape_returns_focus() {
    use bruhs_ui::text::work;
    let body = "Paragraph **one**\n\nAnother paragraph.";
    let mut ui = Session::new(Draft(Form::new(None, 42)), 640., 460.);
    assert!(ui.input(BODY, Input::Edit(body.into())));
    work::take();
    assert!(ui.input(TOGGLE, Input::Activate));
    assert_eq!(work::take().source_bytes, body.len());
    let first = preview(&ui).clone();
    ui.resize(260., 185.);
    ui.redraw();
    assert!(ui.input(FIRST, Input::Edit("Revised title".into())));
    assert!(ui.input(TAGS, Input::Edit("Draft, #Local".into())));
    assert!(ui.input(FIRST, Input::Activate));
    assert_eq!(ui.take_focus(), Some(PREVIEW));
    assert!(first.same_document(preview(&ui)));
    assert!(ui.input(PREVIEW, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(BODY));
    assert!(!ui.model().0.previewing());
    assert!(ui.input(TOGGLE, Input::Activate));
    assert!(first.same_document(preview(&ui)));
    assert_eq!(work::take().source_bytes, 0);
    assert!(ui.input(TOGGLE, Input::Activate));
    let changed = "A new **body**";
    assert!(ui.input(BODY, Input::Edit(changed.into())));
    assert_eq!(work::take().source_bytes, 0);
    assert!(ui.input(TOGGLE, Input::Activate));
    assert_eq!(work::take().source_bytes, changed.len());
    assert!(!first.same_document(preview(&ui)));
    assert_eq!(preview(&ui).text(), "A new body");
    let (_, next) = saved(&ui.model().0, 5);
    assert_eq!(next.title, "Revised title");
    assert_eq!(next.tags, ["draft", "local"]);
    assert_eq!(next.body_markdown, changed);
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
fn open_document(path: &std::path::Path) -> Session<Sidebar> {
    let doc = KnowledgeDocument::new("Citrus trees", "Graft branches", 1);
    std::fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({"threads":[],"knowledge_documents":[doc]})).unwrap(),
    )
    .unwrap();
    let mut ui = crate::dock::library::tests::editable(path);
    ui.resize(1280., 820.);
    assert!(ui.input("knowledge-list", Input::Activate));
    ui
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_inline_opens_the_selected_saved_document_ready_to_edit() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = open_document(&dir.path().join("workspace.json"));
    let title = ui
        .node(FIRST)
        .expect("Saved Knowledge document requires a second Edit action");
    assert!(matches!(&title.control,Control::Field{value,..} if value=="Citrus trees"));
    assert_eq!(ui.take_focus(), Some(FIRST));
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.input(FIRST, Input::Activate));
    assert_eq!(ui.take_focus(), Some(BODY));
    assert!(ui.node("knowledge-search").is_some());
    assert!(!ui.input("knowledge-save", Input::Activate));
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_inline_preview_retains_unsaved_text_until_explicit_discard() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut ui = open_document(&path);
    let before = std::fs::read(&path).unwrap();
    if ui.node(BODY).is_none() {
        assert!(ui.input("knowledge-edit", Input::Activate));
    }
    let unsaved = "### New 🍊";
    assert!(ui.input(BODY, Input::Edit(unsaved.into())));
    assert!(ui.input(TOGGLE, Input::Activate));
    assert!(
        ui.dialog_bounds().is_none(),
        "Preview puts the unsaved document in a modal editor"
    );
    assert!(ui.node(PREVIEW).is_some());
    assert!(ui.input(PREVIEW, Input::Cancel));
    assert_eq!(ui.take_focus(), Some(BODY));
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-resume", Input::Activate));
    ui.resize(390., 560.);
    assert!(matches!(&ui.node(BODY).unwrap().control,Control::Editor{value,..} if value==unsaved));
    assert!(ui.input(BODY, Input::Cancel));
    assert!(ui.input("knowledge-discard", Input::Activate));
    assert!(ui.node(BODY).is_none());
    assert!(ui.node("knowledge-list").is_some());
    assert_eq!(std::fs::read(path).unwrap(), before);
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn knowledge_inline_saves_twice_then_reopens_the_filtered_document() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut ui = open_document(&path);
    if ui.node(BODY).is_none() {
        assert!(ui.input("knowledge-edit", Input::Activate));
    }
    let read = || {
        serde_json::from_slice::<serde_json::Value>(&std::fs::read(&path).unwrap()).unwrap()
            ["knowledge_documents"][0]
            .clone()
    };
    let original = read();
    for (index, body) in ["Spring", "Summer"].into_iter().enumerate() {
        assert!(ui.input(BODY, Input::Edit(body.into())));
        assert!(ui.shortcut(peel::Shortcut::character('s', false, false), Some(BODY)));
        let mut jobs = ui.take_requests();
        assert_eq!(jobs.len(), 1);
        assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
        let editor = ui
            .node(BODY)
            .expect("Saving a revision closed the document editor");
        assert!(matches!(&editor.control,Control::Editor{value,..} if value==body));
        assert!(ui.dialog_bounds().is_none());
        assert!(!ui.input("knowledge-save", Input::Activate));
        let doc = read();
        assert_eq!(doc["id"], original["id"]);
        assert_eq!(doc["versions"].as_array().unwrap().len(), index + 1);
        assert_eq!(doc["body_markdown"], body);
    }
    assert!(ui.input("knowledge-back", Input::Activate));
    assert!(ui.input("knowledge-search", Input::Edit("Summer".into())));
    assert!(ui.input("knowledge-search", Input::Activate));
    assert!(matches!(&ui.node(BODY).unwrap().control,Control::Editor{value,..} if value=="Summer"));
    assert_eq!(ui.take_focus(), Some(FIRST));
}

#[cfg(target_os = "macos")]
#[test]
fn saved_document_actions_do_not_retarget_on_filter_or_navigation() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let docs = ["Citrus", "Orchard"].map(|title| KnowledgeDocument::new(title, "Body", 1));
    let data = serde_json::json!({"knowledge_documents":docs});
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let mut ui = crate::dock::library::tests::editable(&path);
    ui.resize(1280., 820.);
    let search = |ui: &mut Session<Sidebar>, phrase: &str| {
        assert!(ui.input("knowledge-search", Input::Edit(phrase.into())))
    };
    search(&mut ui, "Citrus");
    assert!(ui.input("knowledge-search", Input::Activate));
    let [links, delete, back] =
        ["knowledge-links", "knowledge-delete", "knowledge-back"].map(|key| {
            let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
                panic!()
            };
            action.clone()
        });
    search(&mut ui, "Orchard");
    assert!(ui.input("knowledge-search", Input::Activate));
    assert_eq!(ui.take_focus(), Some(FIRST));
    ui.dispatch(delete);
    ui.dispatch(links);
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.take_requests().is_empty());
    search(&mut ui, "Citrus");
    assert!(ui.input(BODY, Input::Edit("Changed while hidden".into())));
    ui.dispatch(back);
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.node("knowledge-search").is_none());
    assert!(ui.input("knowledge-save", Input::Activate));
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(
        saved["knowledge_documents"][0],
        data["knowledge_documents"][0]
    );
    assert_eq!(
        saved["knowledge_documents"][1]["body_markdown"],
        "Changed while hidden"
    );
    assert!(
        matches!(&ui.node("knowledge-search").unwrap().control,Control::Field{value,..} if value=="Citrus")
    );
    assert!(
        matches!(&ui.node(FIRST).unwrap().control,Control::Field{value,..} if value=="Orchard")
    );
    assert!(ui.input("knowledge-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some("knowledge-search"));
}
