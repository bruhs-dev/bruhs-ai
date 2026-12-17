use super::*;
use crate::chat::Event;
use bruhs_models::logic::attachments::UploadedFile;

fn live(project: &str) -> Sidebar {
    crate::chat::build(
        project.into(),
        Some(std::env::temp_dir().to_string_lossy().into_owned()),
        "codex/test".into(),
        Box::new(|_| panic!("read started a turn")),
    )
}

fn list(model: &Sidebar, offset: usize) -> MobileThreadPage {
    let reply = model
        .phone_read(&MobileRead::Threads { offset })
        .expect("missing phone list");
    assert!(serde_json::to_vec(&reply).unwrap().len() <= RESPONSE_BYTES);
    let MobileReadReply::Threads(page) = reply else {
        panic!()
    };
    page
}

fn snapshot(model: &Sidebar, before: Option<usize>) -> MobileThreadSnapshot {
    let read = MobileRead::Thread {
        thread_id: model.current.clone(),
        before,
    };
    let reply = model.phone_read(&read).expect("missing phone transcript");
    assert!(serde_json::to_vec(&reply).unwrap().len() <= RESPONSE_BYTES);
    let MobileReadReply::Thread(page) = reply else {
        panic!()
    };
    *page
}

#[test]
fn phone_project_scope_excludes_general_imported_archived_and_inconsistent_threads() {
    let mut model = live("Repo");
    let id = model.current.clone();
    let read = MobileRead::Thread {
        thread_id: id.clone(),
        before: None,
    };
    let thread = model.threads.get_mut(&id).unwrap();
    thread.reply.begin("Question".into(), vec![]);
    thread.reply.apply(Event::Text("Visible".into()));
    thread.reply.finish(false, None);
    assert_eq!(list(&model, 0).threads.len(), 1);
    let row = snapshot(&model, None).messages.pop().unwrap();
    let message = MobileRead::Message {
        thread_id: id.clone(),
        index: row.index,
        reference: row.reference,
        offset: 0,
        revision: None,
    };
    assert!(model.phone_read(&message).is_some());
    let hidden = |model: &Sidebar| {
        assert!(list(model, 0).threads.is_empty());
        assert!(model.phone_read(&read).is_none());
        assert!(model.phone_read(&message).is_none());
    };
    model.threads.get_mut(&id).unwrap().project = None;
    hidden(&model);
    model.threads.get_mut(&id).unwrap().project = Some(0);
    let thread = model.threads.remove(&id).unwrap();
    model.archive.threads.insert(id.clone(), thread);
    hidden(&model);
    let mut thread = model.archive.threads.remove(&id).unwrap();
    let root = thread.reply.project_path().to_owned();
    thread.reply.set_project_path(Some(format!("{root}-other")));
    model.threads.insert(id.clone(), thread);
    hidden(&model);
    let thread = model.threads.get_mut(&id).unwrap();
    let private = thread
        .reply
        .checkpoint()
        .into_iter()
        .map(|m| std::sync::Arc::new((*m).clone().transcript_only()))
        .collect();
    thread.reply = crate::snapshot::History::recovered(private, root);
    thread.reply.begin("Later".into(), vec![]);
    hidden(&model);
    assert!(list(&live(""), 0).threads.is_empty());
    for unsupported in [
        MobileRead::Projects,
        MobileRead::Terminal,
        MobileRead::Console,
    ] {
        assert!(model.phone_read(&unsupported).is_none());
    }
}

#[test]
fn phone_transcript_hides_unsent_and_private_payloads_and_bounds_labels() {
    let mut model = live(&"🍊".repeat(500));
    let thread = model.threads.get_mut(&model.current).unwrap();
    thread.title = "Title\n".repeat(200);
    thread.draft = "private draft".into();
    thread.reply.begin(
        "public question".into(),
        vec![UploadedFile {
            name: "private.txt".into(),
            path: "/private/path".into(),
        }],
    );
    thread
        .reply
        .apply(Event::Thinking("private thinking".into()));
    thread.reply.apply(Event::Tool(
        serde_json::from_str(
            r#"{"id":"example","tool":"exec","input":"private command","output":"private output"}"#,
        )
        .unwrap(),
    ));
    thread.reply.finish(false, Some("private error".into()));
    let snapshot = snapshot(&model, None);
    assert_eq!(snapshot.thread.last_turn, Some(MobileTurn::Failed));
    assert_eq!(snapshot.messages[0].text, "public question");
    assert!(snapshot.messages[1].notice.is_some());
    assert!(!snapshot.messages[1].text.is_empty());
    assert!(!serde_json::to_string(&snapshot)
        .unwrap()
        .contains("private"));
    assert!(snapshot.thread.project.len() <= 512 && snapshot.thread.title.len() <= 512);
    assert!(!snapshot.thread.title.contains('\n'));
}

#[test]
fn phone_message_pages_reject_stale_references_revisions_and_non_utf8_boundaries() {
    let mut model = live("Repo");
    let id = model.current.clone();
    let reply = &mut model.threads.get_mut(&id).unwrap().reply;
    let body = format!("a{}end", "🍊".repeat(TEXT_BYTES / 2));
    reply.begin("Question".into(), vec![]);
    reply.apply(Event::Text(body.clone()));
    let current = snapshot(&model, None);
    let last = current.messages.last().unwrap();
    assert!(last.streaming);
    assert!(matches!(
        current.thread.last_turn,
        Some(MobileTurn::Running { .. })
    ));
    assert!(last.byte_offset > 0 && last.text.len() <= TEXT_BYTES);
    assert_eq!(last.text, &body[last.byte_offset..]);
    let read = |offset, revision| MobileRead::Message {
        thread_id: id.clone(),
        index: last.index,
        reference: last.reference.clone(),
        offset,
        revision,
    };
    let MobileReadReply::Text(first) = model.phone_read(&read(0, None)).unwrap() else {
        panic!()
    };
    let next = first.next_offset.unwrap();
    assert_eq!(&body[..next], first.text);
    assert!(next < TEXT_BYTES);
    assert!(model.phone_read(&read(next, None)).is_none());
    assert!(model
        .phone_read(&read(next, Some("stale".to_owned())))
        .is_none());
    assert!(model
        .phone_read(&read(2, Some(first.revision.clone())))
        .is_none());
    assert!(model
        .phone_read(&read(usize::MAX, Some(first.revision.clone())))
        .is_none());
    let MobileReadReply::Text(second) = model
        .phone_read(&read(next, Some(first.revision.clone())))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(second.revision, first.revision);
    assert_eq!(second.offset, first.text.len());
    let MobileReadReply::Text(third) = model
        .phone_read(&read(
            second.next_offset.unwrap(),
            Some(first.revision.clone()),
        ))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(third.next_offset, None);
    assert_eq!(first.text + &second.text + &third.text, body);
    model
        .threads
        .get_mut(&id)
        .unwrap()
        .reply
        .apply(Event::Text("updated".into()));
    assert!(model.phone_read(&read(0, None)).is_none());
    assert!(model
        .phone_read(&read(next, Some(first.revision)))
        .is_none());
}

#[test]
fn phone_snapshot_paging_keeps_order_and_bounds_escaped_bytes() {
    let mut model = live("Repo");
    let id = model.current.clone();
    let history = &mut model.threads.get_mut(&id).unwrap().reply;
    for i in 0..PAGE_SIZE {
        history.begin(format!("Question {i}"), vec![]);
        history.apply(Event::Text(format!("Answer {i}")));
        history.finish(false, None);
    }
    history.begin("Large".into(), vec![]);
    history.apply(Event::Text("\u{0000}".repeat(TEXT_BYTES * 2)));
    history.finish(true, None);
    let page = snapshot(&model, None);
    assert!(page.messages.len() < PAGE_SIZE);
    assert_eq!(page.thread.last_turn, Some(MobileTurn::Stopped));
    assert_eq!(
        page.messages.last().unwrap().notice.as_deref(),
        Some("Response stopped.")
    );
    let mut end = PAGE_SIZE * 2 + 2;
    while end > 0 {
        let page = snapshot(&model, Some(end));
        assert!(!page.messages.is_empty() && page.messages.len() <= PAGE_SIZE);
        let start = end - page.messages.len();
        assert!(page.messages.iter().map(|m| m.index).eq(start..end));
        assert_eq!(page.next_before, (start > 0).then_some(start));
        end = start;
    }
    assert!(snapshot(&model, Some(0)).messages.is_empty());
    assert!(model
        .phone_read(&MobileRead::Thread {
            thread_id: id,
            before: Some(usize::MAX)
        })
        .is_none());
}

#[test]
fn phone_thread_offsets_count_only_visible_projects() {
    let mut ui = peel::Session::new(live("Repo"), 1280., 720.);
    for _ in 0..PAGE_SIZE {
        ui.dispatch(crate::Action::NewThread {
            inherit_project: true,
        });
    }
    let first = list(ui.model(), 0);
    assert_eq!(first.threads.len(), PAGE_SIZE);
    assert_eq!(first.next_offset, Some(PAGE_SIZE));
    let second = list(ui.model(), first.next_offset.unwrap());
    assert_eq!(second.threads.len(), 1);
    assert_eq!(second.next_offset, None);
    assert_eq!(second.threads[0].id, ui.model().current);
    assert!(list(ui.model(), usize::MAX).threads.is_empty());
}

#[test]
fn phone_legacy_failure_body_is_private_on_both_read_routes() {
    let mut model = live("Repo");
    let thread = model.threads.get_mut(&model.current).unwrap();
    thread.reply.begin("Question".into(), vec![]);
    thread
        .reply
        .apply(Event::Text("Agent error: private path".into()));
    thread.reply.finish(false, Some("private path".into()));
    let row = snapshot(&model, None).messages.pop().unwrap();
    assert!(!row.text.contains("private path"));
    let reply = model
        .phone_read(&MobileRead::Message {
            thread_id: model.current.clone(),
            index: row.index,
            reference: row.reference,
            offset: 0,
            revision: None,
        })
        .unwrap();
    assert!(!serde_json::to_string(&reply)
        .unwrap()
        .contains("private path"));
}
