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
