use super::*;

#[gpui::test]
fn live_peel_recovery_opens_in_the_shipping_workspace(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch};
    use bruhs_peel::chat::{desktop_with_recovery, Event, Turn};
    use peel::{Input, Session, Shortcut};
    use std::task::{Context, Poll};

    struct Stream(std::collections::VecDeque<Event>);
    impl Turn for Stream {
        fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
            self.0.pop_front().map_or(Poll::Pending, Poll::Ready)
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let model = desktop_with_recovery(
        dir.path(),
        dir.path(),
        "codex/gpt-5.4".into(),
        |_| unreachable!(),
        None,
        |request| {
            assert_eq!(request.prompt, "Read this");
            Box::new(Stream(
                [
                    Event::Session(Some("session-orange".into())),
                    Event::Text("**partial 🍊**".into()),
                    Event::Tool(bruhs_models::logic::transcript::ToolCall {
                        id: "read".into(),
                        tool: "Read".into(),
                        input: serde_json::json!({"file_path":"example.rs"}),
                        text_offset: None,
                        output: None,
                        is_error: false,
                    }),
                    Event::Output {
                        id: "read".into(),
                        text: "fn main() {}".into(),
                        error: false,
                    },
                ]
                .into(),
            ))
        },
    )
    .unwrap();
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("Saved draft".into())));
    assert!(ui.shortcut(Shortcut::character('s', false, false), Some("draft")));
    for text in ["Read this", "Wait for me"] {
        assert!(ui.input("draft", Input::Edit(text.into())));
        assert!(ui.input("send", Input::Activate));
    }
    for _ in 0..4 {
        ui.poll_local(|| {});
    }
    assert!(ui.shortcut(Shortcut::character('p', true, false), Some("draft")));
    let fold = match &ui.node("reply").unwrap().control {
        peel::Control::Document { actions, .. } => actions
            .iter()
            .find(|a| a.name.ends_with("expand activity"))
            .map(peel::TextAction::id),
        _ => None,
    };
    assert!(match fold {
        Some(id) => ui.input("reply", Input::Open(id)),
        None => ui.input("activity", Input::Activate),
    });
    assert!(
        matches!(&ui.node("reply").unwrap().control, peel::Control::Document {text,..} if text.text().contains("fn main() {}"))
    );
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-new-side-chat", Input::Activate));
    assert!(ui.node("reply").is_none());
    drop(ui);

    let path = std::fs::read_dir(dir.path().join("peel"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|s| s == "json"))
        .unwrap();
    let copy = dir.path().join("desktop.json");
    let original = std::fs::read(&path).unwrap();
    std::fs::copy(&path, &copy).unwrap();
    init(cx);
    let (ws, cx) = launch(cx, &copy);
    let (parent, child) = ws.read_with(cx, |ws, cx| {
        assert_eq!(ws.threads.len(), 2);
        let thread = ws.active_thread().unwrap();
        let child = ws.threads.iter().find(|t| t.id != thread.id).unwrap();
        let side = child.chat.read(cx);
        assert!(side.messages.is_empty() && side.session_id.is_none() && !side.is_streaming);
        let context = side.import_context.as_deref().unwrap();
        assert!(context.contains("partial 🍊") && context.contains("Read this"));
        assert!(!context.contains("Wait for me") && !context.contains("Saved draft"));
        assert!(
            matches!(ws.thread_origins.get(&child.id),
            Some(super::super::super::thread_details::Origin::SideChat(id)) if id == &thread.id),
            "shipping client lost side chat link"
        );

        assert!(thread.pinned);
        let chat = thread.chat.read(cx);
        assert_eq!(chat.session_id.as_deref(), Some("session-orange"));
        assert_eq!(chat.stash[0].text, "Saved draft");
        assert!(chat.queue_held && !chat.is_streaming);
        let queue = chat.prompt_queue.for_thread(&thread.id);
        assert_eq!(queue.len(), 1);
        assert_eq!(queue[0].text, "Wait for me");
        assert_eq!(chat.messages.len(), 2);
        let reply = &chat.messages[1];
        assert_eq!(reply.content.to_string(), "**partial 🍊**");
        assert_eq!(reply.state.error(), Some("Interrupted by restart"));
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].output.as_deref(), Some("fn main() {}"));
        (thread.id.clone(), child.id.clone())
    });
    cx.simulate_resize(gpui::size(px(820.), px(720.)));
    ws.update_in(cx, |ws, _, cx| ws.select_thread_by_id(&child, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    click_debug_selector(cx, "detail-parent");
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| {
        let active = ws.active_thread().unwrap();
        assert_eq!(active.id, parent);
        assert!(active.chat.read(cx).queue_held && !active.chat.read(cx).is_streaming);
    });
    assert_eq!(std::fs::read(path).unwrap(), original);
}

#[gpui::test]
fn sidebar_pin_peel_copy_matches_shipping_transitions(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session, Shortcut};
    let (workspace, cx, id, _) = thread_menu_workspace(cx);
    let state = workspace.update_in(cx, |ws, _, cx| {
        let thread = &mut ws.threads[0];
        thread.settled = true;
        thread.settled_at_ms = Some(thread.updated_at_ms);
        thread.active_rank = Some(7);
        ws.threads[1].pinned = true;
        ws.threads[1].pin_rank = Some(1);
        ws.snapshot(cx)
    });
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::super::write_desktop_state_atomically(&source, &state).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        740.,
    );
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    for pinned in [true, false] {
        let expected = workspace.update_in(cx, |ws, _, cx| {
            ws.toggle_pin_active(cx);
            assert_eq!(ws.threads[0].id, id);
            assert_eq!(ws.threads[0].pinned, pinned);
            ws.snapshot(cx)
        });
        assert!(ui.shortcut(Shortcut::character('p', true, false), Some("draft")));
        let save = ui
            .take_requests()
            .into_iter()
            .find(|request| request.delay().is_none())
            .expect("copy save");
        assert!(ui.complete(save.run().unwrap()));
        let restored = super::super::super::load_desktop_state_from_path(&copy)
            .unwrap()
            .unwrap();
        assert_eq!(restored.active_thread_id, expected.active_thread_id);
        assert_eq!(
            serde_json::to_value(restored.threads).unwrap(),
            serde_json::to_value(expected.threads).unwrap()
        );
        assert_eq!(ui.node("threads").unwrap().selected, Some(0));
        assert!(
            matches!(&ui.node("draft").unwrap().control, peel::Control::Editor { value, .. } if value == "keep 🍊")
        );
    }
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn sidebar_rename_peel_matches_saved_inactive_thread(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, current, other) = thread_menu_workspace(cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_window_active()));
    let state = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::super::write_desktop_state_atomically(&source, &state).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        740.,
    );
    assert!(ui.input("draft", Input::Edit("unsent 🍊".into())));
    for (draft, finish, title) in [
        ("Discard this", Input::Cancel, "Alpha session"),
        ("   ", Input::Activate, "Alpha session"),
        ("  Café 日本語 🍊  ", Input::Activate, "Café 日本語 🍊"),
        ("  After blur  ", Input::Blur, "After blur"),
    ] {
        open_thread_menu_by_right_click(cx, &other);
        click_debug_selector(cx, "desktop-thread-menu-rename");
        cx.run_until_parked();
        cx.simulate_input(draft);
        assert!(ui.input("threads", Input::ContextMenu(1, "rename")));
        assert!(ui.input("rename", Input::Edit(draft.into())));
        match finish {
            Input::Cancel => press_key(cx, "escape"),
            Input::Activate => press_key(cx, "enter"),
            Input::Blur => workspace.update_in(cx, |ws, window, cx| {
                let row = ws
                    .sidebar_viewport
                    .borrow()
                    .row_targets(ws.threads[0].chat.entity_id())
                    .unwrap()[0]
                    .clone();
                row.focus(window, cx);
            }),
            _ => unreachable!(),
        }
        cx.run_until_parked();
        assert!(ui.input("rename", finish));
        let mut jobs = ui
            .take_requests()
            .into_iter()
            .filter(|job| job.delay().is_none());
        if title != "Alpha session" {
            assert!(ui.complete(jobs.next().expect("title save").run().unwrap()));
        }
        assert!(jobs.next().is_none());
        let expected = workspace.read_with(cx, |ws, cx| {
            assert!(
                ws.sidebar_rename.is_none(),
                "rename for {draft:?} did not finish"
            );
            ws.snapshot(cx)
        });
        let actual = super::super::super::load_desktop_state_from_path(&copy)
            .unwrap()
            .unwrap();
        assert_eq!(expected.active_thread_id.as_deref(), Some(current.as_str()));
        assert_eq!(actual.active_thread_id, expected.active_thread_id);
        assert_eq!(actual.threads[1].title, title);
        assert_eq!(
            serde_json::to_value(actual.threads).unwrap(),
            serde_json::to_value(expected.threads).unwrap()
        );
        assert!(
            matches!(&ui.node("draft").unwrap().control,peel::Control::Editor{value,..} if value=="unsent 🍊")
        );
    }
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn sidebar_snooze_peel_matches_saved_choice_calendar_and_undo(cx: &mut gpui::TestAppContext) {
    use bruhs_ui::snooze::{local_datetime_ms, Choice};
    use peel::{Input, Session};
    let (workspace, cx, current, other) = thread_menu_workspace(cx);
    let state = workspace.update_in(cx, |ws, _, cx| {
        ws.threads[1].pinned = true;
        ws.threads[1].pin_rank = Some(12);
        ws.snooze_options = Some(vec![Choice::After { minutes: 135 }]);
        ws.sidebar_snoozed_open = false;
        cx.notify();
        ws.snapshot(cx)
    });
    cx.run_until_parked();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::super::write_desktop_state_atomically(&source, &state).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        740.,
    );
    assert!(ui.input("draft", Input::Edit("unsent 🍊".into())));
    for custom in [false, true] {
        open_thread_menu_by_right_click(cx, &other);
        click_debug_selector(cx, "desktop-thread-menu-snooze");
        cx.run_until_parked();
        assert!(ui.input("threads", Input::ContextMenu(1, "snooze")));
        let start = EpochMs::now().as_millis();
        if custom {
            click_debug_selector(cx, "desktop-thread-menu-custom");
            cx.run_until_parked();
            assert!(ui.input("snooze-options", Input::Open(8)));
            for value in ["2001-01-01T09:00", "2099-06-15T09:30"] {
                workspace.update_in(cx, |ws, window, cx| {
                    ws.snooze_inputs
                        .when
                        .update(cx, |field, cx| field.set_value(value, window, cx));
                });
                click_debug_selector(cx, "desktop-snooze-submit");
                cx.run_until_parked();
                assert!(ui.input("snooze-when", Input::Edit(value.into())));
                assert!(ui.input("snooze-submit", Input::Activate));
                assert_eq!(ui.dialog_bounds().is_some(), value.starts_with("2001"));
            }
        } else {
            click_debug_selector(cx, "desktop-thread-snooze-0");
            assert!(ui.input("snooze-options", Input::Activate));
        }
        cx.run_until_parked();
        let end = EpochMs::now().as_millis();
        for undo in [false, true] {
            if undo {
                workspace.update_in(cx, |ws, window, cx| ws.undo_sidebar(window, cx));
                assert!(ui.input("undo-shelf", Input::Activate));
                cx.run_until_parked();
            }
            let save = ui
                .take_requests()
                .into_iter()
                .find(|job| job.delay().is_none())
                .unwrap();
            assert!(ui.complete(save.run().unwrap()));
            let expected = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
            let mut actual = super::super::super::load_desktop_state_from_path(&copy)
                .unwrap()
                .unwrap();
            assert_eq!(expected.active_thread_id.as_deref(), Some(current.as_str()));
            assert_eq!(actual.active_thread_id, expected.active_thread_id);
            for snapshot in [&expected, &actual] {
                let until = snapshot.threads[1].snoozed_until_ms;
                if undo {
                    assert_eq!(until, None);
                } else if custom {
                    assert_eq!(until, local_datetime_ms("2099-06-15T09:30"));
                } else {
                    assert!((start..=end).contains(&(until.unwrap() - 135 * 60_000)));
                }
            }
            actual.threads[1].snoozed_until_ms = expected.threads[1].snoozed_until_ms;
            assert_eq!(
                serde_json::to_value(actual.threads).unwrap(),
                serde_json::to_value(expected.threads).unwrap()
            );
            assert!(
                matches!(&ui.node("draft").unwrap().control,peel::Control::Editor{value,..} if value=="unsent 🍊")
            );
        }
    }
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn sidebar_shelf_peel_row_menu_matches_shipping_inactive_thread(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, current, other) = thread_menu_workspace(cx);
    let state = workspace.update_in(cx, |ws, _, cx| {
        ws.threads[1].pinned = true;
        ws.threads[1].pin_rank = Some(12);
        ws.threads[1].active_rank = Some(21);
        ws.sidebar_settled_open = false;
        cx.notify();
        ws.snapshot(cx)
    });
    cx.run_until_parked();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::super::write_desktop_state_atomically(&source, &state).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        740.,
    );
    assert!(ui.input("draft", Input::Edit("leave this open 🍊".into())));
    let start = bruhs_models::EpochMs::now();
    for settle in [true, false] {
        if settle {
            open_thread_menu_by_right_click(cx, &other);
            click_debug_selector(cx, "desktop-thread-menu-settle");
            assert!(ui.input("threads", Input::ContextMenu(1, "settle")));
            assert!(!ui.input("threads", Input::ContextMenu(1, "unpin")));
        } else {
            workspace.update_in(cx, |ws, window, cx| ws.undo_sidebar(window, cx));
            assert!(ui.input("undo-shelf", Input::Activate));
        }
        cx.run_until_parked();
        let expected = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
        assert_eq!(expected.threads[1].settled, settle);
        assert_eq!(expected.active_thread_id.as_deref(), Some(current.as_str()));
        let save = ui
            .take_requests()
            .into_iter()
            .find(|request| request.delay().is_none())
            .unwrap();
        assert!(ui.complete(save.run().unwrap()));
        let mut restored = super::super::super::load_desktop_state_from_path(&copy)
            .unwrap()
            .unwrap();
        assert_eq!(restored.active_thread_id, expected.active_thread_id);
        if settle {
            let interval = start..=bruhs_models::EpochMs::now();
            for snapshot in [&expected, &restored] {
                assert!(interval.contains(&snapshot.threads[1].settled_at_ms.unwrap()));
            }
            restored.threads[1].settled_at_ms = expected.threads[1].settled_at_ms;
        }
        assert_eq!(
            serde_json::to_value(restored.threads).unwrap(),
            serde_json::to_value(expected.threads).unwrap()
        );
        assert_eq!(ui.node("threads").unwrap().selected, Some(0));
        assert!(
            matches!(&ui.node("draft").unwrap().control,peel::Control::Editor{value,..} if value=="leave this open 🍊")
        );
    }
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn saved_prompts_round_trip_through_peel_and_the_desktop_loader(cx: &mut gpui::TestAppContext) {
    use peel::{Control, Input, Session, Shortcut};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.threads[0].chat.update(cx, |chat, cx| {
            chat.input_state.update(cx, |input, cx| {
                input.set_value("Summarize 🍊\nInclude tests", window, cx)
            });
            chat.stash_current_draft(window, cx);
        });
    });
    cx.run_until_parked();
    let state = workspace.read_with(cx, |workspace, cx| workspace.snapshot(cx));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::super::write_desktop_state_atomically(&source, &state).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        740.,
    );
    assert!(ui.input("draft", Input::Edit("First  ".into())));
    assert!(ui.input("stash", Input::Activate));
    assert!(ui.input("saved-prompts", Input::Activate));
    let combined = "First\nSummarize 🍊\nInclude tests";
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor {value, ..} if value == combined)
    );
    assert!(ui.shortcut(Shortcut::character('s', false, false), Some("draft")));
    let job = ui.take_requests().pop().expect("save to local copy");
    assert!(ui.complete(job.run().unwrap()));
    let mut restored = super::super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    let new = restored.saved_prompts.remove(0);
    assert_eq!(new.text, combined);
    assert_eq!(
        new.source_thread.as_deref(),
        Some(state.threads[0].id.as_str())
    );
    assert_ne!(new.id, restored.saved_prompts[0].id);
    let before = super::super::super::load_desktop_state_from_path(&source)
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::to_value(restored).unwrap(),
        serde_json::to_value(before).unwrap()
    );
    assert!(ui.input("scope", Input::Activate));
    assert!(ui.input("scope-query", Input::Edit("Alpha".into())));
    assert!(ui.input("scope-query", Input::Activate));
    assert!(ui.input("model", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("5.4".into())));
    assert!(ui.input("model-query", Input::Activate));
    assert!(ui.input("model-options", Input::Down));
    assert!(ui.input("model-options", Input::Activate));
    assert!(ui.input("favorite-model", Input::Activate));
    assert!(ui.dismiss_dialog());
    drop(ui);
    let restored = super::super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert_eq!(restored.sidebar_project_filter, ["/tmp/alpha"]);
    assert_eq!(restored.saved_prompts[0].text, combined);
    assert_eq!(restored.active_thread_id, state.active_thread_id);
    assert_eq!(restored.current_model, state.current_model);
    assert!(restored.favorite_models.contains("codex/gpt-5.4"));
    let thread = &restored.threads[0];
    assert_eq!(thread.model_id, "gpt-5.4");
    let effort = bruhs_models::delivery::generation::OptionKind::Effort;
    assert_eq!(thread.model_options.configured(effort), Some("medium"));
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
async fn new_thread_copy_reopens_side_chat_in_gpui_and_survives_rollback(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::launch::{init, launch, quit, saved};
    use peel::{Input, Session, Shortcut};

    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &source);
    let parent = workspace.update_in(cx, |ws, _, cx| {
        let thread = &ws.threads[0];
        let id = thread.id.clone();
        thread.chat.update(cx, |chat, _| {
            chat.import_context = Some("Frozen project context".into());
        });
        ws.persist(cx);
        id
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let original = std::fs::read(&source).unwrap();
    let before = load_desktop_state_from_path(&source).unwrap().unwrap();
    let start = before.threads.len();

    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1720.,
        920.,
    );
    assert!(ui.input("detail-new-side-chat", Input::Activate));
    let first = ui
        .take_requests()
        .pop()
        .expect("create side chat")
        .run()
        .unwrap();
    assert!(ui.shortcut(Shortcut::character('n', false, false), Some("draft")));
    assert!(ui.complete(first));
    let delayed = ui.take_requests().pop().expect("create second thread");
    drop(ui);
    let state = load_desktop_state_from_path(&copy).unwrap().unwrap();
    assert_eq!(state.threads.len(), start + 2);
    let child = &state.threads[start];
    let last = &state.threads[start + 1];
    assert_eq!(state.thread_origins[&child.id].parent(), parent);
    assert_eq!(
        child.import_context.as_deref(),
        Some("Frozen project context")
    );
    assert!(child.run_locked);
    assert!(!last.run_locked);
    assert!(last.import_context.is_none());
    assert_eq!(state.active_thread_id.as_ref(), Some(&last.id));
    for thread in [child, last] {
        assert!(thread.messages.is_empty());
        assert!(thread.prompt_queue.is_empty());
        assert!(thread.session_id.is_none());
        assert_eq!(thread.project_name, before.threads[0].project_name);
        assert!(bruhs_models::Uuid::parse_str(&thread.id).is_ok());
    }

    let (reopened, cx) = launch(&mut relaunch, &copy);
    reopened.update_in(cx, |ws, window, cx| {
        assert_eq!(ws.threads.len(), start + 2);
        assert_eq!(ws.active_thread_id.as_ref(), Some(&parent));
        assert_eq!(ws.thread_origins[&child.id].parent(), parent);
        let thread = ws.threads.iter().find(|t| t.id == child.id).unwrap();
        thread.chat.update(cx, |chat, cx| {
            assert_eq!(
                chat.import_context.as_deref(),
                Some("Frozen project context")
            );
            assert!(!chat.is_streaming);
            chat.set_composer_draft("After rollback".into(), window, cx);
            chat.stash_current_draft(window, cx);
        });
        ws.persist(cx);
    });
    cx.run_until_parked();
    saved(&reopened, cx).await;
    quit(&reopened, cx);
    let after = std::fs::read(&copy).unwrap();
    assert!(delayed.run().is_none());
    assert_eq!(std::fs::read(&copy).unwrap(), after);
    let stored = load_desktop_state_from_path(&copy).unwrap().unwrap();
    assert_eq!(stored.threads.len(), start + 2);
    assert_eq!(stored.thread_origins[&child.id].parent(), parent);
    assert_eq!(stored.saved_prompts[0].text, "After rollback");
    assert_eq!(std::fs::read(&source).unwrap(), original);
}

#[gpui::test]
async fn saved_prompts_peel_rollback_keeps_the_queue_on_hold(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch, quit, saved};
    use peel::{Input, Session, Shortcut};

    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &source);
    let (id, queued) = workspace.update_in(cx, |ws, _, cx| {
        let thread = &ws.threads[0];
        let id = thread.id.clone();
        let queued = thread.chat.update(cx, |chat, _| {
            chat.queue_held = true;
            chat.prompt_queue.push(&id, "First 🍊", 1.).unwrap();
            chat.prompt_queue.push(&id, "Second\nline", 2.).unwrap();
            chat.prompt_queue.for_thread(&id)
        });
        ws.persist(cx);
        (id, queued)
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let original = std::fs::read(&source).unwrap();

    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        740.,
    );
    let draft = "Review 🍊\nKeep this draft";
    assert!(ui.input("draft", Input::Edit(draft.into())));
    assert!(ui.shortcut(Shortcut::character('s', false, false), Some("draft")));
    let delayed = ui.take_requests().pop().expect("pending copy save");
    drop(ui);

    let (reopened, cx) = launch(&mut relaunch, &copy);
    reopened.update_in(cx, |ws, window, cx| {
        assert_eq!(ws.active_thread_id.as_ref(), Some(&id));
        ws.threads[0].chat.update(cx, |chat, cx| {
            assert_eq!(chat.stash.len(), 1);
            assert_eq!(chat.stash[0].text, draft);
            assert_eq!(chat.stash[0].source_thread.as_ref(), Some(&id));
            assert!(chat.queue_held);
            assert!(!chat.is_streaming);
            assert!(chat.messages.is_empty());
            assert_eq!(chat.prompt_queue.for_thread(&id), queued);
            chat.set_composer_draft("After rollback".into(), window, cx);
            chat.stash_current_draft(window, cx);
        });
    });
    cx.run_until_parked();
    saved(&reopened, cx).await;
    quit(&reopened, cx);
    let after = std::fs::read(&copy).unwrap();
    assert!(delayed.run().is_none());
    assert_eq!(std::fs::read(&copy).unwrap(), after);
    let final_state = load_desktop_state_from_path(&copy).unwrap().unwrap();
    assert_eq!(final_state.saved_prompts.len(), 2);
    assert_eq!(final_state.saved_prompts[0].text, "After rollback");
    assert_eq!(final_state.saved_prompts[1].text, draft);
    assert_eq!(final_state.threads[0].prompt_queue, queued);
    assert!(final_state.threads[0].messages.is_empty());
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn saved_prompts_are_shared_and_serialized_with_the_workspace(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.threads[0].chat.update(cx, |chat, cx| {
            chat.input_state.update(cx, |input, cx| {
                input.set_value("Summarize the changes", window, cx)
            });
            chat.stash_current_draft(window, cx);
        });
    });
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, cx| {
        assert_eq!(
            workspace.threads[1].chat.read(cx).stash[0].text,
            "Summarize the changes"
        );
        let json = serde_json::to_value(workspace.snapshot(cx)).unwrap();
        assert_eq!(json["saved_prompts"][0]["text"], "Summarize the changes");
    });
}

#[gpui::test]
async fn live_shortcuts_follow_the_workspace_across_both_clients(cx: &mut gpui::TestAppContext) {
    use super::super::launch::{init, launch, quit, saved};
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
    use peel::{Input, Session, Shortcut};

    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    let peel_window = || {
        let services = DesktopServices::from(FileStore::new(|_, _| Err("no uploads"), |_| false))
            .with_live_store(path.clone());
        let app = desktop_with_files(
            Some(dir.path()),
            None,
            "codex/gpt-5.4".into(),
            |_| unreachable!(),
            None,
            services,
            |_| panic!("unexpected submission"),
        )
        .unwrap();
        Session::new(app, 1280., 740.)
    };
    let mut ui = peel_window();
    assert!(ui.input("draft", Input::Edit("Unsent".into())));
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert!(ui.input("keyboard-search", Input::Edit("Toggle sidebar".into())));
    assert!(ui.input("keyboard-search", Input::Activate));
    assert!(ui.input("keyboard-key", Input::Edit("mod+alt+u".into())));
    assert!(ui.input("keyboard-when", Input::Edit("composerFocus".into())));
    assert!(ui.input("keyboard-save", Input::Activate));
    drop(ui);

    init(cx);
    let (workspace, cx) = launch(cx, &path);
    let key = if cfg!(target_os = "macos") {
        "cmd-alt-u"
    } else {
        "ctrl-alt-u"
    };
    workspace.update_in(cx, |ws, window, cx| {
        ws.workspace_focus_handle.focus(window, cx)
    });
    cx.run_until_parked();
    press_key(cx, key);
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.sidebar_visible);
        ws.active_thread()
            .unwrap()
            .chat
            .clone()
            .update(cx, |chat, cx| chat.focus_composer(window, cx));
    });
    cx.run_until_parked();
    press_key(cx, key);
    workspace.update_in(cx, |ws, _, cx| {
        assert!(
            !ws.sidebar_visible,
            "GPUI did not dispatch the shortcut saved in Peel"
        );
        let rule = ws
            .keybindings
            .iter_mut()
            .find(|r| r.command == "sidebar.toggle")
            .unwrap();
        assert_eq!(rule.when.as_deref(), Some("composerFocus"));
        rule.key = "mod+alt+j".into();
        ws.sync_keybindings(cx);
        ws.persist(cx);
    });
    saved(&workspace, cx).await;
    quit(&workspace, cx);

    let mut ui = peel_window();
    let before = ui.node("threads").is_some();
    assert!(!ui.shortcut(Shortcut::character('u', false, true), Some("draft")));
    assert!(ui.shortcut(Shortcut::character('j', false, true), Some("draft")));
    assert_ne!(ui.node("threads").is_some(), before);
    assert!(
        matches!(&ui.node("draft").unwrap().control, peel::Control::Editor { value, .. } if value == "Unsent")
    );
}
