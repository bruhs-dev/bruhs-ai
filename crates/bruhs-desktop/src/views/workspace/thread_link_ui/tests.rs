use super::*;
use crate::theme;
use crate::views::chat::{ChatViewEvent, Message, TurnState};
use bruhs_models::thread_link::{delivery_prompt, parse_delivery, prompt_hops, MAX_HOPS};
use gpui::{AppContext, TestAppContext, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn fixture(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        bruhs_ui::Theme::change(bruhs_ui::ThemeMode::Dark, None, cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state"));
    });
    let captured = Rc::new(RefCell::new(None));
    let capture = captured.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *capture.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = captured.borrow().clone().expect("workspace");
    cx.run_until_parked();
    (workspace, cx)
}

/// Two threads, "Sender" and "Recipient". The recipient looks busy, so a
/// message to it queues instead of starting a real provider turn.
fn two_threads(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Entity<ChatView>, String, Entity<ChatView>, String) {
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.threads.clear();
        for title in ["Sender", "Recipient"] {
            let thread = Workspace::create_thread_with_title(
                String::new(),
                String::new(),
                workspace.current_model.clone(),
                workspace.permission_mode,
                title,
                window,
                cx,
            );
            workspace.threads.push(thread);
        }
        let sender = &workspace.threads[0];
        sender
            .chat
            .update(cx, |chat, _| chat.thread_access = ThreadAccess::Message);
        let recipient = &workspace.threads[1];
        recipient
            .chat
            .update(cx, |chat, _| chat.is_streaming = true);
        (
            sender.chat.clone(),
            sender.id.clone(),
            recipient.chat.clone(),
            recipient.id.clone(),
        )
    })
}

fn ask(
    workspace: &Entity<Workspace>,
    chat: &Entity<ChatView>,
    operation: ThreadOperation,
    cx: &mut VisualTestContext,
) -> ThreadAnswer {
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.thread_reply(chat, &operation, "ask-1", window, cx)
    })
}

fn now(answer: ThreadAnswer) -> ThreadReply {
    match answer {
        ThreadAnswer::Now(reply) => reply,
        ThreadAnswer::Later { .. } | ThreadAnswer::Pending => {
            panic!("expected an answer now")
        }
    }
}

fn message(to: Option<&str>, text: &str, wait: bool) -> ThreadOperation {
    ThreadOperation::Message {
        thread_id: to.map(str::to_string),
        title: None,
        message: text.into(),
        wait,
        role: None,
    }
}

fn reply(text: &str, state: TurnState) -> Message {
    let mut message = Message::assistant_streaming(0, None);
    message.content = text.into();
    message.state = state;
    message
}

/// Hold a call on `recipient`'s answer to `prompt`, as a waiting request
/// from `caller` would.
fn hold(
    workspace: &Entity<Workspace>,
    caller: &str,
    recipient: &str,
    prompt: &str,
    cx: &mut VisualTestContext,
) {
    workspace.update(cx, |workspace, _| {
        workspace.thread_waits.push(ThreadWait {
            request_id: "ask-1".into(),
            caller: ThreadId::try_from(caller).unwrap(),
            recipient: recipient.into(),
            prompt: prompt.into(),
        });
    });
}

fn due(
    workspace: &Entity<Workspace>,
    chat: &Entity<ChatView>,
    cx: &mut VisualTestContext,
) -> Vec<ThreadReply> {
    workspace.update(cx, |workspace, cx| {
        workspace
            .due_thread_answers(chat, cx)
            .into_iter()
            .map(|(_, reply)| reply)
            .collect()
    })
}

#[gpui::test]
fn an_agent_lists_and_reads_the_other_threads(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, sender_id, recipient, recipient_id) = two_threads(&workspace, cx);
    recipient.update(cx, |chat, _| {
        chat.messages.push(Message::user("What broke?"));
        chat.messages
            .push(reply("The parser.", TurnState::Finished));
        // The reply of the running turn must not be read as settled.
        chat.messages
            .push(reply("still typing", TurnState::Streaming));
    });

    let listed = now(ask(&workspace, &sender, ThreadOperation::List, cx));
    assert!(listed.ok);
    assert!(listed.text.contains(&format!(
        "{} · Sender · no project · this thread",
        &sender_id[..8]
    )));
    assert!(listed.text.contains(&format!(
        "{} · Recipient · no project · running",
        &recipient_id[..8]
    )));

    let read = now(ask(
        &workspace,
        &sender,
        ThreadOperation::Read {
            thread_id: recipient_id[..8].to_string(),
            limit: None,
        },
        cx,
    ));
    assert!(read.ok && read.text.contains("Last 2 of 2 messages"));
    assert!(read.text.contains("User:\nWhat broke?") && read.text.contains("The parser."));
    assert!(!read.text.contains("still typing"));
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn a_message_to_a_busy_thread_waits_in_its_queue(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, sender_id, recipient, recipient_id) = two_threads(&workspace, cx);

    let sent = now(ask(
        &workspace,
        &sender,
        message(Some(&recipient_id), "Report what broke.", false),
        cx,
    ));
    assert!(sent.ok, "{}", sent.text);
    assert!(sent.text.contains("\"Recipient\". It is queued"));
    let queued = recipient.read_with(cx, |chat, _| chat.prompt_queue.for_thread(&recipient_id));
    assert_eq!(queued.len(), 1);
    assert_eq!(prompt_hops(&queued[0].text), 1);
    assert!(queued[0].text.contains(&format!(
        "[Message from thread \"Sender\" (id {})",
        &sender_id[..8]
    )));
    assert!(queued[0].text.ends_with("Report what broke."));
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn a_thread_cannot_message_itself_an_unknown_thread_or_past_the_users_limit(
    cx: &mut TestAppContext,
) {
    let (workspace, cx) = fixture(cx);
    let (sender, sender_id, recipient, recipient_id) = two_threads(&workspace, cx);

    let own = now(ask(
        &workspace,
        &sender,
        message(Some(&sender_id), "hi", false),
        cx,
    ));
    assert!(!own.ok && own.text.contains("this thread"));
    let unknown = now(ask(
        &workspace,
        &sender,
        message(Some("ffffffff"), "hi", false),
        cx,
    ));
    assert!(!unknown.ok && unknown.text.contains("No thread"));

    // The sender's own turn was the last allowed hop of a chain.
    sender.update(cx, |chat, _| {
        chat.messages.push(Message::user(delivery_prompt(
            "Recipient",
            &recipient_id[..8],
            MAX_HOPS,
            MAX_HOPS,
            false,
            "ping",
        )));
    });
    let limited = now(ask(
        &workspace,
        &sender,
        message(Some(&recipient_id), "pong", false),
        cx,
    ));
    assert!(!limited.ok && limited.text.contains("limit of 6"));
    assert!(recipient.read_with(cx, |chat, _| chat.prompt_queue.is_empty()));

    // The limit is the user's setting.
    workspace.update(cx, |workspace, _| workspace.thread_hops = 10);
    let allowed = now(ask(
        &workspace,
        &sender,
        message(Some(&recipient_id), "pong", false),
        cx,
    ));
    assert!(allowed.ok, "{}", allowed.text);
    let queued = recipient.read_with(cx, |chat, _| chat.prompt_queue.for_thread(&recipient_id));
    assert!(queued[0].text.contains("hop 7/10."));
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn a_waiting_call_is_held_until_the_recipient_has_answered_its_message(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, _sender_id, recipient, recipient_id) = two_threads(&workspace, cx);

    let answer = ask(
        &workspace,
        &sender,
        message(Some(&recipient_id), "What is 2 + 2?", true),
        cx,
    );
    let ThreadAnswer::Later {
        recipient: held_on,
        prompt,
    } = answer
    else {
        panic!("expected the call to be held");
    };
    assert_eq!(held_on, recipient_id);
    let view = parse_delivery(&prompt).expect("a delivery header");
    assert!(view.awaited && view.body == "What is 2 + 2?");
    workspace.update(cx, |workspace, _| {
        workspace.thread_waits.push(ThreadWait {
            request_id: "ask-1".into(),
            caller: ThreadId::new_v4(),
            recipient: recipient_id.clone(),
            prompt: prompt.clone(),
        });
    });

    // Still queued behind the recipient's running turn: nothing is due.
    assert!(due(&workspace, &recipient, cx).is_empty());
    // That turn ends (an earlier prompt's reply); ours is still queued.
    recipient.update(cx, |chat, _| {
        chat.messages.push(Message::user("an earlier prompt"));
        chat.messages
            .push(reply("earlier reply", TurnState::Finished));
        chat.is_streaming = false;
    });
    assert!(due(&workspace, &recipient, cx).is_empty());
    // Our message runs: its reply is streaming, so still nothing.
    recipient.update(cx, |chat, _| {
        let next = chat.prompt_queue.next_for(&recipient_id).unwrap();
        chat.messages.push(Message::user(next.text));
        chat.messages.push(reply("thinking", TurnState::Streaming));
        chat.is_streaming = true;
    });
    assert!(due(&workspace, &recipient, cx).is_empty());
    // It finishes: the call gets that reply, once.
    recipient.update(cx, |chat, _| {
        let last = chat.messages.last_mut().unwrap();
        last.content = "4".into();
        last.state = TurnState::Finished;
        chat.is_streaming = false;
    });
    let answers = due(&workspace, &recipient, cx);
    assert_eq!(answers.len(), 1);
    assert_eq!(
        answers[0],
        ThreadReply::ok(format!(
            "Thread {} \"Recipient\" answered:\n\n4",
            &recipient_id[..8]
        ))
    );
    assert!(due(&workspace, &recipient, cx).is_empty());
    assert!(workspace.read_with(cx, |workspace, _| workspace.thread_waits.is_empty()));
}

#[gpui::test]
fn a_waiting_call_learns_why_no_answer_came(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (_sender, _sender_id, recipient, recipient_id) = two_threads(&workspace, cx);
    let caller = ThreadId::new_v4();
    recipient.update(cx, |chat, _| chat.is_streaming = false);

    // The message never ran: it is neither queued nor in the transcript.
    hold(&workspace, caller.as_str(), &recipient_id, "gone", cx);
    let answers = due(&workspace, &recipient, cx);
    assert!(!answers[0].ok && answers[0].text.contains("never ran the message"));

    for (state, said) in [
        (TurnState::Stopped, "stopped by the user"),
        (
            TurnState::Failed {
                error: "rate limited".into(),
            },
            "could not answer: rate limited",
        ),
    ] {
        recipient.update(cx, |chat, _| {
            chat.messages.clear();
            chat.messages.push(Message::user("ask"));
            chat.messages.push(reply("partial", state.clone()));
        });
        hold(&workspace, caller.as_str(), &recipient_id, "ask", cx);
        let answers = due(&workspace, &recipient, cx);
        assert!(
            !answers[0].ok && answers[0].text.contains(said),
            "{}",
            answers[0].text
        );
    }

    // Deleting the recipient ends the call; the caller's own waits go
    // when the caller is deleted.
    hold(&workspace, caller.as_str(), &recipient_id, "ask", cx);
    workspace.update(cx, |workspace, cx| {
        workspace.end_thread_waits_on(&recipient_id, cx)
    });
    assert!(workspace.read_with(cx, |workspace, _| workspace.thread_waits.is_empty()));
    hold(&workspace, &recipient_id, "another-thread", "ask", cx);
    workspace.update(cx, |workspace, cx| {
        workspace.end_thread_waits_on(&recipient_id, cx)
    });
    assert!(workspace.read_with(cx, |workspace, _| workspace.thread_waits.is_empty()));
}

#[gpui::test]
fn a_call_cannot_wait_on_a_thread_that_is_waiting_or_paused(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, sender_id, recipient, recipient_id) = two_threads(&workspace, cx);

    // The recipient's own turn is held on another thread: a second wait
    // on it could never finish.
    hold(&workspace, &recipient_id, &sender_id, "earlier", cx);
    let blocked = now(ask(
        &workspace,
        &sender,
        message(Some(&recipient_id), "hi", true),
        cx,
    ));
    assert!(!blocked.ok && blocked.text.contains("Send again without wait"));
    assert!(recipient.read_with(cx, |chat, _| chat.prompt_queue.is_empty()));
    // Without wait the same message goes through.
    let sent = now(ask(
        &workspace,
        &sender,
        message(Some(&recipient_id), "hi", false),
        cx,
    ));
    assert!(sent.ok, "{}", sent.text);

    // A paused queue: delivered, not awaited, and the header says so.
    workspace.update(cx, |workspace, _| workspace.thread_waits.clear());
    recipient.update(cx, |chat, _| {
        chat.prompt_queue = Default::default();
        chat.is_streaming = false;
        chat.queue_held = true;
    });
    let paused = now(ask(
        &workspace,
        &sender,
        message(Some(&recipient_id), "later", true),
        cx,
    ));
    assert!(paused.ok && paused.text.contains("could not wait for it"));
    let queued = recipient.read_with(cx, |chat, _| chat.prompt_queue.for_thread(&recipient_id));
    assert_eq!(queued.len(), 1);
    assert!(!parse_delivery(&queued[0].text).unwrap().awaited);
}

#[gpui::test]
fn thread_messaging_requires_an_opt_in_for_the_sending_thread(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, _, recipient, _) = two_threads(&workspace, cx);
    assert!(now(ask(&workspace, &sender, ThreadOperation::List, cx)).ok);
    assert!(!now(ask(&workspace, &recipient, ThreadOperation::List, cx)).ok);

    workspace.update(cx, |workspace, cx| workspace.stamp_run_prefs_on_threads(cx));
    assert!(now(ask(&workspace, &sender, ThreadOperation::List, cx)).ok);
    sender.update(cx, |chat, _| chat.thread_access = ThreadAccess::Off);
    assert!(!now(ask(&workspace, &sender, ThreadOperation::List, cx)).ok);
}

#[gpui::test]
fn a_new_thread_starts_with_the_role_an_agent_names(cx: &mut TestAppContext) {
    use bruhs_models::agent::PermissionMode;

    let (workspace, cx) = fixture(cx);
    let (sender, _sender_id, recipient, recipient_id) = two_threads(&workspace, cx);
    workspace.update(cx, |workspace, _| {
        let writer = workspace.roles.add("Writer").unwrap();
        workspace.roles.update(&writer, |role| {
            role.use_for = "drafting prose".into();
            role.model = Some("claude-haiku-4-5".into());
            role.effort = Some("high".into());
            role.access = Some(PermissionMode::Plan);
            role.instructions = "Write plainly.".into();
        });
        // Held, so the new thread queues its message instead of starting
        // a real provider turn.
        workspace.permission_mode = PermissionMode::AcceptEdits;
    });

    // The list names each thread's model and role, and the roles on offer.
    let listed = now(ask(&workspace, &sender, ThreadOperation::List, cx));
    assert!(listed.text.contains(" · no role\n"));
    assert!(listed
        .text
        .contains("Writer · Claude Haiku 4.5 · drafting prose\n"));

    // A role only fits a new thread, and must exist.
    let unknown = now(ask(
        &workspace,
        &sender,
        ThreadOperation::Message {
            thread_id: None,
            title: Some("Draft".into()),
            message: "Write the intro.".into(),
            wait: false,
            role: Some("Reviewer".into()),
        },
        cx,
    ));
    assert!(!unknown.ok && unknown.text.contains("no role named \"Reviewer\""));
    assert!(unknown.text.contains("Writer · Claude Haiku 4.5"));
    assert_eq!(
        workspace.read_with(cx, |workspace, _| workspace.threads.len()),
        2
    );
    let _ = (recipient, recipient_id);
}

#[gpui::test]
fn the_user_gives_their_own_thread_a_role(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, sender_id, _recipient, _recipient_id) = two_threads(&workspace, cx);
    let writer = workspace.update(cx, |workspace, cx| {
        let writer = workspace.roles.add("Writer").unwrap();
        workspace.roles.update(&writer, |role| {
            role.model = Some("claude-haiku-4-5".into());
            role.instructions = "Write plainly.".into();
        });
        workspace.active_thread_id = Some(sender_id.clone());
        cx.notify();
        writer
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-chat-header-role").is_none());

    // `/role writer`, as the composer sends it to the workspace.
    sender.update(cx, |_, cx| {
        cx.emit(ChatViewEvent::RoleCommand("writer".into()));
    });
    cx.run_until_parked();
    sender.read_with(cx, |chat, _| {
        assert_eq!(chat.role.as_deref(), Some(writer.as_str()));
        let profile = chat.role_profile.as_ref().expect("the role is resolved");
        assert_eq!(profile.instructions, "Write plainly.");
        assert_eq!(chat.model_id, "claude-haiku-4-5", "the role's model");
    });
    workspace.read_with(cx, |workspace, cx| {
        let saved = workspace.snapshot(cx);
        let thread = saved
            .threads
            .iter()
            .find(|thread| thread.id == sender_id)
            .expect("the thread is saved");
        assert_eq!(thread.role.as_deref(), Some(writer.as_str()));
        assert_eq!(thread.model_id, "claude-haiku-4-5");
    });

    // The header names the role right after the title, and the card
    // names it too.
    let title = cx
        .debug_bounds("desktop-chat-header-title")
        .expect("the title is drawn");
    let tag = cx
        .debug_bounds("desktop-chat-header-role")
        .expect("the role tag is drawn");
    let gap = f32::from(tag.left() - title.right());
    assert!((0.0..=16.0).contains(&gap), "tag follows the title: {gap}");
    let card: &'static str = Box::leak(
        format!(
            "desktop-thread-card-role-{}",
            crate::views::workspace::element_key(&sender_id)
        )
        .into_boxed_str(),
    );
    assert!(cx.debug_bounds(card).is_some(), "the card names the role");

    // A long title is cut short; the tag stays whole, left of the toggles.
    sender.update(cx, |chat, cx| {
        chat.thread_title = "A long title ".repeat(40);
        cx.notify();
    });
    cx.run_until_parked();
    let tag = cx
        .debug_bounds("desktop-chat-header-role")
        .expect("the role tag is drawn");
    let toggle = cx
        .debug_bounds("desktop-thread-details-toggle")
        .expect("the Thread details toggle is drawn");
    assert!(tag.right() <= toggle.left(), "{tag:?} {toggle:?}");
    assert!(f32::from(tag.size.width) > 30.0, "{tag:?}");

    // A name that matches no role changes nothing.
    workspace.update(cx, |workspace, cx| {
        workspace.apply_role_command(&sender, "Reviewer", cx);
    });
    assert_eq!(
        sender.read_with(cx, |chat, _| chat.role.clone()),
        Some(writer)
    );

    // `/role none` removes it. The thread keeps the model it is on.
    workspace.update(cx, |workspace, cx| {
        workspace.apply_role_command(&sender, "none", cx);
    });
    cx.run_until_parked();
    sender.read_with(cx, |chat, _| {
        assert!(chat.role.is_none() && chat.role_profile.is_none());
        assert_eq!(chat.model_id, "claude-haiku-4-5");
    });
    assert!(cx.debug_bounds("desktop-chat-header-role").is_none());
}

#[gpui::test]
fn the_role_editor_groups_its_controls(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&crate::views::workspace::OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::Updates, cx);
        let id = workspace.roles.add("Writer");
        workspace.select_role(id, window, cx);
    });
    cx.run_until_parked();
    let drawn = |cx: &mut VisualTestContext, selector: &'static str| {
        cx.debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"))
    };
    let roles = drawn(cx, "desktop-settings-row-roles");
    let editor = drawn(cx, "desktop-settings-role-editor");
    let new_role = drawn(cx, "desktop-settings-role-new");
    let delete = drawn(cx, "desktop-settings-role-delete");
    assert!(roles.bottom() <= editor.top(), "{roles:?} {editor:?}");

    // New role sits beside the dropdown in the Roles row; Delete role
    // closes the editor at the right. Both are the web's 32px buttons.
    assert!(new_role.top() >= roles.top() && new_role.bottom() <= roles.bottom());
    assert!(delete.bottom() <= editor.bottom() && delete.right() <= editor.right());
    assert!(delete.left() > editor.left() + editor.size.width / 2.0);
    assert_eq!(f32::from(new_role.size.height), 32.0);
    assert_eq!(f32::from(delete.size.height), 32.0);
    // No project is chosen, so its overrides are not shown.
    assert!(cx.debug_bounds("desktop-settings-role-override").is_none());
}

#[gpui::test]
fn a_threads_role_sets_its_model_effort_access_and_instructions(cx: &mut TestAppContext) {
    use bruhs_models::agent::PermissionMode;

    let (workspace, cx) = fixture(cx);
    let (sender, _sender_id, _recipient, _recipient_id) = two_threads(&workspace, cx);
    let writer = workspace.update(cx, |workspace, cx| {
        let writer = workspace.roles.add("Writer").unwrap();
        workspace.roles.update(&writer, |role| {
            role.effort = Some("high".into());
            role.access = Some(PermissionMode::Plan);
            role.instructions = "Write plainly.".into();
        });
        workspace.permission_mode = PermissionMode::AcceptEdits;
        // An agent started this thread with the role.
        workspace.threads[0].chat.update(cx, |chat, _| {
            chat.role = Some(writer.clone());
        });
        workspace.stamp_run_prefs_on_threads(cx);
        writer
    });
    sender.read_with(cx, |chat, _| {
        let profile = chat.role_profile.as_ref().expect("the role is resolved");
        assert_eq!(profile.name, "Writer");
        assert_eq!(profile.effort.as_deref(), Some("high"));
        assert_eq!(profile.instructions, "Write plainly.");
        // The role narrows the user's Accept edits to Plan.
        assert_eq!(
            bruhs_models::roles::narrow_access(chat.permission_mode, profile.access),
            PermissionMode::Plan
        );
    });

    // Editing the role reaches the thread; deleting it frees the thread.
    workspace.update(cx, |workspace, cx| {
        workspace
            .roles
            .update(&writer, |role| role.instructions = "Be brief.".into());
        workspace.stamp_run_prefs_on_threads(cx);
    });
    assert_eq!(
        sender.read_with(cx, |chat, _| chat
            .role_profile
            .as_ref()
            .map(|role| role.instructions.clone())),
        Some("Be brief.".to_string())
    );
    workspace.update(cx, |workspace, cx| {
        workspace.roles.remove(&writer);
        workspace.stamp_run_prefs_on_threads(cx);
    });
    assert!(sender.read_with(cx, |chat, _| chat.role_profile.is_none()));

    // Roles and task models are saved only once there is something to save.
    workspace.read_with(cx, |workspace, cx| {
        let saved = workspace.snapshot(cx);
        assert!(saved.roles.is_none() && saved.task_models.is_none());
    });
    workspace.update(cx, |workspace, _| {
        workspace.roles.add("Executor");
        workspace.task_models.summary = Some("claude-haiku-4-5".into());
    });
    workspace.read_with(cx, |workspace, cx| {
        let saved = workspace.snapshot(cx);
        assert_eq!(saved.roles.as_ref().map(|book| book.roles.len()), Some(1));
        assert_eq!(
            saved.task_models.and_then(|models| models.summary),
            Some("claude-haiku-4-5".to_string())
        );
    });
}

fn bo() -> bruhs_models::crew::BruhState {
    bruhs_models::crew::BruhState {
        agent_id: "b0b0b0b0-0000-4000-8000-000000000000".into(),
        name: "Bo".into(),
        look: bruhs_models::crew::BruhLook::default(),
        access: bruhs_models::crew::BruhAccess::default(),
        effort: None,
        status: bruhs_models::crew::BruhStatus::Asleep,
        next_wake_ms: None,
        unread: 0,
        computer: false,
        vault: Vec::new(),
        apps: Vec::new(),
        mail: Vec::new(),
    }
}

fn message_bo(text: &str, wait: bool) -> ThreadOperation {
    ThreadOperation::MessageBruh {
        name_or_id: "Bo".into(),
        message: text.into(),
        wait,
        caller_full_access: false,
    }
}

fn sent_commands(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Vec<bruhs_models::reactive::ReactiveCommand> {
    workspace.read_with(cx, |workspace, cx| {
        workspace
            .reactive_automations
            .read(cx)
            .sent_for_test()
            .to_vec()
    })
}

#[gpui::test]
fn message_bruh_sends_a_chat_with_the_thread_header(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, _, recipient, _) = two_threads(&workspace, cx);
    workspace.update(cx, |workspace, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_crew_for_test(vec![bo()], bruhs_models::crew::CREW_PROTOCOL, cx)
        });
    });
    let answer = ask(&workspace, &sender, message_bo("check", false), cx);
    assert_eq!(answer, ThreadAnswer::Pending);
    cx.run_until_parked();

    let sent = sent_commands(&workspace, cx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    let bruhs_models::reactive::ReactiveCommand::Chat {
        agent_id,
        message,
        run_id,
    } = &sent[0]
    else {
        panic!("expected a chat, got {:?}", sent[0]);
    };
    assert_eq!(agent_id, &bo().agent_id);
    assert!(run_id.is_some());
    let delivery = parse_delivery(message).expect("a thread header");
    assert_eq!(delivery.body, "check");
    assert_eq!(delivery.hops, 1);

    let replies = take_resolved_for_test();
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert_eq!(replies[0].0, "ask-1");
    assert!(replies[0].1.ok);
    assert!(
        replies[0].1.text.starts_with("Sent to Bo."),
        "{}",
        replies[0].1.text
    );
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.bruh_waits.waits.is_empty())
    });
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn a_full_access_bruh_takes_messages_only_from_a_full_access_turn(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, _, recipient, _) = two_threads(&workspace, cx);
    let mut full = bo();
    full.access.level = bruhs_models::crew::AccessLevel::Full;
    workspace.update(cx, |workspace, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_crew_for_test(vec![full], bruhs_models::crew::CREW_PROTOCOL, cx)
        });
    });
    let refused = now(ask(&workspace, &sender, message_bo("deploy", false), cx));
    assert!(!refused.ok);
    assert_eq!(
            refused.text,
            "Not sent: Bo has Full access, and this thread doesn't. Ask the user to message Bo themselves, or to give this thread Full access."
        );
    cx.run_until_parked();
    assert!(sent_commands(&workspace, cx).is_empty());

    let from_full = ThreadOperation::MessageBruh {
        name_or_id: "Bo".into(),
        message: "deploy".into(),
        wait: false,
        caller_full_access: true,
    };
    assert_eq!(
        ask(&workspace, &sender, from_full, cx),
        ThreadAnswer::Pending
    );
    cx.run_until_parked();
    assert_eq!(sent_commands(&workspace, cx).len(), 1);
    let replies = take_resolved_for_test();
    assert!(replies.iter().any(|(_, reply)| reply.ok), "{replies:?}");
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn message_bruh_before_the_service_answers_says_so(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, _, recipient, _) = two_threads(&workspace, cx);
    let refused = now(ask(&workspace, &sender, message_bo("check", false), cx));
    assert!(!refused.ok);
    assert_eq!(
            refused.text,
            "Not sent: the app hasn't heard from the background service yet. Try again in a moment, and tell the user if it keeps happening."
        );
    cx.run_until_parked();
    assert!(sent_commands(&workspace, cx).is_empty());
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn message_bruh_on_an_older_service_is_refused(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, _, recipient, _) = two_threads(&workspace, cx);
    workspace.update(cx, |workspace, cx| {
        workspace
            .reactive_automations
            .update(cx, |panel, cx| panel.show_crew_for_test(vec![bo()], 1, cx));
    });
    let refused = now(ask(&workspace, &sender, message_bo("check", true), cx));
    assert!(!refused.ok);
    assert_eq!(
            refused.text,
            "Not sent: the background service is older and can't take messages for bruhs. Tell the user to update it."
        );
    cx.run_until_parked();
    assert!(sent_commands(&workspace, cx).is_empty());
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn a_waited_bruh_message_is_held_and_ends_with_its_callers_turn(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, sender_id, recipient, _) = two_threads(&workspace, cx);
    workspace.update(cx, |workspace, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_crew_for_test(vec![bo()], bruhs_models::crew::CREW_PROTOCOL, cx)
        });
    });
    sender.update(cx, |chat, _| chat.is_streaming = true);
    let answer = ask(&workspace, &sender, message_bo("check", true), cx);
    assert_eq!(answer, ThreadAnswer::Pending);
    cx.run_until_parked();
    assert!(take_resolved_for_test().is_empty(), "the call is held");
    let held = workspace.read_with(cx, |workspace, _| workspace.bruh_waits.waits.clone());
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].caller.as_str(), sender_id);
    assert_eq!(held[0].name, "Bo");
    let sent = sent_commands(&workspace, cx);
    let bruhs_models::reactive::ReactiveCommand::Chat {
        run_id, message, ..
    } = &sent[0]
    else {
        panic!("expected a chat");
    };
    assert_eq!(run_id.as_deref(), Some(held[0].run_id.as_str()));
    assert!(parse_delivery(message).is_some_and(|delivery| delivery.awaited));

    // The run ends: the held call gets the bruh's reply, once.
    let done: ReactiveRun = serde_json::from_value(serde_json::json!({
        "id": held[0].run_id, "agent_id": bo().agent_id, "source_id": null,
        "subscription_id": null, "event_id": null, "status": "completed",
        "prompt": "check", "thread_id": "t", "session_id": null, "created_at": 1,
        "updated_at": 1, "not_before": 1, "result": "All green.", "error": null,
    }))
    .unwrap();
    let page = vec![(bo().agent_id, vec![done])];
    workspace.update(cx, |workspace, cx| workspace.settle_bruh_waits(&page, cx));
    let replies = take_resolved_for_test();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].0, "ask-1");
    assert!(replies[0].1.ok && replies[0].1.text.starts_with("Bo answered:"));
    assert!(replies[0].1.text.contains("All green."));
    workspace.update(cx, |workspace, cx| workspace.settle_bruh_waits(&page, cx));
    assert!(take_resolved_for_test().is_empty());

    // Held again, then the caller's turn ends: the broker ended its call,
    // so the wait goes without an answer.
    let _ = ask(&workspace, &sender, message_bo("again", true), cx);
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |workspace, _| workspace.bruh_waits.waits.len()),
        1
    );
    sender.update(cx, |chat, _| chat.is_streaming = false);
    workspace.update(cx, |workspace, cx| {
        workspace.settle_thread_waits(&sender, cx)
    });
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.bruh_waits.waits.is_empty())
    });
    assert!(take_resolved_for_test().is_empty());
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn a_bruh_message_the_service_refuses_is_not_sent(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, _, recipient, _) = two_threads(&workspace, cx);
    workspace.update(cx, |workspace, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_crew_for_test(vec![bo()], bruhs_models::crew::CREW_PROTOCOL, cx);
            panel.fail_sends_for_test("Bo's queue is full.");
        });
    });
    sender.update(cx, |chat, _| chat.is_streaming = true);
    assert_eq!(
        ask(&workspace, &sender, message_bo("check", true), cx),
        ThreadAnswer::Pending
    );
    cx.run_until_parked();
    let replies = take_resolved_for_test();
    assert_eq!(replies.len(), 1, "{replies:?}");
    assert!(!replies[0].1.ok);
    assert_eq!(replies[0].1.text, "Not sent: Bo's queue is full.");
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.bruh_waits.waits.is_empty())
    });
    sender.update(cx, |chat, _| chat.is_streaming = false);
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}

#[gpui::test]
fn a_bruh_wait_is_not_held_for_a_turn_that_already_ended(cx: &mut TestAppContext) {
    let (workspace, cx) = fixture(cx);
    let (sender, _, recipient, _) = two_threads(&workspace, cx);
    workspace.update(cx, |workspace, cx| {
        workspace.reactive_automations.update(cx, |panel, cx| {
            panel.show_crew_for_test(vec![bo()], bruhs_models::crew::CREW_PROTOCOL, cx)
        });
    });
    // The sender's turn is over by the time the send comes back.
    sender.update(cx, |chat, _| chat.is_streaming = false);
    assert_eq!(
        ask(&workspace, &sender, message_bo("check", true), cx),
        ThreadAnswer::Pending
    );
    cx.run_until_parked();
    assert_eq!(sent_commands(&workspace, cx).len(), 1);
    workspace.read_with(cx, |workspace, _| {
        assert!(workspace.bruh_waits.waits.is_empty())
    });
    assert!(take_resolved_for_test().is_empty());
    recipient.update(cx, |chat, _| chat.is_streaming = false);
}
