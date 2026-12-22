use super::{
    tests::{answer, body, desktop, items, launch, NEWEST},
    *,
};
use bruhs_models::{connections::ServiceProvider::Gmail, mail::*};
use peel::{Control, Input, Session};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn settle(ui: &mut Session<Sidebar>) {
    for _ in 0..5 {
        ui.poll_local(|| {});
    }
}

fn field(ui: &Session<Sidebar>, key: Key) -> &str {
    match &ui.node(key).unwrap().control {
        Control::Field { value, .. } | Control::Editor { value, .. } => value,
        _ => panic!("Expected email editor"),
    }
}

fn saved(
    client: String,
    reply: Option<MailReplyTarget>,
    content: MailComposeContent,
    rev: i64,
) -> mail::Draft {
    mail::Draft {
        client,
        local: Some(rev),
        revision: rev,
        reply,
        content,
        dirty: false,
        pending: false,
        consumed: false,
        latest: None,
    }
}

fn data(draft: mail::Draft, review: Option<MailSendReview>) -> InboxData {
    InboxData {
        compose: Some(Box::new(mail::Result {
            draft: Some(draft),
            review,
            ..Default::default()
        })),
        ..Default::default()
    }
}

#[test]
fn connected_inbox_reply_all_targets_the_selected_message_and_retains_edits_during_save() {
    let writes = Rc::new(RefCell::new(vec![]));
    let record = writes.clone();
    let mut ui = desktop(move |r| {
        let InboxRequest::Compose(request) = r else {
            let mut result = answer(r);
            if let Some(thread) = &mut result.thread {
                let t = Arc::make_mut(thread);
                t.conversation.messages[0].id = "selected".into();
                let detail = &mut t.connected_mail.messages[0];
                detail.id = "selected".into();
                let address = |s: &str| MailAddress {
                    name: String::new(),
                    address: s.into(),
                };
                detail.envelope.reply_to = vec![address("reply@example.test")];
                detail.envelope.cc = vec![address("cc@example.test"), address("a@example.test")];
                detail.envelope.subject = "Delivery".into();
            }
            return result;
        };
        assert_eq!(
            request.scope,
            mail::Scope {
                host: "host".into(),
                mailbox: "a".into(),
                provider: Gmail
            }
        );
        let mail::Operation::Save {
            client,
            local,
            reply,
            content,
        } = request.operation
        else {
            panic!("Only save drafts during editing")
        };
        assert_eq!(
            reply,
            Some(MailReplyTarget {
                external_thread_id: "external-0-0".into(),
                message_id: "selected".into()
            })
        );
        record.borrow_mut().push(content.clone());
        data(
            saved(client, reply, content, local.unwrap_or_default() + 1),
            None,
        )
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-older", Input::Activate));
    assert!(ui.input("mail-reply-all", Input::Activate));
    assert_eq!(ui.take_focus(), Some("mail-write-body"));
    assert_eq!(
        field(&ui, "mail-write-to"),
        "reply@example.test, you@example.test"
    );
    assert_eq!(field(&ui, "mail-write-cc"), "cc@example.test");
    assert_eq!(field(&ui, "mail-write-bcc"), "");
    assert_eq!(field(&ui, "mail-write-subject"), "Delivery");
    assert!(ui.input("mail-write-body", Input::Edit("First".into())));
    assert!(ui.input("mail-write-body", Input::Edit("Second".into())));
    assert!(ui.input("mail-write-body", Input::Edit("Final 🍊".into())));
    assert!(ui.input("mail-write-back", Input::Activate));
    settle(&mut ui);
    assert_eq!(writes.borrow().len(), 2);
    assert_eq!(writes.borrow()[1].body, "Final 🍊");
    assert!(body(&ui).text().ends_with("Older saved body"));
    assert_eq!(ui.take_focus(), Some("mail-reply-all"));
    assert!(ui.input("mail-newer", Input::Activate));
    assert!(body(&ui).text().ends_with(NEWEST));
}

#[test]
fn connected_inbox_send_requires_current_preview_and_an_explicit_single_approval() {
    let setup = || {
        let count = Rc::new(Cell::new(0));
        let sends = count.clone();
        let value = RefCell::new(None::<mail::Draft>);
        let mut ui = desktop(move |r| {
            let InboxRequest::Compose(request) = r else {
                return answer(r);
            };
            match request.operation {
                mail::Operation::Save {
                    client,
                    local,
                    reply,
                    content,
                } => {
                    let draft = saved(client, reply, content, local.unwrap_or_default() + 1);
                    *value.borrow_mut() = Some(draft.clone());
                    data(draft, None)
                }
                mail::Operation::Review { client, local } => {
                    let mut draft = value.borrow().clone().unwrap();
                    assert_eq!(draft.local, Some(local));
                    draft.local = Some(local + 1);
                    draft.revision += 1;
                    *value.borrow_mut() = Some(draft.clone());
                    let review = MailSendReview {
                        client_id: client,
                        host_id: "host".into(),
                        mailbox_id: "a".into(),
                        draft_id: "canonical".into(),
                        revision: draft.revision,
                        connection_id: "current".into(),
                        digest: format!("preview-{}", draft.revision),
                        from: MailAddress {
                            name: "A".into(),
                            address: "a@example.test".into(),
                        },
                        content: draft.content.clone(),
                        recipients: draft.content.validate_send().unwrap(),
                        files: vec![],
                        message_id: "message".into(),
                        mime_size_bytes: 12,
                        mime_sha256: "hash".into(),
                    };
                    data(draft, Some(review))
                }
                mail::Operation::Approve {
                    client,
                    local,
                    revision,
                    draft,
                    connection,
                    digest,
                } => {
                    let mut d = value.borrow().clone().unwrap();
                    assert_eq!(client, d.client);
                    assert_eq!(d.local, Some(local));
                    assert_eq!(revision, d.revision);
                    assert_eq!(connection, "current");
                    assert_eq!(draft, "canonical");
                    assert_eq!(digest, format!("preview-{revision}"));
                    assert_eq!(sends.replace(1), 0);
                    d.pending = true;
                    data(d, None)
                }
                _ => panic!("Unexpected email request"),
            }
        });
        launch(&mut ui);
        assert!(ui.input("mail-new", Input::Activate));
        (ui, count)
    };
    let (mut ui, count) = setup();
    assert_eq!(ui.take_focus(), Some("mail-write-to"));
    for (key, text) in [
        ("mail-write-to", "bad"),
        ("mail-write-body", "Hello <script>"),
    ] {
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    settle(&mut ui);
    assert!(ui.input("mail-review", Input::Activate));
    assert!(ui.node("mail-write-error").is_some());
    assert!(ui.node("mail-send").is_none());
    for (key, text) in [
        ("mail-write-to", "team@example.test"),
        ("mail-write-bcc", "bcc@example.test"),
    ] {
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    settle(&mut ui);
    assert!(ui.input("mail-review", Input::Activate));
    settle(&mut ui);
    assert_eq!(ui.take_focus(), Some("mail-edit-review"));
    let Control::Document { text, actions, .. } = &ui.node("mail-preview").unwrap().control else {
        panic!("Need preview")
    };
    assert!(actions.is_empty());
    assert!(text.text().contains("Bcc: bcc@example.test"));
    assert!(text.text().ends_with("Hello <script>"));
    let Control::Button { action: old, .. } = &ui.node("mail-send").unwrap().control else {
        panic!("Need Send button")
    };
    let stale = old.clone();
    let Control::Button { action: close, .. } = &ui.node("mail-write-back").unwrap().control else {
        panic!("Missing close action")
    };
    let stale_close = close.clone();
    assert!(ui.input("mail-edit-review", Input::Activate));
    assert!(ui.input("mail-write-body", Input::Edit("Corrected".into())));
    settle(&mut ui);
    assert!(ui.input("mail-review", Input::Activate));
    settle(&mut ui);
    ui.dispatch(stale);
    ui.dispatch(stale_close);
    assert_eq!(count.get(), 0);
    assert!(ui.input("mail-send", Input::Activate));
    assert!(ui.node("mail-send").is_none());
    settle(&mut ui);
    assert_eq!(count.get(), 1);
    assert!(ui.node("mail-check-send").is_some());
    assert!(ui.node("mail-review").is_none());
    let (mut ui, count) = setup();
    let review = peel::Shortcut {
        primary: true,
        key: peel::ShortcutKey::Enter,
        shift: false,
        alt: false,
    };
    let body = "mail-write-body";
    for (key, text) in [
        ("mail-write-to", "team@example.test"),
        (body, "Current preview"),
    ] {
        assert!(ui.input(key, Input::Edit(text.into())));
    }
    assert!(!ui.shortcut(review, Some(body)));
    settle(&mut ui);
    assert!(!ui.shortcut(review, None));
    assert!(!ui.shortcut(
        peel::Shortcut {
            shift: true,
            ..review
        },
        Some(body)
    ));
    assert!(!ui.shortcut(
        peel::Shortcut {
            alt: true,
            ..review
        },
        Some(body)
    ));
    assert!(
        ui.press_shortcut(review, Some(body), 36, false, |_| None),
        "Command Return did not review a saved draft"
    );
    settle(&mut ui);
    let edit = Some("mail-edit-review");
    assert_eq!(ui.take_focus(), edit);
    assert!(ui.press_shortcut(review, edit, 36, true, |_| None));
    ui.release_shortcut(peel::ShortcutRelease::Primary);
    assert!(ui.press_shortcut(review, edit, 36, true, |_| None));
    assert_eq!(count.get(), 0);
    assert!(ui.input("mail-edit-review", Input::Activate));
    assert!(ui.node("mail-send").is_none());
    assert!(ui.shortcut(review, Some("mail-write-subject")));
    settle(&mut ui);
    assert!(ui.press_shortcut(review, edit, 36, false, |_| None));
    ui.release_shortcut(peel::ShortcutRelease::Key(36));
    settle(&mut ui);
    assert_eq!(count.get(), 1);
    assert!(ui.node("mail-check-send").is_some());
    assert!(!ui.shortcut(review, Some("mail-check-send")));
    let (mut ui, count) = setup();
    assert!(ui.input("mail-write-to", Input::Edit("team@example.test".into())));
    assert!(ui.input(body, Input::Edit("Save for later".into())));
    settle(&mut ui);
    assert!(ui.shortcut(review, Some(body)));
    settle(&mut ui);
    assert!(ui.node("mail-send").is_some());
    assert!(ui.input("mail-write-back", Input::Activate));
    assert!(ui.node("mail-write-body").is_none());
    assert_eq!(ui.take_focus(), Some("mail-new"));
    assert_eq!(count.get(), 0);
}

#[test]
fn connected_inbox_drafts_page_and_reopen_the_selected_device_draft_without_sending() {
    let mut ui = desktop(|r| {
        let InboxRequest::Compose(request) = r else {
            return answer(r);
        };
        match request.operation {
            mail::Operation::List { page, revision } => {
                assert_eq!(revision, (page == 1).then_some(4));
                let drafts = mail::Listing {
                    page,
                    revision: Some(4),
                    more: page == 0,
                    rows: vec![mail::PageRow {
                        client: format!("local-{page}"),
                        subject: "Shopping list".into(),
                        recipients: "a@example.test".into(),
                        pending: false,
                        device: true,
                    }],
                };
                InboxData {
                    compose: Some(Box::new(mail::Result {
                        drafts: Some(drafts),
                        ..Default::default()
                    })),
                    ..Default::default()
                }
            }
            mail::Operation::Open(id) => {
                assert_eq!(id, "local-1");
                data(
                    saved(
                        id,
                        None,
                        MailComposeContent {
                            body: "Device draft".into(),
                            ..Default::default()
                        },
                        2,
                    ),
                    None,
                )
            }
            _ => panic!("Reading a draft caused a write"),
        }
    });
    launch(&mut ui);
    assert!(ui.input("mail-drafts", Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-drafts-next", Input::Activate));
    settle(&mut ui);
    let row = items(&ui, "mail-draft-list")[0].id;
    assert!(ui.input("mail-draft-list", Input::Open(row)));
    settle(&mut ui);
    assert_eq!(field(&ui, "mail-write-body"), "Device draft");
    assert!(ui.node("mail-send").is_none());
    assert!(ui.input("mail-write-back", Input::Activate));
    settle(&mut ui);
    assert!(ui.node("mail-draft-list").is_some());
    assert!(ui.input("mail-write-back", Input::Activate));
    assert!(ui.node(THREADS).is_some());
}

#[test]
fn connected_inbox_new_email_uses_a_native_chooser_and_cancel_does_not_save_or_send() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    assert!(ui.input("mail-new", Input::Activate));
    assert!(
        ui.input("mail-attach", Input::Activate),
        "The email attachment chooser is missing"
    );
    let picker = ui.take_file_prompt().expect("file chooser");
    assert!(ui.node("mail-send").is_none());
    assert!(ui.complete(picker.finish(Ok(vec![])).unwrap()));
    assert!(ui.node("mail-write-error").is_none());
    assert!(ui.input("mail-write-back", Input::Activate));
    assert!(ui.node(THREADS).is_some());
}

#[test]
fn connected_inbox_restored_sends_offer_only_the_relevant_explicit_recovery() {
    for (state, action) in [
        (MailDispatchState::Queued, "mail-cancel-send"),
        (MailDispatchState::Uncertain, "mail-check-sent"),
    ] {
        let mut ui = desktop(move |r| {
            let InboxRequest::Compose(request) = r else {
                return answer(r);
            };
            match request.operation {
                mail::Operation::List { .. } => InboxData {
                    compose: Some(Box::new(mail::Result {
                        drafts: Some(mail::Listing {
                            page: 0,
                            revision: None,
                            more: false,
                            rows: vec![mail::PageRow {
                                client: "client".into(),
                                subject: "Delivery".into(),
                                recipients: "team@example.test".into(),
                                pending: true,
                                device: true,
                            }],
                        }),
                        ..Default::default()
                    })),
                    ..Default::default()
                },
                mail::Operation::Open(client) => {
                    let mut draft = saved(client, None, MailComposeContent::default(), 4);
                    draft.pending = true;
                    draft.latest = Some(MailSendStatus {
                        host_id: "host".into(),
                        mailbox_id: "a".into(),
                        operation_id: "operation".into(),
                        draft_id: "draft".into(),
                        draft_revision: 4,
                        state,
                        provider_message_id: None,
                        provider_thread_id: None,
                        problem: None,
                    });
                    data(draft, None)
                }
                _ => panic!("Restoring a draft performed an unrequested recovery action"),
            }
        });
        launch(&mut ui);
        assert!(ui.input("mail-drafts", Input::Activate));
        settle(&mut ui);
        assert!(ui.input("mail-draft-list", Input::Activate));
        settle(&mut ui);
        assert!(
            ui.node(action).is_some(),
            "The pending send has no explicit recovery action"
        );
        assert_eq!(
            ui.take_focus(),
            Some("mail-check-send"),
            "Restore must focus a non-destructive send control"
        );
        assert_eq!(
            ui.node("mail-write-title").unwrap().control.name(),
            "Send status"
        );
        assert_eq!(
            ui.node("mail-check-sent").is_some(),
            state == MailDispatchState::Uncertain
        );
        assert_eq!(
            ui.node("mail-cancel-send").is_some(),
            state == MailDispatchState::Queued
        );
        assert!(ui.node("mail-send").is_none());
        assert!(ui.node("mail-attach").is_none());
    }
}

#[test]
fn connected_inbox_delayed_reply_never_changes_its_message() {
    for key in ["mail-reply", "mail-reply-all"] {
        let mut ui = desktop(answer);
        launch(&mut ui);
        assert!(ui.input(THREADS, Input::Activate));
        settle(&mut ui);
        let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
            panic!("Expected a reply button")
        };
        let stale = action.clone();
        assert!(ui.input("mail-older", Input::Activate));
        ui.dispatch(stale);
        assert!(
            ui.node("mail-write-body").is_none(),
            "A delayed reply targeted a different message"
        );
        assert!(ui.input(key, Input::Activate));
        assert_eq!(ui.take_focus(), Some("mail-write-body"));
    }
}

#[test]
fn connected_inbox_ambiguous_sender_cannot_receive_a_reply() {
    let mut ui = desktop(|request| {
        let mut result = answer(request);
        if let Some(thread) = &mut result.thread {
            let messages = &mut Arc::make_mut(thread).connected_mail.messages;
            let mut other = messages[1].clone();
            other.envelope.from[0].address = "other@example.test".into();
            messages.push(other);
        }
        result
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(body(&ui).text().ends_with(NEWEST));
    assert!(
        ui.node("mail-reply").is_none(),
        "An ambiguous mail envelope offered a reply"
    );
    assert!(ui.node("mail-reply-all").is_none());
    assert!(ui.input("mail-older", Input::Activate));
    assert!(ui.node("mail-reply").is_some());
}

#[test]
fn connected_inbox_compact_reply_remains_readable_with_review_and_status_visible() {
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(InboxService::new(|r| std::future::ready(answer(r))));
    let mut ui = Session::with_scroll_areas(model, 1280., 760.);
    launch(&mut ui);
    assert!(ui.input("mail-new", Input::Activate));
    ui.resize(510., 410.);
    let body = ui.node("mail-write-body").unwrap();
    assert!(
        body.bounds.height >= 108.,
        "The compact email body collapsed behind the address fields"
    );
    assert!(body.scroll.is_some());
    let area = ui
        .scroll_areas()
        .iter()
        .find(|a| Some(a.key) == body.scroll)
        .unwrap();
    assert!(area.content_height > area.viewport.height && area.viewport.height >= 110.);
    assert_eq!(area.label, "Email composer");
    for key in ["mail-review", "mail-write-status", "mail-attach"] {
        let control = ui.node(key).unwrap();
        assert!(control.bounds.height >= 26.);
        assert!(control.bounds.y + control.bounds.height <= ui.bounds().height);
        assert!(control.scroll.is_none());
    }
}

#[test]
fn connected_inbox_replies_keep_the_thread_subject_through_delayed_input() {
    let mut ui = desktop(answer);
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-reply", Input::Activate));
    let before = field(&ui, "mail-write-subject").to_owned();
    assert!(
        matches!(
            ui.node("mail-write-subject").unwrap().control,
            Control::Field { enabled: false, .. }
        ),
        "Reply subject allowed an edit that changes the thread"
    );
    ui.dispatch(mail::action(mail::Event::Update(3, "Changed".into())));
    assert_eq!(field(&ui, "mail-write-subject"), before);
    assert!(ui.input("mail-write-back", Input::Activate));
    assert!(ui.input("mail-back", Input::Activate));
    assert!(ui.input("mail-new", Input::Activate));
    assert!(matches!(
        ui.node("mail-write-subject").unwrap().control,
        Control::Field { enabled: true, .. }
    ));
}

#[test]
fn connected_inbox_saved_reply_can_leave_through_folders_but_pending_edits_cannot() {
    let mut ui = desktop(|request| {
        let InboxRequest::Compose(request) = request else {
            return answer(request);
        };
        let mail::Operation::Save {
            client,
            content,
            reply,
            ..
        } = request.operation
        else {
            panic!("Only the saved edit should leave the composer");
        };
        assert_eq!(content.body, "Keep this reply");
        data(saved(client, reply, content, 1), None)
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-reply", Input::Activate));
    let key = "mail-folder-unread";
    let button = ui
        .node(key)
        .expect("The wide composer hid the Inbox folders");
    let Control::Button { action, .. } = &button.control else {
        panic!("Expected an Inbox folder")
    };
    let stale = action.clone();
    assert!(ui.input("mail-write-body", Input::Edit("Keep this reply".into())));
    ui.dispatch(stale);
    assert_eq!(field(&ui, "mail-write-body"), "Keep this reply");
    settle(&mut ui);
    assert!(ui.input(key, Input::Activate));
    settle(&mut ui);
    assert!(ui.node("mail-write-body").is_none());
    assert_eq!(ui.model().dock.inbox.browse.filter, InboxFilter::Unread);
    assert_eq!(ui.take_focus(), Some(QUERY));
}

#[test]
fn connected_inbox_recovered_acceptance_preserves_newer_edits_and_moves_focus() {
    for newer in [true, false] {
        let mut ui = desktop(move |r| {
            let InboxRequest::Compose(request) = r else {
                return answer(r);
            };
            let pending = match request.operation {
                mail::Operation::List { .. } => {
                    return InboxData {
                        compose: Some(Box::new(mail::Result {
                            drafts: Some(mail::Listing {
                                page: 0,
                                revision: None,
                                more: false,
                                rows: vec![mail::PageRow {
                                    client: "interrupted".into(),
                                    subject: "Delivery".into(),
                                    recipients: "team@example.test".into(),
                                    pending: true,
                                    device: true,
                                }],
                            }),
                            ..Default::default()
                        })),
                        ..Default::default()
                    }
                }
                mail::Operation::Open(id) if id == "interrupted" => true,
                mail::Operation::Status { client, local: 4 } if client == "interrupted" => false,
                _ => panic!("Expected status reads only"),
            };
            let mut draft = saved(
                "interrupted".into(),
                None,
                MailComposeContent {
                    body: "Tuesday works for me.".into(),
                    ..Default::default()
                },
                4,
            );
            draft.dirty = newer;
            draft.pending = pending;
            draft.consumed = !pending && !newer;
            if !pending {
                draft.latest = Some(MailSendStatus {
                    host_id: "host".into(),
                    mailbox_id: "a".into(),
                    operation_id: "operation".into(),
                    draft_id: "draft".into(),
                    draft_revision: 4,
                    state: MailDispatchState::Accepted,
                    provider_message_id: None,
                    provider_thread_id: None,
                    problem: None,
                });
            }
            data(draft, None)
        });
        launch(&mut ui);
        for key in ["mail-drafts", "mail-draft-list"] {
            assert!(ui.input(key, Input::Activate));
            settle(&mut ui);
        }
        assert_eq!(ui.take_focus(), Some("mail-check-send"));
        assert!(ui.input("mail-check-send", Input::Activate));
        settle(&mut ui);
        assert!(
            ui.node("mail-write-status").unwrap().control.name()
                == mail_dispatch_message(MailDispatchState::Accepted, newer),
            "Restored acceptance did not distinguish the reviewed version from newer edits"
        );
        assert_eq!(
            ui.take_focus(),
            Some(if newer {
                "mail-write-body"
            } else {
                "mail-write-back"
            })
        );
        assert!(ui.node("mail-send").is_none());
        assert!(ui.node("mail-check-send").is_none());
        if newer {
            assert_eq!(field(&ui, "mail-write-body"), "Tuesday works for me.");
            assert!(!ui.input("mail-review", Input::Activate));
        } else {
            assert!(ui.node("mail-write-body").is_none());
        }
    }
}

#[test]
fn connected_inbox_interruption_restores_a_failed_reply_after_another_thread_and_account() {
    let attempts = Rc::new(RefCell::new(vec![]));
    let log = attempts.clone();
    let mut ui = desktop(move |r| {
        let InboxRequest::Compose(request) = r else {
            return answer(r);
        };
        match request.operation {
            mail::Operation::Save {
                client,
                local,
                reply,
                content,
            } => {
                assert_eq!(request.scope.mailbox, "a");
                assert_eq!(local, None);
                let mut writes = log.borrow_mut();
                writes.push((client.clone(), reply.clone(), content.clone()));
                if writes.len() == 1 {
                    return InboxData {
                        error: Some("Draft store unavailable".into()),
                        ..Default::default()
                    };
                }
                data(saved(client, reply, content, 1), None)
            }
            mail::Operation::List { .. } => InboxData {
                error: Some("Reconnect this account".into()),
                ..Default::default()
            },
            _ => panic!("Unexpected operation on a retained draft"),
        }
    });
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-reply", Input::Activate));
    assert!(ui.input("mail-write-body", Input::Edit("Blocked 🍊".into())));
    settle(&mut ui);
    assert!(ui.node("mail-write-error").is_some());
    assert!(ui.input("mail-write-back", Input::Activate));
    settle(&mut ui);
    assert_eq!(
        attempts.borrow().len(),
        1,
        "Leaving a failed reply retried a write instead of keeping the unsaved draft"
    );
    assert_eq!(ui.take_focus(), Some("mail-reply"));
    assert!(ui.input(BACK, Input::Activate));
    assert!(ui.input(THREADS, Input::Down));
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-reply", Input::Activate));
    assert_eq!(field(&ui, "mail-write-body"), "");
    assert!(ui.input("mail-write-back", Input::Activate));
    assert!(ui.input(BACK, Input::Activate));
    for (account, ours) in [("mail-account-2", false), ("mail-account-1", true)] {
        assert!(ui.input(account, Input::Activate));
        settle(&mut ui);
        assert!(ui.input("mail-drafts", Input::Activate));
        settle(&mut ui);
        assert_eq!(ui.node("mail-draft-list").is_some(), ours);
        if !ours {
            assert!(ui.input("mail-write-back", Input::Activate));
        }
    }
    assert_eq!(ui.take_focus(), Some("mail-draft-list"));
    assert!(ui.input("mail-draft-list", Input::Activate));
    settle(&mut ui);
    assert_eq!(field(&ui, "mail-write-body"), "Blocked 🍊");
    assert_eq!(ui.take_focus(), Some("mail-write-body"));
    assert!(!ui.input("mail-review", Input::Activate));
    assert_eq!(attempts.borrow().len(), 1);
    assert!(ui.input("mail-save", Input::Activate));
    settle(&mut ui);
    let writes = attempts.borrow();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0], writes[1]);
    assert_eq!(
        writes[1].1.as_ref().unwrap().external_thread_id,
        "external-0-0"
    );
    assert!(ui.node("mail-write-error").is_none());
}

#[test]
fn connected_inbox_interruption_keeps_the_latest_text_and_files_over_a_stale_device_row() {
    let reads = Rc::new(Cell::new(0));
    let opened = reads.clone();
    let mut ui = desktop(move |r| {
        let InboxRequest::Compose(request) = r else {
            return answer(r);
        };
        match request.operation {
            mail::Operation::List { .. } => InboxData {
                compose: Some(Box::new(mail::Result {
                    drafts: Some(mail::Listing {
                        page: 0,
                        revision: None,
                        more: false,
                        rows: vec![mail::PageRow {
                            client: "same".into(),
                            subject: "Earlier subject".into(),
                            recipients: "team@example.test".into(),
                            pending: false,
                            device: true,
                        }],
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            },
            mail::Operation::Open(client) => {
                opened.set(opened.get() + 1);
                let mut draft = saved(
                    client,
                    None,
                    MailComposeContent {
                        to: "team@example.test".into(),
                        subject: "Earlier subject".into(),
                        body: "Old".into(),
                        attachments: vec!["photo".into()],
                        ..Default::default()
                    },
                    4,
                );
                draft.dirty = true;
                InboxData {
                    compose: Some(Box::new(mail::Result {
                        draft: Some(draft),
                        files: vec![
                            mail::Attachment {
                                id: "file-1".into(),
                                name: "photo.jpg".into(),
                                size: 12,
                                uploaded: true,
                            },
                            mail::Attachment {
                                id: "file-2".into(),
                                name: "plan.txt".into(),
                                size: 32,
                                uploaded: false,
                            },
                        ],
                        ..Default::default()
                    })),
                    ..Default::default()
                }
            }
            mail::Operation::Save { .. } => InboxData {
                error: Some("Keep this draft open".into()),
                ..Default::default()
            },
            _ => panic!("Changed attachment or sent without consent"),
        }
    });
    launch(&mut ui);
    for key in ["mail-drafts", "mail-draft-list"] {
        assert!(ui.input(key, Input::Activate));
        settle(&mut ui);
    }
    let Control::Button { action, .. } = &ui.node("mail-file-remove-2").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("mail-write-subject", Input::Edit("Updated plan".into())));
    assert!(ui.input("mail-write-body", Input::Edit("More changes".into())));
    settle(&mut ui);
    assert!(ui.input("mail-write-back", Input::Activate));
    settle(&mut ui);
    assert!(
        ui.node("mail-draft-list").is_some(),
        "A failed attachment draft trapped Back to drafts in the editor"
    );
    let rows = items(&ui, "mail-draft-list");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label.as_ref(), "Updated plan");
    assert!(rows[0].detail.as_ref().unwrap().contains("Unsaved"));
    assert!(ui.input("mail-draft-list", Input::Activate));
    settle(&mut ui);
    ui.dispatch(stale);
    assert_eq!(reads.get(), 1);
    assert_eq!(field(&ui, "mail-write-body"), "More changes");
    assert_eq!(
        ui.node("mail-file-name").unwrap().control.name(),
        "photo.jpg"
    );
    assert_eq!(
        ui.node("mail-file-name-2").unwrap().control.name(),
        "plan.txt"
    );
    assert!(ui
        .node("mail-file-status-2")
        .unwrap()
        .control
        .name()
        .contains("Waiting"));
    assert!(!ui.input("mail-review", Input::Activate));
    assert!(!ui.input("mail-file-remove-2", Input::Activate));
}

#[test]
fn connected_inbox_interruption_failed_background_save_releases_chat_and_checkpoints_on_quit() {
    let mut model = Sidebar::fixture();
    let flush = Rc::new(RefCell::new(Vec::new()));
    let written = flush.clone();
    model.dock.inbox.service = Some(
        InboxService::new(|r| async move {
            if let InboxRequest::Compose(request) = r {
                assert!(matches!(request.operation, mail::Operation::Save { .. }));
                InboxData {
                    error: Some("Device currently unavailable".into()),
                    ..Default::default()
                }
            } else {
                answer(r)
            }
        })
        .with_draft_flush(move |d| written.borrow_mut().push(d)),
    );
    let mut ui = Session::new(model, 1280., 760.);
    launch(&mut ui);
    assert!(ui.input("mail-new", Input::Activate));
    assert!(ui.input("mail-write-body", Input::Edit("Still here".into())));
    ui.dispatch(action(Event::Chat));
    settle(&mut ui);
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(
        ui.model().dock.inbox.composer.is_none(),
        "A failed background save pinned its editor across account navigation"
    );
    launch(&mut ui);
    assert!(ui.input("mail-account-2", Input::Activate));
    settle(&mut ui);
    drop(ui);
    let checkpoints = flush.borrow();
    assert_eq!(checkpoints.len(), 1);
    assert_eq!(checkpoints[0].content.body, "Still here");
    assert_eq!(checkpoints[0].scope.mailbox, "a");
}

#[test]
fn connected_inbox_interruption_removal_only_forgets_the_confirmed_host_and_mailbox() {
    let other = Rc::new(Cell::new(false));
    let host = other.clone();
    let failed = Rc::new(Cell::new(true));
    let failure = failed.clone();
    let mut ui = desktop(move |request| match request {
        InboxRequest::Mailboxes => InboxData {
            mail: Some(vec![]),
            ..super::tests::accounts(if host.get() { "other" } else { "host" }, &["a", "b"])
        },
        InboxRequest::RemoveSaved { host, mailbox } => {
            assert_eq!(host, "host");
            assert_eq!(mailbox, "a");
            InboxData {
                removed: !failure.replace(false),
                ..Default::default()
            }
        }
        InboxRequest::Compose(r) => {
            assert!(matches!(
                r.operation,
                mail::Operation::List { .. } | mail::Operation::Save { .. }
            ));
            InboxData {
                error: Some("Offline".into()),
                ..Default::default()
            }
        }
        r => answer(r),
    });
    launch(&mut ui);
    let edit = |ui: &mut Session<Sidebar>, name: &str| {
        assert!(ui.input("mail-new", Input::Activate));
        assert!(ui.input("mail-write-subject", Input::Edit(name.into())));
        settle(ui);
        assert!(ui.input("mail-write-back", Input::Activate));
    };
    let list = |ui: &mut Session<Sidebar>, name: Option<&str>| {
        assert!(ui.input("mail-drafts", Input::Activate));
        settle(ui);
        if let Some(name) = name {
            let rows = items(ui, "mail-draft-list");
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].label.as_ref(), name);
        } else {
            assert!(ui.node("mail-draft-list").is_none());
        }
        assert!(ui.input("mail-write-back", Input::Activate));
    };
    edit(&mut ui, "A");
    assert!(ui.input("mail-account-2", Input::Activate));
    settle(&mut ui);
    list(&mut ui, None);
    edit(&mut ui, "B");
    assert!(ui.input("mail-account-1", Input::Activate));
    settle(&mut ui);
    list(&mut ui, Some("A"));
    other.set(true);
    assert!(ui.input("mail-refresh", Input::Activate));
    settle(&mut ui);
    list(&mut ui, None);
    other.set(false);
    assert!(ui.input("mail-refresh", Input::Activate));
    settle(&mut ui);
    for expected in [Some("A"), None] {
        assert!(ui.input("mail-remove", Input::Activate));
        assert!(ui.input("mail-confirm", Input::Activate));
        settle(&mut ui);
        list(&mut ui, expected);
    }
    assert!(ui.input("mail-account-2", Input::Activate));
    settle(&mut ui);
    list(&mut ui, Some("B"));
}

#[test]
fn connected_inbox_interruption_reused_client_never_unlocks_a_pending_send_or_foreign_account() {
    let mode = Rc::new(Cell::new(0));
    let state = mode.clone();
    let mut ui = desktop(move |request| {
        let InboxRequest::Compose(r) = request else {
            return answer(request);
        };
        let pending = state.get() == 2;
        let subject = if r.scope.mailbox == "a" {
            "Original"
        } else {
            "Different mailbox"
        };
        match r.operation {
            mail::Operation::List { .. } => InboxData {
                compose: Some(Box::new(mail::Result {
                    drafts: Some(mail::Listing {
                        page: 0,
                        revision: None,
                        more: false,
                        rows: vec![mail::PageRow {
                            client: "shared".into(),
                            subject: subject.into(),
                            recipients: String::new(),
                            device: true,
                            pending,
                        }],
                    }),
                    ..Default::default()
                })),
                ..Default::default()
            },
            mail::Operation::Open(client) => {
                let mut draft = saved(
                    client,
                    None,
                    MailComposeContent {
                        subject: subject.into(),
                        ..Default::default()
                    },
                    1,
                );
                draft.pending = pending;
                data(draft, None)
            }
            mail::Operation::Save { .. } if state.get() == 0 => InboxData {
                error: Some("Offline".into()),
                ..Default::default()
            },
            _ => panic!("A stale draft or pending send was modified"),
        }
    });
    launch(&mut ui);
    let activate = |ui: &mut Session<Sidebar>, key| {
        assert!(ui.input(key, Input::Activate), "{key}");
        settle(ui);
    };
    activate(&mut ui, "mail-drafts");
    activate(&mut ui, "mail-draft-list");
    assert!(ui.input("mail-write-subject", Input::Edit("Private".into())));
    settle(&mut ui);
    mode.set(1);
    activate(&mut ui, "mail-write-back");
    activate(&mut ui, "mail-write-back");
    activate(&mut ui, "mail-account-2");
    activate(&mut ui, "mail-drafts");
    activate(&mut ui, "mail-draft-list");
    assert_eq!(field(&ui, "mail-write-subject"), "Different mailbox");
    activate(&mut ui, "mail-write-back");
    activate(&mut ui, "mail-write-back");
    mode.set(2);
    activate(&mut ui, "mail-account-1");
    activate(&mut ui, "mail-drafts");
    let rows = items(&ui, "mail-draft-list");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label.as_ref(), "Original");
    activate(&mut ui, "mail-draft-list");
    assert!(ui.node("mail-check-send").is_some());
    for key in [
        "mail-save",
        "mail-send",
        "mail-review",
        "mail-write-body",
        "mail-attach",
    ] {
        assert!(ui.node(key).is_none(), "{key}");
    }
}

#[test]
fn connected_inbox_interruption_keeps_the_focused_message_in_view_after_resize() {
    let mut model = Sidebar::fixture();
    model.dock.inbox.service = Some(InboxService::new(|r| std::future::ready(answer(r))));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    launch(&mut ui);
    assert!(ui.input(THREADS, Input::Activate));
    settle(&mut ui);
    assert!(ui.input("mail-reply", Input::Activate));
    assert_eq!(ui.take_focus(), Some("mail-write-body"));
    for (width, height) in [(1280., 900.), (510., 440.), (1024., 760.)] {
        ui.resize(width, height);
        let body = ui.node("mail-write-body").unwrap();
        let Control::Editor { style, .. } = &body.control else {
            panic!()
        };
        assert!(
            style.as_ref().is_some_and(|s| s.editor_reveal_below > 0),
            "The focused email body could disappear on resize without requesting a reveal"
        );
        assert!(ui.node("mail-review").unwrap().scroll.is_none());
    }
}
