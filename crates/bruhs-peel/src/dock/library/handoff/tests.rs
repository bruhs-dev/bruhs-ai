use super::*;
use crate::{chat, dock::library::tests::editable};
use bruhs_models::{document_agent_prompt, source_clip_agent_prompt, KnowledgeCitation};
use peel::{App, Control, Input, Session};
use std::fs;

fn fixture(path: &Path) -> (KnowledgeDocument, SourceClip) {
    let mut source = SourceClip::new("Notes", "https://example.invalid", "Source body", 1);
    source.author = "Avery".into();
    let mut doc = KnowledgeDocument::new("Orchard", "First line\nSecond line", 2);
    doc.citations.push(KnowledgeCitation {
        clip_id: source.id.clone(),
        locator: "Page 12".into(),
        note: "context".into(),
    });
    fs::write(
        path,
        serde_json::to_vec(&serde_json::json!({
            "threads": [],
            "knowledge_documents": [doc],
            "source_clips": [source],
        }))
        .unwrap(),
    )
    .unwrap();
    (doc, source)
}

fn draft(ui: &Session<impl App>) -> &str {
    let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
        panic!("expected composer")
    };
    value
}

fn launch(ui: &mut Session<impl App>) {
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(5)));
    let mut jobs = crate::chat::work(ui);
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
}

#[test]
fn ask_document_uses_current_citations_and_ignores_stale_navigation() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let (doc, source) = fixture(&path);
    let original = fs::read(&path).unwrap();
    let mut ui = editable(&path);
    ui.dispatch(edit(Edit::Ask));
    assert!(ui.node("knowledge-search").is_some());
    assert!(ui.input("knowledge-list", Input::Open(0)));
    assert!(ui.input("library-reload", Input::Activate));
    ui.dispatch(edit(Edit::Ask));
    assert!(ui.model().threads[&ui.model().current].draft.is_empty());
    let job = ui.take_requests().pop().unwrap();
    assert!(ui.complete(job.run().unwrap()));
    ui.resize(390., 720.);
    assert!(ui.input("knowledge-ask", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    let prompt = document_agent_prompt(&doc, &[source]);
    assert!(prompt.contains("Page 12"));
    assert_eq!(draft(&ui), prompt);
    ui.dispatch(edit(Edit::Ask));
    assert_eq!(draft(&ui), prompt);
    assert!(ui.take_requests().is_empty());
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn ask_source_appends_to_a_draft_without_moving_chips_or_dropping_files() {
    use bruhs_models::logic::{
        attachments::UploadedFile,
        context_chip::{ChipKind, ContextChip},
    };
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let (_, source) = fixture(&path);
    let attachment = dir.path().join("note.txt");
    fs::write(&attachment, "local").unwrap();
    let mut model = chat::build(
        "Demo".into(),
        None,
        "codex/test".into(),
        Box::new(|_| panic!("unexpected send")),
    );
    model.dock.library.source = Some(path);
    model.live.as_mut().unwrap().store = Some(chat::FileStore::new(
        |name, _| {
            Ok(UploadedFile {
                name: name.into(),
                path: "local-copy".into(),
            })
        },
        |_| true,
    ));
    let chip = ContextChip {
        id: "citation".into(),
        start: 0,
        end: 9,
        kind: ChipKind::File {
            path: "note.txt".into(),
        },
    };
    let thread = model.threads.get_mut(&model.current).unwrap();
    let key = thread.key;
    thread.draft = "@note.txt 🍊".into();
    thread.chips.push(chip.clone());
    let mut ui = Session::new(model, 1280., 780.);
    ui.take_requests();
    ui.dispatch(Action::Files(chat::FileEvent::Picked(
        key,
        Ok(vec![attachment]),
    )));
    let upload = ui.take_requests().pop().unwrap();
    assert!(ui.complete(upload.run().unwrap()));
    launch(&mut ui);
    assert!(ui.input("knowledge-list", Input::Open(1)));
    assert!(ui.input("knowledge-ask", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(
        draft(&ui),
        format!("@note.txt 🍊\n\n{}", source_clip_agent_prompt(&source))
    );
    assert_eq!(ui.model().threads[&ui.model().current].chips, [chip]);
    assert_eq!(ui.node("file-name").unwrap().control.name(), "note.txt");
    assert_eq!(ui.node("file-status").unwrap().control.name(), "Ready");
    assert!(ui.take_requests().is_empty());
}

#[test]
fn ask_checkpoints_an_unsent_prompt_before_immediate_close() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let (doc, source) = fixture(&path);
    let open = || {
        let files = chat::FileStore::new(|_, _| panic!("unexpected file"), |_| false);
        let model = chat::desktop_with_files(
            Some(dir.path()),
            Some(dir.path()),
            "codex/test".into(),
            |_| panic!("unexpected model lookup"),
            None,
            chat::DesktopServices::from(files).with_desktop_workspace(path.clone()),
            |_| panic!("unexpected send"),
        )
        .unwrap();
        Session::new(model, 1280., 780.)
    };
    let mut ui = open();
    ui.take_requests();
    launch(&mut ui);
    assert!(ui.input("knowledge-list", Input::Open(0)));
    assert!(ui.input("knowledge-ask", Input::Activate));
    let jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(jobs[0].delay().is_some());
    drop(ui);
    assert_eq!(draft(&open()), document_agent_prompt(&doc, &[source]));
}

#[test]
fn stale_ask_cannot_overwrite_a_composer_while_streaming_or_editing_the_queue() {
    struct Pending;
    impl chat::Turn for Pending {
        fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> std::task::Poll<chat::Event> {
            std::task::Poll::Pending
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    fixture(&path);
    let mut model = chat::build(
        "Demo".into(),
        None,
        "codex/test".into(),
        Box::new(|request| {
            assert_eq!(request.prompt, "running");
            Box::new(Pending)
        }),
    );
    model.dock.library.source = Some(path);
    let mut ui = Session::new(model, 1280., 780.);
    ui.take_requests();
    for text in ["running", "queued"] {
        assert!(ui.input("draft", Input::Edit(text.into())));
        assert!(ui.input("send", Input::Activate));
    }
    assert!(ui.input("draft", Input::Edit("prior draft".into())));
    assert!(ui.input("queued", Input::Activate));
    assert_eq!(draft(&ui), "queued");
    launch(&mut ui);
    assert!(ui.input("knowledge-list", Input::Open(0)));
    assert!(!ui.input("knowledge-ask", Input::Activate));
    ui.dispatch(edit(Edit::Ask));
    assert!(ui.node("knowledge-detail").is_some());
    assert!(ui.input("library-chat", Input::Activate));
    assert_eq!(draft(&ui), "queued");
    assert_eq!(ui.node("send").unwrap().control.name(), "Save");
    assert!(ui.input("queue-cancel", Input::Activate));
    assert_eq!(draft(&ui), "prior draft");
}
