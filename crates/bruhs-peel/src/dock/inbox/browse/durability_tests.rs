use super::{
    tests::{answer, desktop, launch},
    *,
};
use peel::{Input, Session};
use std::{cell::RefCell, rc::Rc};

fn compose(service: InboxService) -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(service);
    let mut ui = Session::new(model, 1280., 760.);
    launch(&mut ui);
    assert!(ui.input("mail-new", Input::Activate));
    assert!(ui.input("mail-write-body", Input::Edit("Initial".into())));
    assert!(ui.input("mail-write-body", Input::Edit("Final 🍊".into())));
    ui
}

#[test]
fn connected_inbox_quit_flushes_the_latest_edit_without_replaying_a_server_write() {
    for other_page in [true, false] {
        let closed = Rc::new(RefCell::new(Vec::new()));
        let copy = closed.clone();
        let service = InboxService::new(|r| async move {
            match r {
                InboxRequest::Compose(request) => {
                    assert!(matches!(request.operation, mail::Operation::Save { .. }));
                    std::future::pending().await
                }
                _ => answer(r),
            }
        })
        .with_draft_flush(move |checkpoint| copy.borrow_mut().push(checkpoint));
        let mut ui = compose(service);
        ui.poll_local(|| {});
        if other_page {
            ui.dispatch(action(Event::Chat));
            assert!(ui.node("draft").is_some());
        }
        drop(ui);
        let saved = closed.borrow();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].scope.host, "host");
        assert_eq!(saved[0].scope.mailbox, "a");
        assert_eq!(saved[0].writing.as_ref().unwrap().body, "Initial");
        assert_eq!(saved[0].content.body, "Final 🍊");
    }
}

#[test]
fn connected_inbox_switching_to_chat_completes_coalesced_saves_without_stealing_focus() {
    let writes = Rc::new(RefCell::new(Vec::new()));
    let seen = writes.clone();
    let service = InboxService::new(move |r| {
        let result = if let InboxRequest::Compose(request) = r {
            let mail::Operation::Save {
                client,
                local,
                reply,
                content,
            } = request.operation
            else {
                panic!("unexpected operation")
            };
            seen.borrow_mut().push(content.body.clone());
            let revision = local.unwrap_or_default() + 1;
            InboxData {
                compose: Some(Box::new(mail::Result {
                    draft: Some(mail::Draft {
                        client,
                        local: Some(revision),
                        revision,
                        reply,
                        content,
                        dirty: false,
                        pending: false,
                        consumed: false,
                        latest: None,
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            }
        } else {
            answer(r)
        };
        std::future::ready(result)
    })
    .with_draft_flush(|_| panic!("A clean draft was flushed twice"));
    let mut ui = compose(service);
    ui.dispatch(action(Event::Chat));
    assert_eq!(ui.take_focus(), Some("draft"));
    for _ in 0..4 {
        ui.poll_local(|| {});
    }
    assert_eq!(ui.take_focus(), None);
    assert!(ui.node("draft").is_some());
    assert_eq!(&*writes.borrow(), &["Initial", "Final 🍊"]);
    assert!(ui.model().dock.inbox.composer.is_none());
}

#[test]
fn connected_inbox_file_chooser_and_remove_are_bound_to_their_original_editor() {
    let count = Rc::new(RefCell::new(vec![]));
    let seen = count.clone();
    let mut ui = desktop(move |r| {
        let InboxRequest::Compose(request) = r else {
            return answer(r);
        };
        let mail::Operation::Files {
            client,
            local,
            reply,
            mut content,
            change,
        } = request.operation
        else {
            panic!("unexpected write")
        };
        let files = match change {
            mail::FileChange::Add(paths) => {
                assert_eq!(paths, vec![std::path::PathBuf::from("synthetic.txt")]);
                content.attachments.push("server".into());
                vec![mail::Attachment {
                    id: "local".into(),
                    uploaded: true,
                    name: "synthetic.txt".into(),
                    size: 7,
                }]
            }
            mail::FileChange::Remove(id) => {
                assert_eq!(id, "local");
                content.attachments.clear();
                vec![]
            }
        };
        seen.borrow_mut().push(files.len());
        let revision = local.unwrap_or_default() + 1;
        InboxData {
            compose: Some(Box::new(mail::Result {
                draft: Some(mail::Draft {
                    client,
                    local: Some(revision),
                    revision,
                    reply,
                    content,
                    dirty: false,
                    pending: false,
                    consumed: false,
                    latest: None,
                }),
                files,
                ..Default::default()
            })),
            ..Default::default()
        }
    });
    launch(&mut ui);
    assert!(ui.input("mail-new", Input::Activate));
    assert!(ui.input("mail-attach", Input::Activate));
    let stale = ui.take_file_prompt().unwrap();
    ui.dispatch(action(Event::Chat));
    launch(&mut ui);
    assert!(ui.input("mail-new", Input::Activate));
    assert!(ui.complete(stale.finish(Ok(vec!["old.txt".into()])).unwrap()));
    assert!(count.borrow().is_empty());
    assert!(ui.input("mail-attach", Input::Activate));
    let pick = ui.take_file_prompt().unwrap();
    assert!(ui.complete(pick.finish(Ok(vec!["synthetic.txt".into()])).unwrap()));
    ui.poll_local(|| {});
    assert!(ui
        .node("mail-file-name")
        .unwrap()
        .control
        .name()
        .contains("synthetic.txt"));
    assert!(ui.input("mail-file-remove", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("mail-file-name").is_none());
    assert_eq!(&*count.borrow(), &[1, 0]);
}

#[test]
fn connected_inbox_edit_during_an_upload_retry_keeps_the_acknowledged_attachment() {
    let mut ui = desktop(move |r| {
        let InboxRequest::Compose(request) = r else {
            return answer(r);
        };
        let file = mail::Attachment {
            id: "local".into(),
            uploaded: matches!(&request.operation, mail::Operation::Save { .. }),
            name: "sample.txt".into(),
            size: 12,
        };
        let result = match request.operation {
            mail::Operation::List { .. } => mail::Result {
                drafts: Some(mail::Listing {
                    page: 0,
                    revision: None,
                    more: false,
                    rows: vec![mail::PageRow {
                        client: "local-draft".into(),
                        recipients: String::new(),
                        subject: "Offline".into(),
                        pending: false,
                        device: true,
                    }],
                }),
                ..Default::default()
            },
            mail::Operation::Open(client) => mail::Result {
                draft: Some(mail::Draft {
                    client,
                    local: Some(1),
                    revision: 0,
                    content: Default::default(),
                    dirty: true,
                    reply: None,
                    pending: false,
                    consumed: false,
                    latest: None,
                }),
                files: vec![file],
                ..Default::default()
            },
            mail::Operation::Save {
                client,
                local,
                reply,
                mut content,
            } => {
                if local == Some(1) {
                    content.attachments.push("uploaded".into());
                } else {
                    assert_eq!(
                        content.attachments,
                        ["uploaded"],
                        "A newer edit lost the uploaded file"
                    );
                    assert_eq!(content.body, "Latest");
                }
                let revision = local.unwrap() + 1;
                mail::Result {
                    draft: Some(mail::Draft {
                        client,
                        local: Some(revision),
                        revision,
                        reply,
                        content,
                        dirty: false,
                        pending: false,
                        consumed: false,
                        latest: None,
                    }),
                    files: vec![file],
                    ..Default::default()
                }
            }
            _ => panic!("Unexpected draft operation"),
        };
        InboxData {
            compose: Some(Box::new(result)),
            ..Default::default()
        }
    });
    launch(&mut ui);
    assert!(ui.input("mail-drafts", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("mail-draft-list", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.input("mail-save", Input::Activate));
    assert!(ui.input("mail-write-body", Input::Edit("Latest".into())));
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    assert!(ui.node("mail-file-name").is_some());
}

#[test]
fn connected_inbox_lists_each_attachment_with_its_own_state_and_guarded_removal() {
    let removed = Rc::new(RefCell::new(Vec::new()));
    let log = removed.clone();
    let reply_to = move |r| {
        let InboxRequest::Compose(request) = r else {
            return answer(r);
        };
        let mail::Operation::Files {
            client,
            local,
            reply,
            mut content,
            change,
        } = request.operation
        else {
            panic!("Only an explicit attachment change was expected")
        };
        let mut files = vec![
            mail::Attachment {
                uploaded: false,
                id: "local-1".into(),
                name: "notes.txt".into(),
                size: 1,
            },
            mail::Attachment {
                uploaded: true,
                id: "local-2".into(),
                name: "notes.txt".into(),
                size: 12,
            },
        ];
        match change {
            mail::FileChange::Add(paths) => {
                assert_eq!(paths.len(), 2);
                content.attachments.push("remote-2".into());
            }
            mail::FileChange::Remove(id) => {
                log.borrow_mut().push(id.clone());
                assert_eq!(id, "local-1");
                files.remove(0);
            }
        }
        InboxData {
            compose: Some(Box::new(mail::Result {
                draft: Some(mail::Draft {
                    client,
                    local: Some(local.unwrap_or_default() + 1),
                    revision: 3,
                    reply,
                    content,
                    dirty: files.len() == 2,
                    pending: false,
                    consumed: false,
                    latest: None,
                }),
                files,
                ..Default::default()
            })),
            ..Default::default()
        }
    };
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(InboxService::new(move |r| std::future::ready(reply_to(r))));
    let mut ui = Session::with_scroll_areas(model, 1280., 760.);
    launch(&mut ui);
    assert!(ui.input("mail-new", Input::Activate));
    assert!(ui.input("mail-attach", Input::Activate));
    let pick = ui.take_file_prompt().unwrap();
    assert!(ui.complete(
        pick.finish(Ok(vec!["one/notes.txt".into(), "two/notes.txt".into()]))
            .unwrap()
    ));
    ui.poll_local(|| {});
    assert!(
        ui.node("mail-file-name-2").is_some(),
        "The composer hid all but one attachment in a pager"
    );
    for width in [1280., 410., 320.] {
        ui.resize(width, 440.);
        for (name, detail, remove, position, metadata) in [
            (
                "mail-file-name",
                "mail-file-status",
                "mail-file-remove",
                "1 of 2",
                "1 byte  Waiting to upload",
            ),
            (
                "mail-file-name-2",
                "mail-file-status-2",
                "mail-file-remove-2",
                "2 of 2",
                "12 bytes  Uploaded",
            ),
        ] {
            let filename = ui.node(name).unwrap();
            assert_eq!(filename.control.name(), "notes.txt");
            assert_eq!(filename.scroll, Some("mail-compose-scroll"));
            let status = ui.node(detail).unwrap();
            assert_eq!(status.control.name(), metadata);
            let button = ui.node(remove).unwrap();
            let label = button.control.accessibility_label().unwrap();
            assert!(label.contains("notes.txt") && label.contains(position));
            assert!(button.control.is_enabled());
            assert!(filename.group.is_some());
            assert_eq!(filename.group, status.group);
            assert_eq!(filename.group, button.group);
            assert!(button.bounds.height >= 28.);
        }
    }
    let peel::Control::Button { action: stale, .. } =
        &ui.node("mail-file-remove-2").unwrap().control
    else {
        panic!("Remove button")
    };
    let stale = stale.clone();
    assert!(ui.input("mail-file-remove", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        ui.node("mail-file-status").unwrap().control.name(),
        "12 bytes  Uploaded"
    );
    assert!(ui.node("mail-file-name-2").is_none());
    ui.dispatch(stale);
    assert_eq!(&*removed.borrow(), &["local-1"]);
}

#[test]
fn connected_inbox_unresolved_send_locks_every_attachment_and_keeps_status_visible() {
    let mut ui = desktop(|r| {
        let InboxRequest::Compose(request) = r else {
            return answer(r);
        };
        let result = match request.operation {
            mail::Operation::List { .. } => mail::Result {
                drafts: Some(mail::Listing {
                    page: 0,
                    revision: None,
                    more: false,
                    rows: vec![mail::PageRow {
                        client: "locked".into(),
                        recipients: String::new(),
                        subject: "Locked".into(),
                        pending: true,
                        device: true,
                    }],
                }),
                ..Default::default()
            },
            mail::Operation::Open(client) => mail::Result {
                draft: Some(mail::Draft {
                    client,
                    local: Some(1),
                    revision: 1,
                    content: Default::default(),
                    dirty: true,
                    reply: None,
                    pending: true,
                    consumed: false,
                    latest: None,
                }),
                files: (1..=20)
                    .map(|n| mail::Attachment {
                        uploaded: false,
                        id: n.to_string(),
                        name: format!("local {n}.txt"),
                        size: 0,
                    })
                    .collect(),
                ..Default::default()
            },
            _ => panic!("A pending operation must not change attachments or send"),
        };
        InboxData {
            compose: Some(Box::new(result)),
            ..Default::default()
        }
    });
    launch(&mut ui);
    for key in ["mail-drafts", "mail-draft-list"] {
        assert!(ui.input(key, Input::Activate));
        ui.poll_local(|| {});
    }
    assert_eq!(ui.take_focus(), Some("mail-check-send"));
    assert!(
        ui.node("mail-file-status-20").is_some(),
        "The last pending file had no visible upload state"
    );
    for key in ["mail-file-remove", "mail-file-remove-20"] {
        assert!(!ui.node(key).unwrap().control.is_enabled());
        assert!(!ui.input(key, Input::Activate));
    }
    for key in ["mail-attach", "mail-send", "mail-review", "mail-write-body"] {
        assert!(ui.node(key).is_none());
    }
}
