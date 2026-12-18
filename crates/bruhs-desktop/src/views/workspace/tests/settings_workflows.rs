use super::*;
use bruhs_models::delivery::writer_catalog::WriterCatalog;
use bruhs_models::theme::Role as ThemeRole;

#[gpui::test]
fn live_peel_recovery_opens_in_the_shipping_workspace(cx: &mut gpui::TestAppContext) {
    use super::launch::{init, launch};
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
    assert!(ui.input("activity", Input::Activate));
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
            Some(super::super::thread_details::Origin::SideChat(id)) if id == &thread.id),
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
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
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
        let restored = super::super::load_desktop_state_from_path(&copy)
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
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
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
        let actual = super::super::load_desktop_state_from_path(&copy)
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
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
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
            let mut actual = super::super::load_desktop_state_from_path(&copy)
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
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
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
        let mut restored = super::super::load_desktop_state_from_path(&copy)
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
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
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
    let mut restored = super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    let new = restored.saved_prompts.remove(0);
    assert_eq!(new.text, combined);
    assert_eq!(
        new.source_thread.as_deref(),
        Some(state.threads[0].id.as_str())
    );
    assert_ne!(new.id, restored.saved_prompts[0].id);
    let before = super::super::load_desktop_state_from_path(&source)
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
    let restored = super::super::load_desktop_state_from_path(&copy)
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
    use super::launch::{init, launch, quit, saved};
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
    use super::launch::{init, launch, quit, saved};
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

#[cfg(target_os = "macos")]
#[gpui::test]
fn browser_link_target_and_search_engine_reach_the_live_preview(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::Browser, cx);
        workspace.select_settings_option("settings-browser-search-engine", "brave", window, cx);
        workspace.select_settings_option("settings-browser-zoom", "125", window, cx);
        workspace.select_settings_option("settings-browser-appearance", "dark", window, cx);
        workspace.select_settings_option("settings-browser-link-target", "app", window, cx);
        let saved = workspace
            .snapshot(cx)
            .browser_preferences
            .expect("browser settings saved");
        assert_eq!(saved.zoom_percent, 125);
        assert_eq!(saved.appearance.key(), "dark");
        assert_eq!(
            saved.address("rust borrow").as_deref(),
            Some("https://search.brave.com/search?q=rust%20borrow")
        );
        workspace.close_transient_surfaces();
        workspace.open_web_link(
            &bruhs_ui::text::OpenWebLink("https://example.org/docs".into()),
            window,
            cx,
        );
        assert!(workspace.preview_panel_visible);
        assert_eq!(
            workspace.preview_panel.read(cx).url(),
            Some("https://example.org/docs")
        );
    });
}

fn scheduled_task_workspace(
    cx: &mut gpui::TestAppContext,
    kind: bruhs_models::reactive::SourceKind,
) -> (
    Entity<Workspace>,
    &mut gpui::VisualTestContext,
    Entity<crate::views::reactive_automations::ReactiveAutomations>,
) {
    scheduled_task_workspace_with(cx, kind, |_| {})
}

fn scheduled_task_workspace_with(
    cx: &mut gpui::TestAppContext,
    kind: bruhs_models::reactive::SourceKind,
    configure: impl FnOnce(&mut bruhs_models::reactive::ReactiveSnapshot),
) -> (
    Entity<Workspace>,
    &mut gpui::VisualTestContext,
    Entity<crate::views::reactive_automations::ReactiveAutomations>,
) {
    use bruhs_models::reactive::{EventSource, ReactiveAgent, ReactiveSnapshot, Subscription};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let panel = workspace.update_in(cx, |workspace, window, cx| {
        let panel = workspace.reactive_automations.clone();
        panel.update(cx, |panel, cx| {
            let mut snapshot = ReactiveSnapshot {
                agents: vec![ReactiveAgent {
                    id: "agent".into(),
                    name: "Weekly changes".into(),
                    instructions: "Summarize changes".into(),
                    model: "codex".into(),
                    project_path: "/repo".into(),
                    memory: String::new(),
                    enabled: true,
                }],
                sources: vec![EventSource {
                    id: "clock".into(),
                    name: "Daily".into(),
                    enabled: true,
                    kind,
                }],
                subscriptions: vec![Subscription {
                    id: "task".into(),
                    agent_id: "agent".into(),
                    source_id: "clock".into(),
                    enabled: true,
                    auto_run: true,
                    instructions: "Summarize".into(),
                    debounce_ms: 0,
                    throttle_ms: 0,
                    webhook_filters: Vec::new(),
                    webhook_prompt: None,
                    webhook_security: Default::default(),
                    webhook_dedupe: Default::default(),
                    task_title: None,
                    task_conversation: Default::default(),
                    task_checkout: Default::default(),
                    on_busy: Default::default(),
                }],
                ..Default::default()
            };
            configure(&mut snapshot);
            panel.show_snapshot_for_test(snapshot, cx);
        });
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::ScheduledTasks, cx);
        panel
    });
    cx.run_until_parked();
    (workspace, cx, panel)
}

#[gpui::test]
fn scheduled_task_link_opens_its_saved_thread_with_an_empty_recent_history(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::{
        crew::{BruhState, BruhStatus},
        ids::ThreadId,
        reactive::{SourceKind, TaskConversation},
    };
    let thread = ThreadId::new_v4();
    let (workspace, cx, panel) =
        scheduled_task_workspace_with(cx, SourceKind::Webhook, |snapshot| {
            snapshot.subscriptions[0].task_conversation = TaskConversation::Continue;
            snapshot.task_threads.insert("task".into(), thread.clone());
            snapshot.bruhs.push(BruhState {
                agent_id: "agent".into(),
                name: "Release assistant".into(),
                look: Default::default(),
                status: BruhStatus::Asleep,
                access: Default::default(),
                effort: None,
                next_wake_ms: None,
                unread: 0,
                computer: false,
                vault: Vec::new(),
                apps: Vec::new(),
                mail: Vec::new(),
            });
        });
    click_debug_selector(cx, "settings-enable-task-task");
    cx.simulate_keystrokes("shift-tab enter");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "task-thread-header");
    cx.simulate_input("Inspect the report");
    super::keys::press(cx, "enter");
    panel.read_with(cx, |panel, _| {
        assert_eq!(
            panel.sent_for_test().last(),
            Some(&bruhs_models::reactive::ReactiveCommand::ChatInTaskThread {
                task_id: "task".into(),
                thread_id: thread.clone(),
                message: "Inspect the report".into(),
            })
        );
    });
    workspace.update_in(cx, |ws, window, cx| {
        assert!(!ws.settings_visible());
        assert_eq!(ws.snapshot(cx).task_thread_view.unwrap().thread_id, thread);
        assert_eq!(panel.read(cx).task_thread().unwrap().thread_id, thread);
        ws.activate_sidebar_view(
            AppView::Bruh {
                agent_id: "agent".into(),
            },
            window,
            cx,
        );
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "task-thread-header");
    assert_rendered_bounds(cx, "desktop-bruh-header");
}

#[gpui::test]
fn scheduled_thread_delete_requires_confirmation_and_returns_to_settings_after_success(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::{
        crew::{BruhState, BruhStatus},
        ids::ThreadId,
        reactive::{ReactiveCommand, SourceKind, TaskConversation},
    };
    let thread = ThreadId::new_v4();
    let (workspace, cx, panel) = scheduled_task_workspace_with(cx, SourceKind::Webhook, |s| {
        s.can_delete_task_threads = true;
        s.subscriptions[0].task_conversation = TaskConversation::Continue;
        let mut other = s.subscriptions[0].clone();
        other.id = "other".into();
        other.task_title = Some("Evening".into());
        s.subscriptions.push(other);
        for task in ["task", "other"] {
            s.task_threads.insert(task.into(), thread.clone());
        }
        s.bruhs.push(BruhState {
            agent_id: "agent".into(),
            name: "Release assistant".into(),
            status: BruhStatus::Asleep,
            look: Default::default(),
            access: Default::default(),
            effort: None,
            next_wake_ms: None,
            unread: 0,
            computer: false,
            vault: Vec::new(),
            apps: Vec::new(),
            mail: Vec::new(),
        });
    });
    click_debug_selector(cx, "task-open-thread-task");
    click_debug_selector(cx, "task-thread-actions");
    super::keys::press(cx, "escape");
    assert_no_rendered_bounds(cx, "task-thread-delete");
    super::keys::press(cx, "enter");
    assert_rendered_bounds(cx, "task-thread-delete");
    super::keys::press(cx, "enter");
    click_prompt_button(cx, 0);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "task-thread-header");
    panel.read_with(cx, |p, _| assert!(p.sent_for_test().is_empty()));
    let expected = ReactiveCommand::DeleteTaskThread {
        thread_id: thread.clone(),
        linked_tasks: ["task".to_string(), "other".to_string()]
            .into_iter()
            .collect(),
    };
    click_debug_selector(cx, "task-thread-actions");
    click_debug_selector(cx, "task-thread-delete");
    click_prompt_button(cx, 1);
    cx.run_until_parked();
    panel.read_with(cx, |p, _| {
        assert_eq!(p.sent_for_test(), std::slice::from_ref(&expected))
    });
    panel.update(cx, |p, cx| p.answer_last_for_test(Default::default(), cx));
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-dialog");
    assert_rendered_bounds(cx, "scheduled-tasks-empty");
    workspace.read_with(cx, |w, _| assert!(w.task_thread_view.is_none()));
}

#[gpui::test]
fn scheduled_destination_search_selects_a_project_thread_and_preserves_its_agent(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::{
        ids::ThreadId,
        reactive::{ReactiveCommand, SourceKind, TaskConversation},
    };
    let target = ThreadId::new_v4();
    let (_, cx, panel) =
        scheduled_task_workspace_with(cx, SourceKind::Schedule { every_ms: 60_000 }, |snapshot| {
            snapshot.selected_task_threads = Some(Default::default());
            snapshot.subscriptions[0].task_conversation = TaskConversation::Continue;
            for (id, project) in [("same", "/repo"), ("foreign", "/other")] {
                let mut agent = snapshot.agents[0].clone();
                agent.id = id.into();
                agent.project_path = project.into();
                agent.model = "claude-sonnet-4-6".into();
                let mut sub = snapshot.subscriptions[0].clone();
                sub.agent_id = id.into();
                sub.id = id.into();
                sub.task_title = Some(format!("{id} release audit"));
                snapshot.agents.push(agent);
                snapshot.subscriptions.push(sub);
                snapshot.task_threads.insert(
                    id.into(),
                    if id == "same" {
                        target.clone()
                    } else {
                        ThreadId::new_v4()
                    },
                );
            }
        });
    cx.simulate_resize(gpui::size(px(1040.), px(860.)));
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    let trigger = rendered_bounds(cx, "task-destination-thread");
    cx.simulate_event(gpui::ScrollEvent {
        position: scroll.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(
            px(0.),
            scroll.center().y - trigger.center().y,
        )),
        ..Default::default()
    });
    cx.run_until_parked();
    click_debug_selector(cx, "task-destination-thread");
    cx.simulate_input("foreign");
    assert!(cx
        .debug_bounds("task-destination-thread-option-destination-0")
        .is_none());
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("release audit");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "task-destination-thread-option-destination-0");
    assert!(cx
        .debug_bounds("task-destination-thread-option-destination-1")
        .is_none());
    super::keys::press(cx, "enter");
    assert!(cx.debug_bounds("task-destination-thread-list").is_none());
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |p, _| {
        let Some(ReactiveCommand::SaveScheduledTask {
            automation,
            destination,
            ..
        }) = p.sent_for_test().last()
        else {
            panic!("missing task save")
        };
        assert_eq!(
            destination.as_ref(),
            Some(&bruhs_models::reactive::TaskDestinationEdit::Existing {
                thread_id: target.clone()
            })
        );
        assert_eq!(automation.agent.id, "same");
        assert_eq!(automation.agent.model, "claude-sonnet-4-6");
        assert_eq!(automation.agent.instructions, "Summarize changes");
        assert!(automation.subscription.instructions.contains("Summarize"));
    });
}

#[gpui::test]
fn scheduled_tasks_manage_the_selected_subscription(cx: &mut gpui::TestAppContext) {
    use bruhs_models::reactive::{ReactiveChange, ReactiveCommand, SourceKind};
    let (workspace, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Schedule {
            every_ms: 86_400_000,
        },
    );
    for (width, stacked) in [(820., true), (1040., false)] {
        cx.simulate_resize(gpui::size(px(width), px(820.)));
        cx.run_until_parked();
        let title = rendered_bounds(cx, "scheduled-task-name-task");
        let actions = rendered_bounds(cx, "task-actions-task");
        if stacked {
            assert!(actions.top() > title.bottom());
            assert!(actions.left() < title.right());
        } else {
            assert!(actions.left() > title.right());
        }
    }
    click_debug_selector(cx, "settings-enable-task-task");
    panel.read_with(cx, |p, _| assert!(matches!(p.sent_for_test().last(), Some(ReactiveCommand::SetAutomationEnabled { id, enabled:false }) if id=="task")));
    click_debug_selector(cx, "task-actions-task");
    super::keys::press(cx, "down");
    super::keys::press(cx, "enter");
    panel.read_with(cx, |p, _| assert!(matches!(p.sent_for_test().last(), Some(ReactiveCommand::RunScheduledTask { id, .. }) if id == "task")));
    assert!(cx.debug_bounds("scheduled-task-actions-menu").is_none());
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Delete");
    workspace.update_in(cx, |ws, _, cx| {
        ws.set_settings_section(super::super::SettingsSection::Notifications, cx);
        ws.set_settings_section(super::super::SettingsSection::ScheduledTasks, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("schedule-delete-confirm").is_none());
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Delete");
    super::keys::press(cx, "enter"); // Cancel has initial focus.
    cx.run_until_parked();
    panel.read_with(cx, |p, _| assert_eq!(p.sent_for_test().len(), 2));
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Delete");
    click_debug_selector(cx, "schedule-delete-confirm");
    cx.run_until_parked();
    panel.read_with(cx, |p, _| assert!(matches!(p.sent_for_test().last(), Some(ReactiveCommand::Apply {change:ReactiveChange::DeleteSubscription { id }}) if id=="task")));
    click_debug_selector(cx, "reactive-New task");
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-schedule-fields-calendar").is_some());
    // All modes share one segmented control. The arrow keys move and choose.
    cx.simulate_resize(gpui::size(px(1040.), px(960.)));
    cx.run_until_parked();
    let first = rendered_bounds(cx, "task-schedule-type-0");
    assert!(rendered_bounds(cx, "scheduled-task-dialog-scroll").contains(&first.center()));
    let last = rendered_bounds(cx, "task-schedule-type-3");
    assert_eq!(first.top(), last.top());
    click_debug_selector(cx, "task-schedule-type-0");
    assert!(cx.debug_bounds("task-schedule-fields-calendar").is_some());
    super::keys::press(cx, "right");
    assert!(cx.debug_bounds("task-schedule-fields-once").is_some());
    super::keys::press(cx, "right");
    assert!(cx.debug_bounds("task-schedule-fields-schedule").is_some());
    click_debug_selector(cx, "task-schedule-type-3");
    assert!(cx.debug_bounds("task-schedule-days").is_none());
    super::keys::press(cx, "home");
    assert!(cx.debug_bounds("task-schedule-days").is_some());
    assert!(cx
        .debug_bounds("reactive-A command reports a change")
        .is_none());
    let dialog = rendered_bounds(cx, "scheduled-task-dialog");
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    let submit = rendered_bounds(cx, "reactive-Create task");
    assert!(submit.top() >= scroll.bottom() && submit.bottom() <= dialog.bottom());
    cx.simulate_event(gpui::ScrollEvent {
        position: scroll.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-300.))),
        ..Default::default()
    });
    cx.run_until_parked();
    assert_eq!(rendered_bounds(cx, "reactive-Create task"), submit);
    // Walking backwards through the first input wraps to the footer.
    let (start, _) = workspace.update_in(cx, |ws, _, cx| ws.active_modal_focus_bounds(cx));
    for key in ["shift-tab", "shift-tab", "tab", "tab"] {
        cx.simulate_keystrokes(key);
        assert!(
            cx.update(|window, cx| start.contains_focused(window, cx)),
            "{key} kept focus inside the task dialog"
        );
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("scheduled-task-dialog").is_none());
    assert!(cx.debug_bounds("desktop-settings-dialog").is_some());
    super::keys::press(cx, "enter");
    assert!(
        cx.debug_bounds("reactive-Create task").is_some(),
        "focus returns to New task"
    );
    click_debug_selector(cx, "reactive-Cancel");
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    assert!(cx.debug_bounds("reactive-Save task").is_some());
    click_debug_selector(cx, "scheduled-task-close");
    super::keys::press(cx, "enter");
    assert!(
        cx.debug_bounds("scheduled-task-actions-menu").is_some(),
        "focus returns to the row’s action button"
    );
    super::keys::press(cx, "enter");
    assert!(
        cx.debug_bounds("reactive-Save task").is_some(),
        "the menu focuses Edit"
    );
    click_debug_selector(cx, "reactive-Cancel");
    workspace.update_in(cx, |w, window, cx| {
        w.select_settings_option("settings-project-defaults-scope", "/other", window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-actions-task").is_none());
    assert!(cx.debug_bounds("scheduled-tasks-empty").is_some());
    workspace.update_in(cx, |w, window, cx| {
        w.select_settings_option("settings-project-defaults-scope", "/repo", window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("task-actions-task").is_some());
    click_debug_selector(cx, "reactive-New task");
    click_debug_selector(cx, "reactive-Create task");
    assert!(cx.debug_bounds("task-save-error").is_some());
    let dialog = rendered_bounds(cx, "scheduled-task-dialog");
    let outside = gpui::point(dialog.left() - px(2.), dialog.center().y);
    cx.simulate_click(outside, gpui::Modifiers::default());
    cx.run_until_parked();
    assert!(cx.debug_bounds("scheduled-task-dialog").is_none());
    assert!(cx.debug_bounds("desktop-settings-dialog").is_some());

    workspace.update_in(cx, |w, _, cx| {
        w.recent_projects
            .push(super::super::DesktopProjectLocation {
                name: "Research".into(),
                path: "/other/research".into(),
            });
        w.project_defaults
            .entry("/other/research".into())
            .or_default()
            .model = Some("gpt-6-luna".into());
        cx.notify();
    });
    click_debug_selector(cx, "reactive-New task");
    cx.simulate_input("Daily research");
    click_debug_selector(cx, "scheduled-task-prompt");
    cx.simulate_input("Summarize today's changes.");
    reveal_task_field(cx, "task-project");
    click_debug_selector(cx, "task-project");
    assert!(cx.debug_bounds("task-project-list").is_some());
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("task-project-list").is_none(),
        "Tab dismisses the project list"
    );
    assert!(cx.debug_bounds("scheduled-task-dialog").is_some());
    click_debug_selector(cx, "task-project");
    cx.simulate_input("research");
    cx.run_until_parked();
    assert!(cx
        .debug_bounds("task-project-option-/other/research")
        .is_some());
    assert!(cx.debug_bounds("task-project-option-/repo").is_none());
    super::keys::press(cx, "enter");
    reveal_task_field(cx, "task-schedule-days-0");
    for day in [
        "task-schedule-days-0",
        "task-schedule-days-1",
        "task-schedule-days-2",
        "task-schedule-days-3",
        "task-schedule-days-4",
    ] {
        click_debug_selector(cx, day);
    }
    reveal_task_field(cx, "schedule-task-enabled");
    click_debug_selector(cx, "schedule-task-enabled");
    click_debug_selector(cx, "reactive-Create task");
    panel.read_with(cx, |p, _| {
        let Some(ReactiveCommand::SaveScheduledTask { automation, enabled: false, .. }) = p.sent_for_test().last() else {
            panic!("expected the task to be saved");
        };
        assert_eq!(automation.agent.project_path, "/other/research");
        assert_eq!(automation.agent.model, "gpt-6-luna");
        assert_eq!(automation.agent.name, "Daily research");
        assert_eq!(automation.subscription.task_title.as_deref(), Some("Daily research"));
        assert!(matches!(&automation.source.kind, SourceKind::Calendar {weekdays, ..} if weekdays == &[5]));
    });
}

fn reveal_task_field(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    let control = rendered_bounds(cx, selector);
    if !scroll.contains(&control.center()) {
        cx.simulate_event(gpui::ScrollEvent {
            position: scroll.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(
                px(0.),
                scroll.center().y - control.center().y,
            )),
            ..Default::default()
        });
        cx.run_until_parked();
    }
}

fn open_task_timing(cx: &mut gpui::VisualTestContext) {
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    reveal_task_field(cx, "schedule-picker-toggle");
    click_debug_selector(cx, "schedule-picker-toggle");
    assert_rendered_bounds(cx, "schedule-datetime-popup");
}

#[gpui::test]
fn scheduled_time_picker_edits_the_first_run_in_its_saved_zone(cx: &mut gpui::TestAppContext) {
    use bruhs_models::reactive::{ReactiveChange, ReactiveCommand, SourceKind};
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Calendar {
            times: vec!["13:22".into(), "17:40".into()],
            weekdays: vec![1, 4],
            time_zone: "Europe/Paris".into(),
        },
    );
    cx.update(|_, _| crate::clock_format::set_for_test(false));
    cx.simulate_resize(gpui::size(px(820.), px(640.)));
    cx.run_until_parked();
    open_task_timing(cx);
    super::keys::press(cx, "down");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "schedule-datetime-popup");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    super::keys::press(cx, "enter");
    super::keys::press(cx, "down");
    super::keys::press(cx, "right");
    super::keys::press(cx, "down");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "schedule-period");
    super::keys::press(cx, "home");
    super::keys::press(cx, "enter");
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    super::keys::press(cx, "enter");
    assert_rendered_bounds(cx, "schedule-datetime-popup");
    click_debug_selector(cx, "schedule-picker-toggle");
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |panel, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = panel.sent_for_test().last()
        else {
            panic!("expected an edited task")
        };
        assert_eq!(
            automation.source.kind,
            SourceKind::Calendar {
                times: vec!["02:23".into(), "17:40".into()],
                weekdays: vec![1, 4],
                time_zone: "Europe/Paris".into(),
            }
        );
    });
}

#[gpui::test]
fn scheduled_inline_fields_preserve_invalid_parts_and_edit_the_saved_minute(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::{
        reactive::{ReactiveChange, ReactiveCommand, SourceKind},
        EpochMs,
    };
    let instant = |month, day, hour, minute| {
        EpochMs::new(
            bruhs_time::DateTime::new(2032, month, day, hour, minute, 0)
                .expect("a valid date")
                .in_local()
                .single()
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Once {
            due_at: instant(1, 31, 23, 59),
        },
    );
    cx.update(|_, _| crate::clock_format::set_for_test(false));
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    open_task_timing(cx);
    click_debug_selector(cx, "schedule-picker-toggle");
    click_debug_selector(cx, "schedule-segment-month");
    super::keys::press(cx, "up");
    click_debug_selector(cx, "reactive-Save task");
    assert_rendered_bounds(cx, "task-save-error");
    panel.read_with(cx, |p, _| assert!(p.sent_for_test().is_empty()));

    click_debug_selector(cx, "schedule-segment-day");
    super::keys::press(cx, "up");
    click_debug_selector(cx, "schedule-segment-hour");
    super::keys::press(cx, "up");
    super::keys::press(cx, "right");
    super::keys::press(cx, "up");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    super::keys::press(cx, "p");
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |p, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = p.sent_for_test().last()
        else {
            panic!("expected saved schedule")
        };
        assert_eq!(
            automation.source.kind,
            SourceKind::Once {
                due_at: instant(2, 1, 12, 0)
            }
        );
    });
}

#[gpui::test]
fn scheduled_inline_time_accepts_digits_and_preserves_typed_additional_times(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::reactive::{ReactiveChange, ReactiveCommand, SourceKind};
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Calendar {
            times: vec!["09:45".into()],
            weekdays: vec![3],
            time_zone: "Europe/Paris".into(),
        },
    );
    cx.update(|_, _| crate::clock_format::set_for_test(true));
    cx.simulate_resize(gpui::size(px(820.), px(640.)));
    cx.run_until_parked();
    open_task_timing(cx);
    click_debug_selector(cx, "schedule-picker-toggle");
    assert_no_rendered_bounds(cx, "schedule-segment-am/pm");
    click_debug_selector(cx, "schedule-segment-hour");
    for key in ["1", "7", "3", "2"] {
        super::keys::press(cx, key);
    }
    click_debug_selector(cx, "schedule-picker-toggle");
    click_debug_selector(cx, "schedule-entry-mode");
    assert_no_rendered_bounds(cx, "schedule-segmented-field");
    cx.simulate_keystrokes("end");
    cx.simulate_input(", 19:15");
    cx.run_until_parked();
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |p, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = p.sent_for_test().last()
        else {
            panic!("expected saved calendar")
        };
        assert_eq!(
            automation.source.kind,
            SourceKind::Calendar {
                times: vec!["17:32".into(), "19:15".into()],
                weekdays: vec![3],
                time_zone: "Europe/Paris".into()
            }
        );
    });
}

#[gpui::test]
fn scheduled_date_picker_steps_months_and_saves_the_local_instant(cx: &mut gpui::TestAppContext) {
    use bruhs_models::{
        reactive::{ReactiveChange, ReactiveCommand, SourceKind},
        EpochMs,
    };
    let instant = |month, day, hour, minute| {
        EpochMs::new(
            bruhs_time::DateTime::new(2032, month, day, hour, minute, 0)
                .expect("a valid date")
                .in_local()
                .single()
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    };
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Once {
            due_at: instant(1, 31, 12, 30),
        },
    );
    cx.update(|_, _| crate::clock_format::set_for_test(true));
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    open_task_timing(cx);
    assert_no_rendered_bounds(cx, "schedule-period");
    click_debug_selector(cx, "schedule-select-month");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "schedule-datetime-popup");
    assert_no_rendered_bounds(cx, "schedule-months");
    click_debug_selector(cx, "schedule-select-month");
    click_debug_selector(cx, "schedule-next-year");
    click_debug_selector(cx, "schedule-month-2");
    assert_rendered_bounds(cx, "desktop-date-picker-day-2033-02-28");
    click_debug_selector(cx, "schedule-select-month");
    click_debug_selector(cx, "schedule-previous-year");
    click_debug_selector(cx, "schedule-month-1");
    click_debug_selector(cx, "desktop-date-picker-next");
    click_debug_selector(cx, "desktop-date-picker-day-2032-02-29");
    super::keys::press(cx, "right");
    assert_rendered_bounds(cx, "desktop-date-picker-day-2032-03-01");
    let minutes = rendered_bounds(cx, "schedule-minutes");
    let choice = rendered_bounds(cx, "schedule-minutes-32");
    assert!(
        minutes.contains(&choice.center()),
        "minute option {choice:?} must be visible inside {minutes:?}"
    );
    click_debug_selector(cx, "schedule-minutes-32");
    super::keys::press(cx, "enter");
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |panel, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = panel.sent_for_test().last()
        else {
            panic!("expected an edited task")
        };
        assert_eq!(
            automation.source.kind,
            SourceKind::Once {
                due_at: instant(3, 1, 12, 32)
            }
        );
    });
}

#[gpui::test]
fn scheduled_date_picker_can_clear_and_choose_today(cx: &mut gpui::TestAppContext) {
    use bruhs_models::{
        reactive::{ReactiveChange, ReactiveCommand, SourceKind},
        EpochMs,
    };
    use bruhs_time::{Timestamp, Zoned};
    let instant = bruhs_time::DateTime::new(2032, 1, 12, 8, 11, 0)
        .expect("a valid date")
        .in_local()
        .single()
        .unwrap();
    let (_, cx, panel) = scheduled_task_workspace(
        cx,
        SourceKind::Once {
            due_at: EpochMs::new(instant.as_millis()).unwrap(),
        },
    );
    cx.simulate_resize(gpui::size(px(820.), px(640.)));
    cx.run_until_parked();
    open_task_timing(cx);
    click_debug_selector(cx, "schedule-clear-date");
    assert_no_rendered_bounds(cx, "schedule-datetime-popup");
    click_debug_selector(cx, "reactive-Save task");
    assert_rendered_bounds(cx, "task-save-error");
    panel.read_with(cx, |panel, _| assert!(panel.sent_for_test().is_empty()));
    click_debug_selector(cx, "schedule-picker-toggle");
    click_debug_selector(cx, "schedule-today");
    click_debug_selector(cx, "schedule-picker-toggle");
    cx.run_until_parked();
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |panel, _| {
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = panel.sent_for_test().last()
        else {
            panic!("expected a task for today")
        };
        let SourceKind::Once { due_at } = automation.source.kind else {
            panic!("expected a one-time schedule")
        };
        assert_eq!(
            Timestamp::from_millis(due_at.as_millis())
                .unwrap()
                .to_local()
                .date(),
            Zoned::now().date()
        );
    });
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn browser_profiles_keep_data_identities_across_settings_and_restart(
    cx: &mut gpui::TestAppContext,
) {
    use crate::views::browser_preferences::BrowserPreferences;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::Browser, cx);
        let prefs = cx.default_global::<BrowserPreferences>();
        let work = prefs.add_profile("Work").unwrap();
        assert!(prefs.add_profile(" work ").is_err());
        let personal = prefs.add_profile("Personal").unwrap();
        assert_ne!(work, personal);
        prefs.default_profile = Some(work);
        let state = workspace.snapshot(cx).browser_preferences.unwrap();
        let json = serde_json::to_vec(&state).unwrap();
        let mut loaded: BrowserPreferences = serde_json::from_slice(&json).unwrap();
        assert_eq!(loaded.page_settings().profile, Some(work));
        loaded.restore_defaults();
        assert_eq!(loaded.page_settings().profile, None);
        assert_eq!(loaded.profiles, state.profiles);
    });
}

#[gpui::test]
fn project_defaults_affect_only_new_threads_in_the_selected_folder(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let model = bruhs_models::agent::MODEL_CATALOG
            .iter()
            .find(|m| m.id != workspace.current_model)
            .unwrap()
            .id;
        let environment = workspace.current_model.clone();
        workspace.open_settings(&OpenSettings, window, cx);
        workspace.set_settings_section(super::super::SettingsSection::Projects, cx);
        workspace.select_settings_option(
            "settings-project-defaults-scope",
            "/test/one/api",
            window,
            cx,
        );
        workspace.select_settings_option(
            super::super::SETTINGS_MODEL_DROPDOWN_ID,
            model,
            window,
            cx,
        );
        workspace.select_settings_option(
            super::super::SETTINGS_ACCESS_MODE_DROPDOWN_ID,
            "plan",
            window,
            cx,
        );
        workspace.select_settings_option("settings-worktree-remote", "on", window, cx);
        workspace.select_settings_option("settings-worktree-submodules", "recursive", window, cx);
        workspace.new_thread_in_project("api".into(), "/test/one/api".into(), window, cx);
        let first = workspace.active_thread().unwrap();
        assert_eq!(first.chat.read(cx).model_id, environment);
        assert_eq!(first.chat.read(cx).permission_mode, PermissionMode::Plan);
        assert_eq!(
            first.chat.read(cx).worktree_prefs.submodules,
            bruhs_models::logic::run_place::WorktreeSubmodules::Recursive
        );
        assert!(first.chat.read(cx).worktree_prefs.start_from_remote);
        assert!(!workspace.worktree_prefs.start_from_remote);
        let snapshot = first.snapshot(cx);
        let restored = Workspace::create_thread_from_persisted(
            snapshot,
            &environment,
            PermissionMode::Default,
            window,
            cx,
        );
        assert_eq!(restored.chat.read(cx).permission_mode, PermissionMode::Plan);
        workspace.new_thread_in_project("api".into(), "/test/two/api".into(), window, cx);
        assert_eq!(
            workspace.active_thread().unwrap().chat.read(cx).model_id,
            environment
        );
        workspace.select_settings_option(
            super::super::SETTINGS_MODEL_DROPDOWN_ID,
            "inherit",
            window,
            cx,
        );
        workspace.select_settings_option(
            super::super::SETTINGS_ACCESS_MODE_DROPDOWN_ID,
            "inherit",
            window,
            cx,
        );
        workspace.select_settings_option("settings-worktree-remote", "inherit", window, cx);
        workspace.select_settings_option("settings-worktree-submodules", "inherit", window, cx);
        assert!(workspace.snapshot(cx).project_defaults.is_empty());
    });
}

#[gpui::test]
fn pull_links_use_the_native_review_then_follow_the_browser_preference(
    cx: &mut gpui::TestAppContext,
) {
    use crate::views::workspace::DesktopBranchPull;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let url = "https://github.com/example/repo/pull/42";
        workspace.branch_pull = Some(DesktopBranchPull {
            number: 42,
            title: "Example change".into(),
            url: url.into(),
            state: "open".into(),
        });
        workspace.open_web_link(&bruhs_ui::text::OpenWebLink(url.into()), window, cx);
        assert!(workspace.pull_panel_visible);
        assert_eq!(workspace.displayed_pull().unwrap().title, "Example change");
        if crate::views::preview_panel::WebViewHost::available() {
            workspace.change_browser_preference("settings-browser-link-target", "app", cx);
            let comment = format!("{url}#discussion_r123");
            workspace.open_web_link(&bruhs_ui::text::OpenWebLink(comment.clone()), window, cx);
            assert_eq!(
                workspace.preview_panel.read(cx).url(),
                Some(comment.as_str())
            );
            workspace.diff_panel.update(cx, |panel, cx| {
                let mut prefs = panel.prefs;
                prefs.open_pull_links_in_app = false;
                panel.set_preferences(prefs, cx)
            });
            workspace.open_web_link(&bruhs_ui::text::OpenWebLink(url.into()), window, cx);
            assert_eq!(workspace.preview_panel.read(cx).url(), Some(url));
        }
    });
}

#[gpui::test]
fn settlement_choices_apply_to_project_scope(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.settings_project_scope = "/one".into();
        workspace.select_settings_option("settings-inactive-settlement", "off", window, cx);
        assert_eq!(workspace.idle_settle_after_ms("/one"), None);
        assert!(workspace.idle_settle_after_ms("/two").is_some());
        workspace.select_settings_option("settings-inactive-settlement", "inherit", window, cx);
        assert_eq!(
            workspace.idle_settle_after_ms("/one"),
            workspace.idle_settle_after_ms("/two")
        );
    });
}

#[gpui::test]
fn scheduled_webhook_history_refreshes_and_returns_to_its_task(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let request = json!({"id":"issue","outcome":"filtered","filter_reason":"Filter 1 (body.status) did not match.","received_at":1700000000000_i64});
    let detail = json!({"summary":request,"headers":"x-source: tracker","query":"lane: inbox","body":"status=held","body_truncated":false,"signature_verified":true});
    let worker = std::thread::spawn(move || {
        for (path, body) in [
            ("/api/reactive/tasks/task/deliveries", json!([])),
            ("/api/reactive/tasks/task/deliveries", json!([request])),
            ("/api/reactive/tasks/task/deliveries/issue", detail),
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with(&format!("GET {path} ")), "{line}");
            loop {
                line.clear();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let body = body.to_string();
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    cx.executor().allow_parking();
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window,cx| {
        ws.reactive_automations.update(cx,|panel,cx| {
            panel.set_delivery_test_client(crate::server_client::ServerClient::new(&base,&base).unwrap());
            panel.show_snapshot_for_test(serde_json::from_value(json!({
                "events":[],"runs":[],"proposals":[],
                "agents":[{"id":"clerk","name":"Review issues","instructions":"Review issues","model":"codex","project_path":"/repo","enabled":true}],
                "sources":[{"id":"issues","name":"Issues","kind":{"type":"webhook"},"enabled":true}],
                "subscriptions":[
                    {"id":"task","agent_id":"clerk","source_id":"issues","instructions":"Review opened issues","enabled":true},
                    {"id":"triage","agent_id":"clerk","source_id":"issues","instructions":"Triage issues","enabled":true,"task_title":"Evening triage"}
                ]
            })).unwrap(),cx);
        });
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::SettingsSection::ScheduledTasks, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Deliveries");
    assert!(cx.debug_bounds("delivery-empty").is_some());
    assert!(cx.debug_bounds("scheduled-task-close").is_some());
    click_debug_selector(cx, "reactive-Refresh");
    click_debug_selector(cx, "delivery-row-issue");
    assert!(cx.debug_bounds("delivery-section-Body").is_some());
    assert!(cx.debug_bounds("delivery-signature-verified").is_some());
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    assert!(rendered_bounds(cx, "reactive-Back").top() >= scroll.bottom());
    click_debug_selector(cx, "reactive-Back");
    assert!(cx.debug_bounds("delivery-row-issue").is_some());
    click_debug_selector(cx, "reactive-Done");
    assert!(cx.debug_bounds("scheduled-task-dialog").is_none());
    assert!(cx.debug_bounds("desktop-settings-dialog").is_some());
    super::keys::press(cx, "enter");
    assert!(cx.debug_bounds("scheduled-task-actions-menu").is_some());
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("scheduled-task-actions-menu").is_none());
    assert!(cx.debug_bounds("desktop-settings-dialog").is_some());
    click_debug_selector(cx, "task-actions-triage");
    click_debug_selector(cx, "reactive-Edit");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("  Afternoon triage  ");
    click_debug_selector(cx, "reactive-Save task");
    workspace.read_with(cx, |ws, cx| {
        let panel = ws.reactive_automations.read(cx);
        use bruhs_models::reactive::{ReactiveChange, ReactiveCommand};
        let Some(ReactiveCommand::Apply {
            change: ReactiveChange::SaveAutomation { automation },
        }) = panel.sent_for_test().last()
        else {
            panic!("expected the shared task edit to save");
        };
        assert_eq!(automation.subscription.id, "triage");
        assert_eq!(
            automation.subscription.task_title.as_deref(),
            Some("Afternoon triage")
        );
        assert_eq!(automation.subscription.instructions, "Triage issues");
        assert_eq!(automation.agent.name, "Review issues");
    });
    worker.join().unwrap();
}

#[gpui::test]
fn thread_details_editor_picker_only_offers_installed_apps(cx: &mut gpui::TestAppContext) {
    use bruhs_models::logic::editor::{editor_by_id, EditorDefinition, EditorFamily, LaunchStyle};

    // A selection exercises the launch path without opening a real app on the test host.
    static TEST_EDITOR: EditorDefinition = EditorDefinition {
        id: "test-editor",
        label: "Test Editor",
        commands: &[],
        base_args: &[],
        launch_style: LaunchStyle::DirectPath,
        mac_app: None,
        family: EditorFamily::Other,
    };

    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(820.), px(720.)));
    workspace.update_in(cx, |ws, _, cx| ws.select_thread_by_id(&code, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    let set_installed = |cx: &mut gpui::VisualTestContext, editors| {
        workspace.update_in(cx, |ws, _, cx| {
            ws.details.installed_editors = editors;
            cx.notify();
        });
        cx.run_until_parked();
    };

    set_installed(cx, vec![]);
    assert_rendered_bounds(cx, "thread-details-card");
    assert_no_rendered_bounds(cx, "detail-open-editor");
    assert_no_rendered_bounds(cx, "detail-editor-picker");

    let zed = editor_by_id("zed").unwrap();
    set_installed(cx, vec![zed]);
    assert_rendered_bounds(cx, "detail-open-editor");
    assert_no_rendered_bounds(cx, "detail-editor-picker");
    assert_hover_corners(cx, "detail-open-editor", 8., 8.);

    set_installed(cx, vec![editor_by_id("cursor").unwrap(), zed, &TEST_EDITOR]);
    workspace.update_in(cx, |ws, window, cx| {
        ws.editor_id = None;
        ws.open_project_in_editor_action(&super::super::OpenProjectInEditor, window, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "open-with-zed");
    assert_no_rendered_bounds(cx, "open-with-vscode");
    click_debug_selector(cx, "desktop-modal-close");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| assert!(ws.snapshot(cx).editor_id.is_none()));
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    set_installed(cx, vec![editor_by_id("cursor").unwrap(), zed, &TEST_EDITOR]);
    let primary = rendered_bounds(cx, "detail-open-editor");
    let picker = rendered_bounds(cx, "detail-editor-picker");
    assert!(primary.right() <= picker.left() + px(1.));
    for (selector, left, right) in [
        ("detail-open-editor", px(8.), px(0.)),
        ("detail-editor-picker", px(0.), px(8.)),
    ] {
        assert_hover_radii(
            cx,
            selector,
            gpui::Corners {
                top_left: left,
                bottom_left: left,
                top_right: right,
                bottom_right: right,
            },
        );
    }
    click_debug_selector(cx, "detail-editor-picker");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "detail-editor-picker-option-cursor");
    assert_rendered_bounds(cx, "detail-editor-picker-option-zed");
    assert_no_rendered_bounds(cx, "detail-editor-picker-option-vscode");
    press_key(cx, "end");
    press_key(cx, "escape");
    assert_no_rendered_bounds(cx, "detail-editor-picker-list");
    assert_rendered_bounds(cx, "thread-details-card");
    click_debug_selector(cx, "detail-editor-picker");
    cx.run_until_parked();
    click_debug_selector(cx, "detail-editor-picker-option-test-editor");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-card");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.snapshot(cx).editor_id.as_deref(), Some(TEST_EDITOR.id));
        assert_eq!(
            ws.snapshot(cx).thread_folder_opener.as_deref(),
            Some(TEST_EDITOR.id)
        );
    });
}

#[gpui::test]
fn thread_details_card_shows_aligned_rows_and_opens_linked_side_chats(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(820.), px(720.)));
    cx.run_until_parked();
    workspace.update_in(cx, |w, _, cx| w.select_thread_by_id(&code, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "thread-details-card");
    assert_no_rendered_bounds(cx, "detail-configure");
    let checkout = rendered_bounds(cx, "detail-environment");
    let add_script = rendered_bounds(cx, "detail-add-script");
    let add_chat = rendered_bounds(cx, "detail-new-side-chat");
    let activity = rendered_bounds(cx, "detail-activity");
    assert!(checkout.top() < add_script.top());
    assert!(add_script.top() < add_chat.top());
    assert!(add_chat.top() < activity.top());
    assert_no_rendered_bounds(cx, "Side chats");
    assert_no_rendered_bounds(cx, "measure-thread-usage");
    workspace.update_in(cx, |w, _, cx| {
        w.active_thread().unwrap().chat.update(cx, |chat, _| {
            chat.import_context = Some("Frozen project context".to_owned())
        });
    });
    click_debug_selector(cx, "detail-new-side-chat");
    cx.run_until_parked();
    let child = workspace.update_in(cx, |w, _, cx| {
        let id = w.active_thread_id.clone().unwrap();
        assert_ne!(id, code);
        let restored: PersistedWorkspaceState =
            serde_json::from_value(serde_json::to_value(w.snapshot(cx)).unwrap()).unwrap();
        assert_eq!(restored.thread_origins[&id].parent(), code);
        let child = restored
            .threads
            .iter()
            .find(|thread| thread.id == id)
            .unwrap();
        assert_eq!(
            child.import_context.as_deref(),
            Some("Frozen project context")
        );
        assert!(child.session_id.is_none());
        id
    });
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    click_debug_selector(cx, "detail-parent");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "Side chats");
    workspace.update_in(cx, |w, _, cx| {
        assert_eq!(w.active_thread_id.as_ref(), Some(&code));
        w.delete_thread_by_id(&code, cx);
        assert!(w.threads.iter().any(|thread| thread.id == child));
        assert!(!w.snapshot(cx).thread_origins.contains_key(&child));
    });
}

#[gpui::test]
fn agenda_peel_matches_desktop_all_day_event_and_reopens_notes(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    cx.run_until_parked();
    let state = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    click_debug_selector(cx, "desktop-sidebar-apps-trigger");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-sidebar-nav-agenda");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-calendar-page");
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.node("calendar-month").is_some());
    for (key, selector) in [
        ("agenda-calendar", "desktop-sidebar-primary-tab"),
        ("agenda-meetings", "desktop-sidebar-secondary-tab"),
        ("agenda-new", "desktop-calendar-new-event"),
    ] {
        let base = rendered_bounds(cx, selector);
        let view = ui.node(key).unwrap().bounds;
        let dx = (view.x + view.width * 0.5 - f64::from(f32::from(base.center().x))).abs();
        let dy = (view.y + view.height * 0.5 - f64::from(f32::from(base.center().y))).abs();
        assert!(dx <= 5. && dy <= 3., "{key} {base:?} vs {view:?}");
    }
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(ws.active_view, AppView::Calendar);
        ws.open_event_create(Some(dt(2028, 2, 29, 9, 15)), window, cx);
        ws.event_create_title_input
            .update(cx, |i, cx| i.set_value("Leap day 🍊", window, cx));
        ws.event_create_notes_input
            .update(cx, |i, cx| i.set_value("Plan", window, cx));
        cx.notify();
    });
    cx.run_until_parked();
    for selector in [
        "desktop-event-create-all-day",
        "desktop-event-color-select",
        "desktop-event-color-option-pandan",
        "desktop-event-create-submit",
    ] {
        click_debug_selector(cx, selector);
        cx.run_until_parked();
    }
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let event = reference
        .calendar_events
        .iter()
        .find(|a| a.title == "Leap day 🍊")
        .unwrap();
    assert!(event.all_day);
    assert_eq!(event.color.as_deref(), Some("pandan"));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Leap day 🍊".into())));
    assert!(ui.input("agenda-body", Input::Edit("Plan".into())));
    assert!(ui.input("event-start", Input::Edit("2028-02-29T09:15".into())));
    for key in ["event-all-day", "pandan", "agenda-save", "calendar-day"] {
        assert!(ui.input(key, Input::Activate), "{key}");
    }
    click_debug_selector(cx, "desktop-calendar-scheduling");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-scheduling-scroll");
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.node("calendar-unscheduled").is_none());
    click_debug_selector(cx, "desktop-sidebar-secondary-tab");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| assert_eq!(ws.active_view, AppView::Meetings));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Roadmap".into())));
    assert!(ui.input("agenda-body", Input::Edit("🍊\nRetain me".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    drop(ui);
    let saved = super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert!(saved.calendar_rail_hidden);
    assert_eq!(saved.meeting_notes.len(), state.meeting_notes.len() + 1);
    assert_eq!(saved.meeting_notes[0].title, "Roadmap");
    assert_eq!(saved.meeting_notes[0].body, "🍊\nRetain me");
    assert_eq!(saved.calendar_events.len(), state.calendar_events.len() + 1);
    let mut actual = saved
        .calendar_events
        .into_iter()
        .find(|a| a.title == event.title)
        .unwrap();
    assert!(!actual.id.is_empty());
    actual.id.clone_from(&event.id);
    assert_eq!(
        serde_json::to_value(actual).unwrap(),
        serde_json::to_value(event).unwrap()
    );
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn sidebar_footer_peel_navigation_and_copy_round_trip(cx: &mut gpui::TestAppContext) {
    use crate::views::chat::ChatWidth;
    use peel::{Input, Session};

    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    cx.run_until_parked();
    let state = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("desktop.json");
    let copy = dir.path().join("peel.json");
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    for (key, selector) in [
        ("apps", "desktop-sidebar-apps-trigger"),
        ("usage", "desktop-sidebar-nav-usage"),
        ("settings", "desktop-sidebar-nav-settings"),
    ] {
        let base = rendered_bounds(cx, selector);
        let view = ui.node(key).unwrap().bounds;
        for (a, b) in [
            (view.x, base.left()),
            (view.y, base.top()),
            (view.width, base.size.width),
            (view.height, base.size.height),
        ] {
            assert!(
                (a - f64::from(f32::from(b))).abs() <= 1.,
                "{key} {base:?} vs {view:?}"
            );
        }
    }
    for (id, selector, app) in [
        (1, "desktop-sidebar-nav-tasks", AppView::Tasks),
        (0, "desktop-sidebar-nav-chat", AppView::Chat),
    ] {
        click_debug_selector(cx, "desktop-sidebar-apps-trigger");
        cx.run_until_parked();
        click_debug_selector(cx, selector);
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| assert_eq!(ws.active_view, app));
        assert_rendered_bounds(cx, "desktop-workspace-sidebar");
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(id)));
        assert!(ui.node("apps").is_some());
        assert_eq!(ui.node("draft").is_some(), id == 0);
        if id == 1 {
            click_debug_selector(cx, "desktop-project-new");
            cx.run_until_parked();
            assert!(ui.input("task-new-project", Input::Activate));
            click_debug_selector(cx, "desktop-task-open-create");
            cx.run_until_parked();
            workspace.update_in(cx, |ws, window, cx| {
                assert!(ws.task_create_project_id.is_some());
                assert_eq!(ws.task_create_project_id, ws.selected_project_id);
                ws.task_create_title_input
                    .update(cx, |field, cx| field.set_value("Check copy 🍊", window, cx));
                cx.notify();
            });
            cx.run_until_parked();
            click_debug_selector(cx, "desktop-task-create-submit");
            cx.run_until_parked();
            assert!(ui.input("task-new", Input::Activate));
            assert!(ui.input("task-title", Input::Edit("Check copy 🍊".into())));
            assert!(ui.input("task-create", Input::Activate));
            assert!(ui.input(
                "task-list",
                Input::Check(u64::try_from(state.work_items.len()).unwrap(), true)
            ));
            click_debug_selector(cx, "desktop-task-view-board");
            cx.run_until_parked();
            assert_rendered_bounds(cx, "desktop-task-board");
            assert!(ui.input("task-mode-board", Input::Activate));
            assert!(ui.node("task-list").is_none());
            let peel::Control::List { rows, .. } = &ui.node("board-done").unwrap().control else {
                panic!("expected Done column")
            };
            assert!(rows
                .items()
                .iter()
                .any(|item| item.label.as_ref() == "Check copy 🍊"));
        }
    }
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("width-wide", Input::Activate));
    drop(ui);
    let saved = super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert_eq!(saved.chat_width, Some(ChatWidth::Wide));
    assert_eq!(
        saved.task_view_mode,
        Some(bruhs_models::TaskViewMode::Board)
    );
    assert_eq!(saved.work_items.len(), state.work_items.len() + 1);
    let item = saved.work_items.last().unwrap();
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    assert_eq!(saved.projects.len(), state.projects.len() + 1);
    let project = saved.projects.last().unwrap();
    let baseline = reference.projects.last().unwrap();
    assert_eq!(project.name, baseline.name);
    assert_eq!(saved.selected_project_id.as_ref(), Some(&project.id));
    assert_eq!(item.project_id.as_ref(), Some(&project.id));
    let expected = reference.work_items.last().unwrap();
    assert_eq!(expected.project_id.as_ref(), Some(&baseline.id));
    assert_eq!(item.title, expected.title);
    assert_eq!(item.priority, expected.priority);
    assert_eq!(item.title, "Check copy 🍊");
    assert_eq!(item.status, DesktopWorkItemStatus::Done);
    assert_eq!(std::fs::read(&source).unwrap(), original);
}

#[gpui::test]
fn inline_details_peel_matches_shipping_widths_and_restores_the_saved_choice(
    cx: &mut gpui::TestAppContext,
) {
    use crate::views::chat::ChatWidth;
    use peel::{Input, Session};

    let (workspace, cx, general, code) = thread_menu_workspace(cx);
    for (preset, threshold) in [
        (ChatWidth::Comfortable, Some(1608.)),
        (ChatWidth::Wide, Some(2024.)),
        (ChatWidth::Full, None),
    ] {
        let state = workspace.update_in(cx, |ws, _, cx| {
            ws.select_thread_by_id(&general, cx);
            ws.details.hidden_inline.clear();
            ws.chat_width = preset;
            ws.stamp_run_prefs_on_threads(cx);
            ws.snapshot(cx)
        });
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("desktop.json");
        let copy = dir.path().join("peel.json");
        super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
        let original = std::fs::read(&source).unwrap();
        let mut ui = Session::new(
            bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
            1280.,
            900.,
        );
        let width = threshold.unwrap_or(2240.);
        for w in [1280., width - 1., width, width + 100.] {
            cx.simulate_resize(gpui::size(px(w), px(900.)));
            cx.run_until_parked();
            ui.resize(f64::from(w), 900.);
            let reference = cx.debug_bounds("thread-details-card");
            let panel = ui.backgrounds().iter().find(|b| b.bounds.width == 280.);
            assert_eq!(
                reference.is_some(),
                threshold.is_some_and(|t| w >= t),
                "desktop {preset:?} width {w}"
            );
            assert_eq!(
                panel.is_some(),
                reference.is_some(),
                "Peel {preset:?} width {w}"
            );
            if let (Some(panel), Some(reference)) = (panel, reference) {
                assert_eq!(panel.bounds.x, f64::from(f32::from(reference.left())));
                assert_eq!(panel.bounds.y, f64::from(f32::from(reference.top())));
                assert_eq!(
                    panel.bounds.width,
                    f64::from(f32::from(reference.size.width))
                );
                assert_eq!(
                    panel.bounds.height + 41.,
                    f64::from(f32::from(reference.size.height))
                );
            }
        }
        if threshold.is_some() {
            let before = ui.node("draft").unwrap().bounds;
            let desktop = rendered_bounds(cx, "desktop-composer");
            click_debug_selector(cx, "desktop-thread-details-toggle");
            cx.run_until_parked();
            assert!(ui.input("details-toggle", Input::Activate));
            assert_no_rendered_bounds(cx, "thread-details-card");
            assert!(ui.node("detail-new-side-chat").is_none());
            assert_eq!(ui.node("draft").unwrap().bounds, before);
            assert_eq!(rendered_bounds(cx, "desktop-composer"), desktop);
            workspace.update_in(cx, |ws, _, cx| ws.select_thread_by_id(&code, cx));
            cx.run_until_parked();
            assert!(ui.input("threads", Input::Open(1)));
            assert_rendered_bounds(cx, "thread-details-card");
            assert!(ui.node("detail-new-side-chat").is_some());
            drop(ui);
            let saved = super::super::load_desktop_state_from_path(&copy)
                .unwrap()
                .unwrap();
            let expected = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
            assert_eq!(
                saved.hidden_inline_thread_details,
                expected.hidden_inline_thread_details
            );
            assert!(saved.hidden_inline_thread_details.contains(&general));
            assert_eq!(std::fs::read(&source).unwrap(), original);
        }
    }
}

#[gpui::test]
fn thread_details_preserves_each_threads_inline_choice_on_resize(cx: &mut gpui::TestAppContext) {
    use gpui::{size, MouseButton, MouseDownEvent};
    let (workspace, cx, general, code) = thread_menu_workspace(cx);
    cx.simulate_resize(size(px(1720.), px(920.)));
    cx.run_until_parked();
    let card = rendered_bounds(cx, "thread-details-card");
    let header = rendered_bounds(cx, "desktop-workspace-navigation");
    let composer = rendered_bounds(cx, "desktop-composer");
    assert!(
        card.top() >= header.bottom() && card.right() <= header.right() + px(1.),
        "card {card:?} should sit beneath the right-aligned header {header:?}"
    );
    assert!(card.left() > composer.right());
    cx.simulate_event(MouseDownEvent {
        position: card.center(),
        button: MouseButton::Right,
        modifiers: Default::default(),
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-menu");
    assert_rendered_bounds(cx, "thread-details-card");
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-card");
    assert_eq!(rendered_bounds(cx, "desktop-composer"), composer);
    workspace.update_in(cx, |w, _, cx| {
        assert!(w
            .snapshot(cx)
            .hidden_inline_thread_details
            .contains(&general));
        w.select_thread_by_id(&code, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "thread-details-card");
    cx.simulate_resize(size(px(820.), px(640.)));
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-card");
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "thread-details-card");
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "thread-details-card");
}

#[gpui::test]
fn thread_details_popover_preserves_chat_layout_at_each_chat_width(cx: &mut gpui::TestAppContext) {
    use crate::views::chat::{ChatWidth, Message};

    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |w, _, cx| {
        w.active_thread().unwrap().chat.update(cx, |chat, cx| {
            chat.messages = vec![Message::user("Check the chat layout")];
            cx.notify();
        });
    });
    let chat_bounds = |cx: &mut gpui::VisualTestContext| {
        [
            "desktop-chat-transcript",
            "desktop-user-message-0",
            "desktop-composer",
        ]
        .map(|selector| rendered_bounds(cx, selector))
    };
    for (width, chat_width) in [
        (1280., ChatWidth::Comfortable),
        (1720., ChatWidth::Wide),
        (2120., ChatWidth::Full),
    ] {
        workspace.update_in(cx, |w, _, cx| {
            w.chat_width = chat_width;
            w.stamp_run_prefs_on_threads(cx);
        });
        cx.simulate_resize(gpui::size(px(width), px(850.)));
        cx.run_until_parked();
        assert_no_rendered_bounds(cx, "thread-details-card");
        let before = chat_bounds(cx);
        click_debug_selector(cx, "desktop-thread-details-toggle");
        assert_rendered_bounds(cx, "thread-details-card");
        assert_eq!(chat_bounds(cx), before, "{chat_width:?}");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_no_rendered_bounds(cx, "thread-details-card");
        assert_eq!(chat_bounds(cx), before, "{chat_width:?}");
    }
}

#[gpui::test]
fn thread_details_measures_the_selected_checkout(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, general, code) = thread_menu_workspace(cx);
    let folder = bruhs_os::temp::tempdir().unwrap();
    std::fs::write(folder.path().join("fixture"), [1; 4096]).unwrap();
    cx.simulate_resize(gpui::size(px(820.), px(720.)));
    workspace.update_in(cx, |w, _, cx| {
        w.select_thread_by_id(&code, cx);
        w.active_thread().unwrap().chat.update(cx, |chat, _| {
            chat.worktree_path = Some(folder.path().to_string_lossy().into_owned());
        });
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-details-toggle");
    cx.run_until_parked();
    click_debug_selector(cx, "detail-activity");
    cx.run_until_parked();
    click_debug_selector(cx, "measure-thread-usage");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "detail-resource-sample");
    workspace.update_in(cx, |w, _, cx| {
        let (id, _, result) = w.details.last_measurement().unwrap();
        assert_eq!(id, &code);
        assert!(result.contains("No active local CLI") && result.contains("Checkout size:"));
        w.select_thread_by_id(&general, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "detail-resource-sample");
}

#[test]
fn thread_details_defaults_and_explicit_effort_preferences_load_from_older_files() {
    use super::super::appearance::DeviceAppearance;
    let old: DeviceAppearance =
        serde_json::from_value(serde_json::json!({"effort_label":false})).unwrap();
    assert!(!old.effort_label);
    let details = serde_json::to_value(old.thread_details).unwrap();
    assert_eq!(details.as_object().unwrap().len(), 13);
    assert_eq!(details["resources"], true);
    assert_eq!(
        details
            .as_object()
            .unwrap()
            .values()
            .filter(|value| value.as_bool() == Some(true))
            .count(),
        11
    );
    assert_eq!(details["usage"], false);
    assert_eq!(details["context"], false);
    assert!(DeviceAppearance::default().effort_label);
}

#[gpui::test]
fn settings_worktree_folder_opens_from_the_path_and_copies_separately(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let path = "/tmp/long parent folder/example/worktrees";
    workspace.update_in(cx, |ws, w, cx| {
        ws.threads.truncate(1);
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_section = super::super::SettingsSection::Worktrees;
        ws.worktree_location = Some(path.into());
        cx.notify();
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "settings-project-defaults-scope");
    let picker = rendered_bounds(cx, "settings-browse-worktree-location");
    let copy = rendered_bounds(cx, "settings-copy-worktree-location");
    assert!(picker.size.width > px(180.) && picker.right() <= copy.left());
    click_debug_selector(cx, "settings-copy-worktree-location");
    cx.run_until_parked();
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some(path));
    assert!(!cx.did_prompt_for_paths());
    click_debug_selector(cx, "settings-browse-worktree-location");
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        None
    });
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert!(!ws.location_busy);
        assert_eq!(
            ws.worktree_location.as_deref(),
            Some(std::path::Path::new(path))
        );
    });
}

#[gpui::test]
fn settings_environments_search_opens_ssh_setup_and_cancel_keeps_saved_preferences(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(960.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.environment_sharing.load_balancing_enabled = true;
        ws.environment_sharing.pull_request_sharing = true;
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("add remote environment", w, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(ws.settings_section, SettingsSection::Environments);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "settings-toggle-load-balancing");
    assert_no_rendered_bounds(cx, "settings-toggle-pr-sharing");
    assert_rendered_bounds(cx, "settings-toggle-share-favorites");
    click_debug_selector(cx, "environment-add");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-environment-editor");
    assert_no_rendered_bounds(cx, "environment-add");
    click_debug_selector(cx, "environment-cancel");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "environment-add");
    assert_no_rendered_bounds(cx, "settings-environment-editor");
    workspace.read_with(cx, |ws, cx| {
        let prefs = ws.snapshot(cx).environment_sharing;
        assert!(prefs.load_balancing_enabled && prefs.pull_request_sharing);
    });
    click_debug_selector(cx, "environment-sharing");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.settings_section, SettingsSection::Access)
    });
}

#[gpui::test]
fn worktree_cleanup_inherits_project_rules_and_reveals_advanced_search_results(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::coordination::worktree::KeepWhen;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.cleanup_deleted_worktrees = true;
        ws.cleanup_keep_when = KeepWhen::AnyLocalFiles;
        ws.open_settings(&OpenSettings, window, cx);
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", window, cx);
        ws.set_settings_section(super::super::SettingsSection::Worktrees, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "settings-cleanup-deleted");
    click_debug_selector(cx, "settings-worktree-cleanup-mode");
    click_debug_selector(cx, "settings-worktree-cleanup-mode-option-custom");
    assert_rendered_bounds(cx, "settings-cleanup-deleted");
    assert_no_rendered_bounds(cx, "settings-worktree-keep-when");
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(
            ws.cleanup_rules("/tmp/alpha"),
            (true, KeepWhen::AnyLocalFiles)
        );
        ws.settings_search
            .update(cx, |field, cx| field.set_value("ignored .env", window, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-worktree-keep-when");
    click_debug_selector(cx, "settings-worktree-keep-when-option-tracked-changes");
    workspace.update_in(cx, |ws, window, cx| {
        let state: PersistedWorkspaceState =
            serde_json::from_value(serde_json::to_value(ws.snapshot(cx)).unwrap()).unwrap();
        assert_eq!(state.cleanup_keep_when, KeepWhen::AnyLocalFiles);
        assert_eq!(
            state.project_defaults["/tmp/alpha"].cleanup_keep_when,
            Some(KeepWhen::TrackedChanges)
        );
        assert_eq!(
            ws.cleanup_rules("/tmp/alpha"),
            (true, KeepWhen::TrackedChanges)
        );
        ws.select_settings_option("settings-worktree-cleanup-mode", "off", window, cx);
        assert!(!ws.cleanup_rules("/tmp/alpha").0);
        ws.select_settings_option("settings-worktree-cleanup-mode", "inherit", window, cx);
        assert_eq!(
            ws.cleanup_rules("/tmp/alpha"),
            (true, KeepWhen::AnyLocalFiles)
        );
        assert!(!ws.project_defaults.contains_key("/tmp/alpha"));
        // An older version saved only a per-project boolean. Turning the
        // deletion trigger off must leave the project in custom mode.
        ws.project_defaults.insert(
            "/tmp/alpha".into(),
            serde_json::from_value(serde_json::json!({"cleanup_deleted_worktrees": true})).unwrap(),
        );
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("thread deletion", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-cleanup-deleted");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(
            ws.project_defaults["/tmp/alpha"].cleanup_mode,
            Some(super::super::worktree_storage::CleanupMode::Custom)
        );
        assert_eq!(
            ws.cleanup_rules("/tmp/alpha"),
            (false, KeepWhen::AnyLocalFiles)
        );
        assert!(ws.cleanup_deleted_worktrees);
    });
    assert_rendered_bounds(cx, "worktree-cleanup-advanced");
}

#[gpui::test]
fn branch_naming_edits_follow_project_scope_and_reset_to_the_inherited_field(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::logic::run_place::branch_naming::{Mode, Naming};
    let (workspace, cx, _, code) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1100.), px(820.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", window, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("git worktree prefix", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-branch-naming");
    click_debug_selector(cx, "settings-branch-naming-option-custom");
    assert_rendered_bounds(cx, "branch-instructions-editor");
    workspace.update_in(cx, |ws, w, cx| {
        ws.branch_instructions_input
            .update(cx, |field, cx| field.focus(w, cx))
    });
    cx.simulate_input("  Keep the issue ID.");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("Use team/.  ");
    workspace.update_in(cx, |ws, win, cx| {
        assert_eq!(ws.effective_branch_naming("/tmp/alpha").instructions, "");
        ws.select_settings_option("settings-project-defaults-scope", "", win, cx);
        let project = ws.effective_branch_naming("/tmp/alpha");
        assert_eq!(project.mode, Mode::Custom);
        assert_eq!(project.instructions, "Keep the issue ID.\nUse team/.");
        assert_eq!(ws.branch_naming, Naming::default());
        assert_eq!(
            ws.threads
                .iter()
                .find(|t| t.id == code)
                .unwrap()
                .chat
                .read(cx)
                .branch_naming,
            project
        );
        let restored: PersistedWorkspaceState =
            serde_json::from_value(serde_json::to_value(ws.snapshot(cx)).unwrap()).unwrap();
        assert_eq!(
            restored.project_defaults["/tmp/alpha"].branch_mode,
            Some(Mode::Custom)
        );
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", win, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("rules for branch names", win, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, win, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "reset-branch-instructions");
    click_debug_selector(cx, "reset-branch-naming");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.effective_branch_naming("/tmp/alpha"), Naming::default());
        assert!(!ws.project_defaults.contains_key("/tmp/alpha"));
    });
}

#[gpui::test]
fn source_writer_search_reveals_the_model_and_keeps_the_controls_together(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::delivery::{
        DeliveryOverrides, DeliveryPreferences, MergeMethod, WriterModel, WritingStyle,
    };
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(820.), px(790.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_section = super::super::SettingsSection::SourceControl;
        let model = WriterModel::Separate {
            options: Default::default(),
            model: "claude-haiku-4-5".into(),
        };
        ws.delivery_preferences.catalog = WriterCatalog::saved_model_metadata();
        ws.set_delivery_preferences_for_test(DeliveryPreferences {
            review_guides_enabled: false,
            review_guide_model: Default::default(),
            review_guide_instructions: String::new(),
            merge_method: MergeMethod::Squash,
            follow_templates: true,
            remove_agent_credits: false,
            writer_model: model.clone(),
            writing_style: WritingStyle::Custom,
            writer_instructions: "Keep issue IDs.".into(),
            overrides: DeliveryOverrides {
                writer_model: Some(model),
                ..Default::default()
            },
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "writer-instructions-editor");
    assert_no_rendered_bounds(cx, "settings-writer-model");
    workspace.update_in(cx, |ws, w, cx| {
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("commit message model", w, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    });
    cx.run_until_parked();
    let picker = rendered_bounds(cx, "settings-writer-model");
    let toggle = rendered_bounds(cx, "settings-writer-model-switch");
    assert!(picker.right() <= toggle.left());
    assert!(picker.top() < toggle.bottom() && toggle.top() < picker.bottom());
    click_debug_selector(cx, "settings-writer-options");
    assert_rendered_bounds(cx, "settings-writer-options-option-thinking=on-check");
    assert_rendered_bounds(cx, "settings-writer-options-option-thinking=off");
    assert_no_rendered_bounds(cx, "settings-writer-options-option-effort=low");
    cx.simulate_keystrokes("escape");
    click_debug_selector(cx, "settings-writer-model");
    assert_rendered_bounds(cx, "settings-writer-model-option-claude-haiku-4-5");
    assert_rendered_bounds(cx, "settings-writer-model-option-gpt-6-luna");
}

#[gpui::test]
fn review_guide_preferences_reveal_the_agent_and_its_instructions(cx: &mut gpui::TestAppContext) {
    use bruhs_models::delivery::{DeliveryPreferences, GuideModel};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(820.), px(790.)));
    let prefs: DeliveryPreferences = serde_json::from_value(serde_json::json!({
        "merge_method":"squash","follow_templates":true,"overrides":{}
    }))
    .unwrap();
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_section = super::super::SettingsSection::SourceControl;
        ws.delivery_preferences.catalog = WriterCatalog::saved_model_metadata();
        ws.set_delivery_preferences_for_test(prefs.clone());
        cx.notify();
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "review-guide-instructions-editor");
    workspace.update_in(cx, |ws, w, cx| {
        ws.settings_search
            .update(cx, |input, cx| input.set_value("review checklist", w, cx));
        ws.refresh_settings_search(cx);
        assert!(!ws.settings_search_results.is_empty());
        ws.open_settings_hit(0, w, cx);
        assert!(ws.settings_search_anchor.is_some());
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "review-guide-instructions-editor");
    workspace.update_in(cx, |ws, _, cx| {
        ws.set_delivery_preferences_for_test(DeliveryPreferences {
            review_guides_enabled: true,
            review_guide_instructions: "Explain interfaces first.".into(),
            review_guide_model: GuideModel::Separate {
                options: Default::default(),
                model: "claude-haiku-4-5".into(),
            },
            ..prefs
        });
        cx.notify();
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, cx| {
        ws.settings_search
            .update(cx, |input, cx| input.set_value("Review guide model", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-guide-model-switch");
    click_debug_selector(cx, "settings-guide-options");
    assert_rendered_bounds(cx, "settings-guide-options-option-thinking=on-check");
    cx.simulate_keystrokes("escape");
    click_debug_selector(cx, "settings-guide-model");
    assert_rendered_bounds(cx, "settings-guide-model-option-claude-haiku-4-5");
    assert_rendered_bounds(cx, "settings-guide-model-option-gpt-6-luna");
}

#[gpui::test]
fn forking_a_reply_freezes_its_history_and_uses_project_title_settings(
    cx: &mut gpui::TestAppContext,
) {
    use crate::views::chat::{ChatViewEvent, Message, TurnState};
    let (workspace, cx, _, parent_id) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    let reply = |text: &str| {
        let mut message = Message::assistant_streaming(1, None);
        message.state = TurnState::Finished;
        message.content = text.to_owned().into();
        message
    };
    workspace.update_in(cx, |ws, _, cx| {
        ws.select_thread_by_id(&parent_id, cx);
        ws.settings_project_scope = "/tmp/alpha".into();
        ws.choose_title_model("local", cx);
        let chat = ws.active_thread().unwrap().chat.clone();
        chat.update(cx, |view, cx| {
            let mut assistant = reply("Use hourly weather tiles.");
            assistant.thinking = "Private scratchpad".into();
            view.messages = vec![
                Message::user("Render rainfall"),
                assistant,
                Message::user("Later conversation"),
            ];
            view.session_id = Some("parent-only".into());
            cx.notify();
        });
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-fork-from-reply-1");
    cx.run_until_parked();
    let child_id = workspace.update_in(cx, |ws, _, cx| {
        let child = ws.active_thread().unwrap();
        assert_ne!(child.id, parent_id);
        let view = child.chat.read(cx);
        assert!(view.session_id.is_none());
        assert_eq!(view.thread_title, "Alpha session fork");
        assert_eq!(view.text_generation_model, "local");
        let source = view.fork.as_ref().unwrap().title_source(None);
        assert_eq!(
            source.history,
            "USER:\nRender rainfall\n\nASSISTANT:\nUse hourly weather tiles."
        );
        let saved: PersistedThread =
            serde_json::from_slice(&serde_json::to_vec(&child.snapshot(cx)).unwrap()).unwrap();
        assert_eq!(
            saved.fork.unwrap().title_source(None).history,
            source.history
        );
        let child_id = child.id.clone();
        let chat = child.chat.clone();
        chat.update(cx, |view, cx| {
            view.messages = vec![Message::user("Add a legend"), reply("Use five ranges.")];
            cx.emit(ChatViewEvent::TurnStarted {
                model_id: view.model_id.clone(),
                branch: None,
            });
        });
        child_id
    });
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(
            ws.active_thread().unwrap().chat.read(cx).thread_title,
            "Add a legend"
        )
    });
    click_debug_selector(cx, "desktop-fork-from-reply-1");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        let view = ws.active_thread().unwrap().chat.read(cx);
        let source = view.fork.as_ref().unwrap().title_source(None);
        assert_eq!(source.title, "Add a legend");
        assert!(source.history.contains("Render rainfall"));
        assert!(source.history.ends_with("ASSISTANT:\nUse five ranges."));
        let context = view.conversation_context(&[]).unwrap();
        assert!(context.contains("Render rainfall") && context.contains("Add a legend"));
        assert!(!context.contains("Later conversation"));
    });
    click_debug_selector(cx, "open-fork-source");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(child_id.as_str()))
    });
}

#[gpui::test]
fn scheduled_model_picker_shares_favorites_and_saves_the_host_model(cx: &mut gpui::TestAppContext) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let base = format!("http://{address}");
    let server = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            if request.trim() == "stop" {
                break;
            }
            assert_eq!(
                request.trim(),
                "GET /api/reactive/task-models?path=%2Frepo HTTP/1.1"
            );
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let body = r#"{"models":[{"id":"codex/lab","label":"Nightly Lab","provider":"codex","options":[]}]}"#;
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    cx.executor().allow_parking();
    let (workspace, cx, panel) = scheduled_task_workspace_with(
        cx,
        bruhs_models::reactive::SourceKind::Schedule { every_ms: 60000 },
        |snapshot| snapshot.agents[0].model = "cursor/legacy".into(),
    );
    panel.update(cx, |p, _| {
        p.set_delivery_test_client(crate::server_client::ServerClient::new(&base, &base).unwrap())
    });
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    let model = rendered_bounds(cx, "task-model");
    cx.simulate_event(gpui::ScrollEvent {
        position: scroll.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), scroll.center().y - model.center().y)),
        ..Default::default()
    });
    cx.run_until_parked();
    click_debug_selector(cx, "task-model");
    cx.run_until_parked();
    click_debug_selector(cx, "task-model-star-codex/lab");
    workspace.read_with(cx, |ws, _| {
        assert!(ws.favorite_models.contains("codex/lab"))
    });
    click_debug_selector(cx, "task-model-tab-favorites");
    assert_no_rendered_bounds(cx, "task-model-tab-cursor");
    click_debug_selector(cx, "task-model-option-codex/lab");
    click_debug_selector(cx, "reactive-Save task");
    panel.read_with(cx, |p, _| assert!(matches!(p.sent_for_test().last(),
        Some(bruhs_models::reactive::ReactiveCommand::Apply { change: bruhs_models::reactive::ReactiveChange::SaveAutomation { automation } }) if automation.agent.model == "codex/lab")));
    writeln!(std::net::TcpStream::connect(address).unwrap(), "stop").unwrap();
    server.join().unwrap();
}

#[gpui::test]
fn scheduled_webhook_url_copies_and_rotates_after_confirmation(cx: &mut gpui::TestAppContext) {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let worker = std::thread::spawn(move || {
        let mut url_requests = [("GET", "first"), ("POST", "second")].into_iter();
        let mut catalog_read = false;
        while !catalog_read || url_requests.len() != 0 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut request = String::new();
            reader.read_line(&mut request).unwrap();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let body = if request.trim() == "GET /api/reactive/task-models?path=%2Frepo HTTP/1.1" {
                catalog_read = true;
                r#"{"models":[]}"#.to_owned()
            } else {
                let (method, token) = url_requests.next().expect("expected a webhook URL request");
                assert_eq!(
                    request.trim(),
                    format!("{method} /api/reactive/tasks/task/webhook-url HTTP/1.1")
                );
                if method == "POST" {
                    let mut previous = [0; 7];
                    reader.read_exact(&mut previous).unwrap();
                    assert_eq!(&previous, br#""first""#);
                }
                serde_json::to_string(token).unwrap()
            };
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    cx.executor().allow_parking();
    let (_, cx, panel) =
        scheduled_task_workspace_with(cx, bruhs_models::reactive::SourceKind::Webhook, |s| {
            s.can_address_task_webhooks = true
        });
    panel.update(cx, |panel, _| {
        panel.set_delivery_test_client(
            crate::server_client::ServerClient::new(&base, &base).unwrap(),
        )
    });
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    cx.run_until_parked();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert!(cx.update(|window, _| window.is_window_active()));
    click_debug_selector(cx, "task-actions-task");
    click_debug_selector(cx, "reactive-Edit");
    let copy = |cx: &mut gpui::VisualTestContext| {
        click_debug_selector(cx, "copy-task-webhook-url");
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap())
    };
    let url = format!("{base}/api/reactive/task-hooks/task");
    for width in [820., 1040.] {
        cx.simulate_resize(gpui::size(px(width), px(820.)));
        cx.run_until_parked();
        let field = rendered_bounds(cx, "task-webhook-url-field");
        let copy_button = rendered_bounds(cx, "copy-task-webhook-url");
        let rotate_button = rendered_bounds(cx, "rotate-task-webhook-url");
        assert!(field.size.width > px(120.));
        assert!(field.right() < copy_button.left() && copy_button.right() < rotate_button.left());
    }
    let scroll = rendered_bounds(cx, "scheduled-task-dialog-scroll");
    for _ in 0..10 {
        let row = rendered_bounds(cx, "copy-task-webhook-url");
        if scroll.contains(&row.center()) {
            break;
        }
        cx.simulate_event(gpui::ScrollEvent {
            position: scroll.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-100.))),
            ..Default::default()
        });
        cx.run_until_parked();
    }
    let field = rendered_bounds(cx, "task-webhook-url-field");
    assert!(
        scroll.contains(&field.center()),
        "field {field:?} must be inside {scroll:?}"
    );
    click_debug_selector(cx, "task-webhook-url-field");
    cx.simulate_input("replacement");
    cx.simulate_keystrokes("cmd-c");
    let selected = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(selected, Some(format!("{url}/first")));
    assert_eq!(copy(cx), format!("{url}/first"));
    click_debug_selector(cx, "rotate-task-webhook-url");
    click_prompt_button(cx, 0);
    cx.run_until_parked();
    assert_eq!(copy(cx), format!("{url}/first"));
    click_debug_selector(cx, "rotate-task-webhook-url");
    click_prompt_button(cx, 1);
    cx.run_until_parked();
    assert_eq!(copy(cx), format!("{url}/second"));
    worker.join().unwrap();
}

#[gpui::test]
fn theme_card_hover_and_press_follow_the_target(cx: &mut gpui::TestAppContext) {
    use super::launch::{init, launch};
    use bruhs_ui::theme::ThemeFamily;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (workspace, cx) = launch(cx, &dir.path().join("state.json"));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    });
    cx.run_until_parked();
    let card = rendered_bounds(cx, "settings-theme-Grove");
    let light = rendered_bounds(cx, "settings-theme-Grove-Light");
    let edit = rendered_bounds(cx, "theme-duplicate-Grove");
    assert!(card.contains(&light.center()) && card.contains(&edit.center()));
    let edge = gpui::point(card.left() + px(4.), light.center().y);
    for (position, target) in [(edge, card), (light.center(), light), (edit.center(), edit)] {
        cx.simulate_mouse_move(position, None, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let fills: Vec<_> = window
                .painted_quads()
                .into_iter()
                .filter(|quad| {
                    quad.background == theme::fill_hover().into()
                        && quad.bounds.contains(&position.scale(scale))
                })
                .map(|quad| quad.bounds)
                .collect();
            assert_eq!(fills, [target.scale(scale)]);
        });
    }
    click_debug_selector(cx, "theme-duplicate-Grove");
    click_debug_selector(cx, "theme-editor-cancel");
    click_debug_selector(cx, "settings-theme-Grove-Light");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Grove);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Bruhs);
    });
    cx.simulate_click(edge, gpui::Modifiers::default());
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Grove);
    });
}

#[gpui::test]
fn appearance_zoom_steps_once_per_press(cx: &mut gpui::TestAppContext) {
    use super::launch::{init, launch};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (workspace, cx) = launch(cx, &dir.path().join("state.json"));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-zoom-out");
    workspace.read_with(cx, |ws, _| assert_eq!(ws.zoom, crate::zoom::zoom_out(1.)));
    super::keys::press(cx, "space");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.zoom, crate::zoom::zoom_out(crate::zoom::zoom_out(1.)))
    });
    click_debug_selector(cx, "settings-zoom-in");
    super::keys::press(cx, "enter");
    workspace.read_with(cx, |ws, _| assert_eq!(ws.zoom, 1.));
    assert_no_rendered_bounds(cx, "settings-reset-zoom");
    click_debug_selector(cx, "settings-zoom-out");
    click_debug_selector(cx, "settings-reset-zoom");
    workspace.read_with(cx, |ws, _| assert_eq!(ws.zoom, 1.));
    workspace.update(cx, |ws, cx| {
        ws.set_settings_slider_value(super::super::settings_ui::SettingsSlider::Contrast, 75., cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-reset-contrast");
    workspace.read_with(cx, |ws, _| assert_eq!(ws.appearance.contrast, 100));
    assert_no_rendered_bounds(cx, "settings-reset-contrast");
}

#[gpui::test]
async fn appearance_theme_halves_apply_independently_and_survive_restart(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::appearance::ColorScheme;
    use super::launch::{init, launch, quit, saved};
    use bruhs_ui::theme::{ThemeFamily, ThemeMode};
    use bruhs_ui::ActiveTheme;
    use gpui::WindowAppearance;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("state.json");
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &path);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-scheme-dark");
    click_debug_selector(cx, "settings-theme-Grove");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Grove);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Grove);
    });
    click_debug_selector(cx, "settings-theme-Ocean-Light");
    cx.simulate_keystrokes("shift-tab shift-tab");
    super::keys::press(cx, "enter");
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Ocean);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Ocean);
    });
    click_debug_selector(cx, "settings-theme-Grove");
    click_debug_selector(cx, "settings-theme-Bruhs-Light");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Bruhs);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Grove);
        assert_eq!(
            cx.theme().background,
            gpui::rgb(ThemeFamily::Grove.palette(ThemeMode::Dark).surface[0]).into()
        );
    });
    click_debug_selector(cx, "settings-scheme-dark");
    // The scheme radios are one Tab stop; Left moves to Light and chooses it.
    super::keys::press(cx, "left");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.appearance.scheme, ColorScheme::Light);
        assert_eq!(
            cx.theme().background,
            gpui::rgb(ThemeFamily::Bruhs.palette(ThemeMode::Light).surface[0]).into()
        );
    });
    click_debug_selector(cx, "settings-scheme-system");
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &path);
    workspace.update_in(cx, |ws, w, cx| {
        assert_eq!(ws.appearance.scheme, ColorScheme::System);
        assert_eq!(ws.appearance.light_theme, ThemeFamily::Bruhs);
        assert_eq!(ws.appearance.dark_theme, ThemeFamily::Grove);
        let (family, mode) = match w.appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => {
                (ThemeFamily::Bruhs, ThemeMode::Light)
            }
            _ => (ThemeFamily::Grove, ThemeMode::Dark),
        };
        assert_eq!(
            cx.theme().background,
            gpui::rgb(family.palette(mode).surface[0]).into()
        );
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search
            .update(cx, |input, cx| input.set_value("Grove", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(
            ws.settings_section,
            super::super::SettingsSection::Appearance
        );
        ws.settings_search
            .update(cx, |input, cx| input.set_value("Font smoothing", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-font-smoothing");
}

#[gpui::test]
async fn custom_theme_import_conflicts_export_and_restart(cx: &mut gpui::TestAppContext) {
    use super::launch::{init, launch, quit, saved};
    use bruhs_ui::ActiveTheme;
    use serde_json::{json, Value};

    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let state = dir.path().join("state.json");
    let source = json!({"bruhs-theme": 1, "id":"aurora", "name":"Aurora",
        "modes":{"dark":{"canvas":"#123456","accent-fill":"oklch(62% 0.2 280)","text":"#eee","terminal-text":"#dae9fa","terminal":"#112132","terminal-cursor":"#ff7900","terminal-selection":"#267bc488"}},
        "collection":{"id":"studio","label":"Studio"},"css":"/* preserved */ .dark [data-slot=sidebar] {background: #257c70;}"});
    let path = dir.path().join("aurora.json");
    std::fs::write(&path, source.to_string()).unwrap();
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &state);
    let open = |ws: &mut Workspace, w: &mut gpui::Window, cx: &mut gpui::Context<'_, Workspace>| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    };
    workspace.update_in(cx, open);
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    click_debug_selector(cx, "settings-scheme-dark");
    assert_rendered_bounds(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-choose-files");
    cx.simulate_path_prompt_response(move |opts| {
        assert!(opts.files && opts.multiple);
        Some(vec![path])
    });
    cx.run_until_parked();
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |_, cx| {
        assert_eq!(cx.theme().background, gpui::rgb(0x123456).into());
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalCursor),
            Some(gpui::rgb(0xff7900).into())
        );
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalSelection),
            Some(gpui::rgba(0x267bc488).into())
        );
    });
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-json-input");
    cx.simulate_input(&source.to_string());
    click_debug_selector(cx, "theme-editor-save");
    click_debug_selector(cx, "theme-keep-both");
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &state);
    workspace.read_with(cx, |ws, cx| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert!(library["light"].is_null());
        assert_eq!(library["dark"], "aurora");
        assert_eq!(library["themes"][1]["name"], "Aurora (1)");
        assert_eq!(library["themes"][0], source);
        assert_eq!(
            cx.theme().color_role("cssSidebarBackground"),
            Some(gpui::rgb(0x257c70).into())
        );
        assert_eq!(cx.theme().background, gpui::rgb(0x123456).into());
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalCursor),
            Some(gpui::rgb(0xff7900).into())
        );
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalSelection),
            Some(gpui::rgba(0x267bc488).into())
        );
    });
    workspace.update_in(cx, open);
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    workspace.update(cx, |ws, cx| {
        ws.settings_scroll
            .set_offset(gpui::point(px(0.), px(-420.)));
        cx.notify();
    });
    click_debug_selector(cx, "theme-export-custom-aurora");
    let exported = dir.path().join("export.json");
    cx.simulate_new_path_selection(|_| Some(exported.clone()));
    cx.run_until_parked();
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(exported).unwrap()).unwrap(),
        source
    );
    click_debug_selector(cx, "theme-remove-custom-aurora");
    click_prompt_button(cx, 1);
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert!(library["dark"].is_null());
        assert_eq!(library["themes"].as_array().unwrap().len(), 1);
    });
}

#[gpui::test]
fn custom_theme_editor_creates_edits_and_validates_colors(cx: &mut gpui::TestAppContext) {
    use super::launch::{init, launch};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (workspace, cx) = launch(cx, &dir.path().join("state.json"));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    });
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    click_debug_selector(cx, "theme-duplicate-Grove");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Forest");
    click_debug_selector(cx, "theme-edit-dark");
    click_debug_selector(cx, "theme-role-canvas");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("invalid");
    click_debug_selector(cx, "theme-editor-save");
    assert!(cx.debug_bounds("theme-editor-error").is_some());
    click_debug_selector(cx, "theme-role-canvas");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("#163925");
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |ws, _| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(library["dark"], "forest");
        assert_eq!(library["themes"][0]["modes"]["dark"]["canvas"], "#163925");
    });
    workspace.update(cx, |ws, cx| {
        ws.settings_scroll
            .set_offset(gpui::point(px(0.), px(-420.)));
        cx.notify();
    });
    click_debug_selector(cx, "theme-edit-custom-forest");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("Forest canopy");
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |ws, _| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(library["themes"].as_array().unwrap().len(), 1);
        assert_eq!(library["themes"][0]["name"], "Forest canopy");
        assert_eq!(library["light"], "forest");
    });
}

#[gpui::test]
async fn theme_editor_previews_filters_and_restores_the_saved_palette(
    cx: &mut gpui::TestAppContext,
) {
    use super::launch::{init, launch, quit, saved};
    use bruhs_ui::ActiveTheme;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let state = dir.path().join("theme-state.json");
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &state);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    });
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    click_debug_selector(cx, "settings-scheme-dark");
    assert_rendered_bounds(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-add-theme");
    assert_rendered_bounds(cx, "theme-editor-panel");
    let panel = rendered_bounds(cx, "theme-editor-panel");
    assert_eq!(panel.center(), gpui::point(px(520.), px(410.)));
    let drag = |cx: &mut gpui::VisualTestContext, id, dx, dy| {
        let start = rendered_bounds(cx, id).center();
        let end = start + gpui::point(px(dx), px(dy));
        cx.simulate_event(gpui::MouseDownEvent {
            position: start,
            button: gpui::MouseButton::Left,
            click_count: 1,
            modifiers: Default::default(),
            first_mouse: false,
        });
        cx.run_until_parked();
        cx.simulate_event(gpui::MouseMoveEvent {
            position: end,
            pressed_button: Some(gpui::MouseButton::Left),
            modifiers: Default::default(),
        });
        cx.simulate_event(gpui::MouseUpEvent {
            position: end,
            button: gpui::MouseButton::Left,
            modifiers: Default::default(),
            click_count: 1,
        });
        cx.run_until_parked();
    };
    drag(cx, "theme-drag-handle", -112., -90.);
    assert_eq!(
        rendered_bounds(cx, "theme-editor-panel").origin,
        panel.origin - gpui::point(px(112.), px(90.))
    );
    drag(cx, "theme-resize-handle", 66., 50.);
    let resized = rendered_bounds(cx, "theme-editor-panel");
    assert_eq!(
        resized.size,
        gpui::size(panel.size.width + px(66.), panel.size.height + px(50.))
    );
    assert_no_rendered_bounds(cx, "theme-minimize");
    assert_no_rendered_bounds(cx, "theme-inspect");
    assert!(cx.debug_bounds("theme-role-surface-raised").is_none());
    let type_in = |cx: &mut gpui::VisualTestContext, selector: &'static str, value: &str| {
        click_debug_selector(cx, selector);
        cx.simulate_keystrokes("cmd-a");
        cx.simulate_input(value);
        cx.run_until_parked();
    };
    type_in(cx, "theme-role-canvas", "#16283a");
    type_in(cx, "theme-role-accent-fill", "#62b8aa");
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(
            cx.theme().role(ThemeRole::AccentFill),
            Some(gpui::rgb(0x62b8aa).into())
        );
        assert!(cx.theme().role(ThemeRole::Accent).is_some());
        assert_eq!(
            cx.theme().role(ThemeRole::TerminalCursor),
            cx.theme().role(ThemeRole::Accent),
            "the guided colors set every role: the cursor is the accent mark"
        );
        assert!(cx.theme().role(ThemeRole::Sidebar).is_some());
        assert!(ws.custom_themes.empty());
    });
    click_debug_selector(cx, "theme-advanced-colors");
    type_in(cx, "theme-filter-colors", "no such color");
    assert!(cx.debug_bounds("theme-no-colors").is_some());
    type_in(cx, "theme-filter-colors", "terminal");
    assert!(cx.debug_bounds("theme-role-canvas").is_none());
    assert!(cx.debug_bounds("theme-role-terminal-scrollbar").is_some());
    type_in(cx, "theme-role-terminal", "#fafafa");
    workspace.read_with(cx, |_, cx| {
        let background = cx.theme().role(ThemeRole::Terminal);
        assert_eq!(background, Some(gpui::rgb(0xfafafa).into()));
        let text = cx.theme().role(ThemeRole::TerminalText).unwrap();
        assert!(
            text.l < 0.5,
            "terminal text {text:?} set for the dark canvas moves to stay readable on a light terminal"
        );
    });
    click_debug_selector(cx, "theme-advanced-colors");
    type_in(cx, "theme-role-accent-fill", "#408080");
    workspace.read_with(cx, |_, cx| {
        assert_eq!(
            cx.theme().role(ThemeRole::Terminal),
            Some(gpui::rgb(0xfafafa).into())
        );
    });
    click_debug_selector(cx, "theme-advanced-colors");
    assert_rendered_bounds(cx, "theme-role-canvas");
    click_debug_selector(cx, "theme-editor-cancel");
    workspace.read_with(cx, |ws, cx| {
        assert!(ws.custom_themes.empty());
        assert!(cx.theme().role(ThemeRole::Terminal).is_none());
    });

    click_debug_selector(cx, "settings-add-theme");
    assert_rendered_bounds(cx, "theme-editor-panel");
    cx.simulate_input("Coast");
    cx.run_until_parked();
    type_in(cx, "theme-role-accent-fill", "#c09e40");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-editor-cancel");
    assert_rendered_bounds(cx, "theme-editor-panel");
    click_debug_selector(cx, "theme-edit-light");
    type_in(cx, "theme-role-accent-fill", "#254728");
    click_debug_selector(cx, "theme-edit-dark");
    workspace.read_with(cx, |_, cx| {
        assert_eq!(
            cx.theme().role(ThemeRole::AccentFill),
            Some(gpui::rgb(0xc09e40).into())
        )
    });
    click_debug_selector(cx, "theme-editor-save");
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &state);
    workspace.read_with(cx, |_, cx| {
        assert_eq!(
            cx.theme().role(ThemeRole::AccentFill),
            Some(gpui::rgb(0xc09e40).into())
        )
    });
}

#[gpui::test]
async fn vscode_theme_batch_pairs_files_keeps_valid_imports_and_restores_selection(
    cx: &mut gpui::TestAppContext,
) {
    use super::launch::{init, launch, quit, saved};
    use bruhs_ui::ActiveTheme;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let state = dir.path().join("state.json");
    let file = |name: &str, contents: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, contents).unwrap();
        path
    };
    let imported = [
        file(
            "coast-dark.json",
            r##"{ // both files have the extension's display name
            "name":"Coast", "colors":{"editor.background":"#122131",}, }"##,
        ),
        file(
            "coast-light.json",
            r##"{ "name":"Coast", "type":"hc-light",
            "colors":{"editor.background":"#f0faf7","focusBorder":"#287050"} }"##,
        ),
        file("busted.json", r#"{"tokenColors":[]}"#),
    ];
    let mut relaunch = cx.clone();
    let (workspace, cx) = launch(cx, &state);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    });
    cx.simulate_resize(gpui::size(px(1440.), px(1100.)));
    click_debug_selector(cx, "settings-scheme-dark");
    assert_rendered_bounds(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-choose-files");
    cx.simulate_path_prompt_response(move |_| Some(imported.into()));
    cx.run_until_parked();
    assert!(cx.debug_bounds("theme-editor-error").is_some());
    workspace.read_with(cx, |ws, _| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert!(library["dark"].is_null());
        assert_eq!(library["themes"].as_array().unwrap().len(), 1);
        let pair = &library["themes"][0];
        assert_eq!(pair["id"], "coast");
        assert_eq!(pair["modes"]["light"]["canvas"], "#f0faf7");
        assert_eq!(pair["modes"]["dark"]["canvas"], "#122131");
    });
    click_debug_selector(cx, "theme-editor-cancel");
    assert_rendered_bounds(cx, "theme-editor-panel");
    click_debug_selector(cx, "theme-editor-cancel");
    workspace.update(cx, |ws, cx| {
        ws.settings_scroll
            .set_offset(gpui::point(px(0.), px(-420.)));
        cx.notify();
    });
    click_debug_selector(cx, "settings-theme-custom-coast");
    saved(&workspace, cx).await;
    quit(&workspace, cx);
    let (workspace, cx) = launch(&mut relaunch, &state);
    workspace.read_with(cx, |ws, cx| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(library["dark"], "coast");
        assert_eq!(library["light"], "coast");
        assert_eq!(cx.theme().background, gpui::rgb(0x122131).into());
    });
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    });
    click_debug_selector(cx, "settings-scheme-light");
    workspace.read_with(cx, |_, cx| {
        assert_eq!(cx.theme().background, gpui::rgb(0xf0faf7).into());
    });
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-json-input");
    cx.simulate_input(
        r##"{ /* paste a separate dark palette */ "name":"Night",
        "colors":{"editor.background":"#112031",}, }"##,
    );
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |ws, cx| {
        let library = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(library["dark"], "night");
        assert_eq!(library["light"], "coast");
        assert_eq!(cx.theme().background, gpui::rgb(0xf0faf7).into());
    });
}

#[gpui::test]
fn vscode_batch_installs_new_files_before_resolving_an_existing_theme(
    cx: &mut gpui::TestAppContext,
) {
    use super::launch::{init, launch};
    use serde_json::json;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (workspace, cx) = launch(cx, &dir.path().join("state.json"));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Appearance, cx);
    });
    let original = json!({"bruhs-theme":1,"id":"coast","name":"Coast",
        "modes":{"dark":{"canvas":"#222222"}},"collection":{"id":"studio","label":"Studio"}});
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    click_debug_selector(cx, "theme-json-input");
    cx.simulate_input(&original.to_string());
    click_debug_selector(cx, "theme-editor-save");
    let paths = ["Coast", "Grotto"].map(|name| {
        let path = dir.path().join(format!("{name}.json"));
        let content = json!({"name":name,"type":"light","colors":{"editor.background":"#fafaf1"}});
        std::fs::write(&path, content.to_string()).unwrap();
        path
    });
    click_debug_selector(cx, "settings-add-theme");
    click_debug_selector(cx, "settings-import-theme");
    let position = rendered_bounds(cx, "theme-file-drop").center();
    let paths = gpui::ExternalPaths(paths.into_iter().collect());
    cx.simulate_event(gpui::FileDropEvent::Entered { position, paths });
    cx.simulate_event(gpui::FileDropEvent::Pending { position });
    cx.simulate_event(gpui::FileDropEvent::Submit { position });
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        let lib = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(lib["themes"].as_array().unwrap().len(), 2);
        assert_eq!(lib["themes"][0], original);
        assert_eq!(lib["themes"][1]["id"], "grotto");
    });
    click_debug_selector(cx, "theme-editor-save");
    workspace.read_with(cx, |ws, _| {
        let lib = serde_json::to_value(&ws.custom_themes).unwrap();
        assert_eq!(lib["themes"][0]["modes"]["light"]["canvas"], "#fafaf1");
        assert_eq!(lib["themes"][0]["collection"], original["collection"]);
        assert!(lib["dark"].is_null() && lib["light"].is_null());
    });
}

mod community;

#[gpui::test]
async fn worktree_retention_commits_days_and_restores_scoped_rules(cx: &mut gpui::TestAppContext) {
    use super::launch::{init, launch, quit, saved};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("state.json");
    let mut restart = cx.clone();
    let (ws, cx) = launch(cx, &file);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    ws.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Worktrees, cx);
    });
    let reveal = |ws: &mut Workspace,
                  label: &str,
                  w: &mut gpui::Window,
                  cx: &mut gpui::Context<'_, Workspace>| {
        ws.settings_search
            .update(cx, |input, cx| input.set_value(label, w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    };
    ws.update_in(cx, |ws, w, cx| reveal(ws, "inactivity days", w, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "settings-cleanup-inactive");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-cleanup-inactive-input");
    cx.simulate_keystrokes("up escape");
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.worktree_retention.inactive_days, None)
    });
    click_debug_selector(cx, "settings-cleanup-inactive");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("13");
    cx.simulate_keystrokes("up up down enter");
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.worktree_retention.inactive_days, Some(14))
    });
    click_debug_selector(cx, "settings-cleanup-inactive-decrease");
    ws.update_in(cx, |ws, w, cx| {
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", w, cx);
        ws.select_settings_option("settings-worktree-cleanup-mode", "custom", w, cx);
        reveal(ws, "thread settles", w, cx);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-cleanup-settled");
    click_debug_selector(cx, "settings-cleanup-settled");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("0");
    cx.simulate_keystrokes("enter");
    click_debug_selector(cx, "settings-cleanup-unchanged");
    saved(&ws, cx).await;
    quit(&ws, cx);
    let (ws, cx) = launch(&mut restart, &file);
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.worktree_retention.inactive_days, Some(13));
        assert_eq!(ws.worktree_retention.settled_days, None);
        let prefs = ws.project_defaults["/tmp/alpha"]
            .worktree_retention
            .unwrap();
        assert!(prefs.unchanged);
        assert_eq!(prefs.settled_days, Some(0));
        assert_eq!(prefs.inactive_days, Some(13));
    });
}

#[gpui::test]
fn generator_setup_keeps_keyboard_focus_and_escape_returns_to_provider_settings(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("Model API connections", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "generator-add");
    click_debug_selector(cx, "generator-custom");
    for _ in 0..14 {
        cx.simulate_keystrokes("tab");
        workspace.update_in(cx, |ws, w, cx| {
            let (start, _) = ws.generators.focus_bounds().expect("generator dialog open");
            assert!(start.contains_focused(w, cx));
        });
    }
    cx.simulate_keystrokes("escape");
    workspace.read_with(cx, |ws, _| {
        assert!(ws.generators.focus_bounds().is_none());
        assert!(ws.settings_visible());
        assert_eq!(ws.settings_section, super::super::SettingsSection::Updates);
    });
}

#[gpui::test]
fn selecting_a_generator_secret_source_accepts_typing_and_validates_on_blur(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("Model API connections", w, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "generator-add");
    workspace.update_in(cx, |ws, _, cx| {
        ws.vault_settings
            .read(cx)
            .secret_sources()
            .update(cx, |sources, cx| sources.add_test_source("test-source", cx));
    });
    cx.run_until_parked();
    click_debug_selector(cx, "generator-key-source");
    click_debug_selector(cx, "generator-key-source-option-source:test-source");
    cx.simulate_input("invalid");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("generator-invalid-reference").is_some());
    cx.simulate_keystrokes("shift-tab cmd-a");
    cx.simulate_input("op://Team/Model/key");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("generator-invalid-reference").is_none());
}

#[gpui::test]
fn phone_network_is_visible_without_expanding_advanced(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::SettingsSection::Access, cx);
    });
    for width in [1280., 820., 462.] {
        cx.simulate_resize(gpui::size(px(width), px(860.)));
        cx.run_until_parked();
        let panel = cx.debug_bounds("desktop-mobile-access").unwrap();
        for id in [
            "mobile-same-network",
            "mobile-remote",
            "mobile-custom",
            "mobile-start",
        ] {
            assert_rendered_bounds(cx, id);
            let item = cx.debug_bounds(id).unwrap();
            assert!(
                item.left() >= panel.left() && item.right() <= panel.right(),
                "{id} at {width}: {item:?} in {panel:?}"
            );
        }
        assert!(cx.debug_bounds("mobile-https-proxy").is_none());
    }
    click_debug_selector(cx, "mobile-custom");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "mobile-https-proxy");
    click_debug_selector(cx, "mobile-direct-tls");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "mobile-certificates");
    click_debug_selector(cx, "mobile-remote");
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-certificates").is_none());
    assert_rendered_bounds(cx, "mobile-remote-disclosure");
}

#[gpui::test]
fn remote_sync_phone_network_requires_explicit_selection(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(880.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search
            .update(cx, |input, cx| input.set_value("Phone network", window, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-remote-disclosure").is_none());
    click_debug_selector(cx, "mobile-remote");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "mobile-remote-disclosure");
    assert_rendered_bounds(cx, "mobile-start");
    click_debug_selector(cx, "mobile-same-network");
    cx.run_until_parked();
    assert!(cx.debug_bounds("mobile-remote-disclosure").is_none());
}

#[gpui::test]
fn settings_search_reveals_the_pairing_key_and_cancel_leaves_phone_access_off(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(880.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("Reset same-network key", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert_eq!(ws.settings_section, SettingsSection::Access);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-access-phone-network");
    click_debug_selector(cx, "access-connect-reset");
    cx.run_until_parked();
    click_prompt_button(cx, 0);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "mobile-start");
    assert_rendered_bounds(cx, "access-connect-reset");
}

#[gpui::test]
fn secret_provider_dialog_validates_fields_traps_focus_and_restores_the_trigger(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::SettingsSection::Vault, cx);
    });
    cx.run_until_parked();
    // Secret providers sit in a collapsed "Secret providers" disclosure.
    click_debug_selector(cx, "desktop-vault-sources");
    cx.run_until_parked();
    click_debug_selector(cx, "add-secret-provider");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-dialog").is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-name-error").is_some());
    assert!(cx.debug_bounds("secret-provider-account-error").is_some());
    cx.simulate_input("Personal");
    cx.simulate_keystrokes("tab");
    cx.simulate_input("https://example.com");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-name-error").is_none());
    assert!(cx.debug_bounds("secret-provider-account-error").is_some());
    // The bruhs host-default option is explicit. Switching back restores
    // both the typed account and its validation feedback.
    cx.simulate_keystrokes("tab space");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-account-error").is_none());
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-account-error").is_some());
    cx.simulate_keystrokes("shift-tab");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("team.example");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-account-error").is_none());
    for key in ["tab", "tab", "tab", "shift-tab", "shift-tab", "shift-tab"] {
        cx.simulate_keystrokes(key);
        workspace.update_in(cx, |ws, window, cx| {
            let (dialog, _) = ws.active_modal_focus_bounds(cx);
            assert!(dialog.contains_focused(window, cx));
        });
    }
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-dialog").is_none());
    workspace.read_with(cx, |ws, _| assert!(ws.settings_visible()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-provider-dialog").is_some());
}

#[gpui::test]
fn secret_variable_check_tracks_valid_input_and_disappears_on_cancel(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::SettingsSection::Vault, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, cx| {
        ws.vault_settings
            .read(cx)
            .secret_sources()
            .update(cx, |sources, cx| {
                sources.add_test_source("variable-check-fixture", cx);
                sources.add_test_source("variable-check-other", cx);
            });
    });
    cx.run_until_parked();
    // Secret providers sit in a collapsed "Secret providers" disclosure.
    click_debug_selector(cx, "desktop-vault-sources");
    cx.run_until_parked();
    click_debug_selector(cx, "bind-source-variable-check-fixture");
    cx.simulate_input("invalid");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-reference-error").is_some());
    assert!(cx.debug_bounds("secret-variable-check").is_none());
    cx.simulate_keystrokes("shift-tab cmd-a");
    cx.simulate_input("op://Team/Model/key");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-reference-error").is_none());
    assert!(cx.debug_bounds("secret-variable-check-ready").is_some());
    click_debug_selector(cx, "secret-variable-source");
    click_debug_selector(cx, "secret-variable-source-option-variable-check-other");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-check").is_none());
    cx.simulate_input("op://Other/Model/key");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-check-ready").is_some());
    click_debug_selector(cx, "cancel-secret-source");
    cx.run_until_parked();
    assert!(cx.debug_bounds("secret-variable-check").is_none());
}

#[gpui::test]
fn rich_composer_preserves_draft_and_queues_markdown(cx: &mut gpui::TestAppContext) {
    use super::{press_key, thread_menu_workspace};
    let (workspace, cx, id, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(gpui::px(1040.), gpui::px(820.)));
    let chat = workspace.read_with(cx, |ws, _| ws.active_thread().unwrap().chat.clone());
    chat.update_in(cx, |c, w, cx| {
        c.set_composer_draft("猫 draft".into(), w, cx)
    });
    for enabled in [false, true] {
        workspace.update_in(cx, |ws, _, cx| {
            ws.composer_rich_text = enabled;
            ws.stamp_run_prefs_on_threads(cx);
            assert_eq!(
                ws.snapshot(cx).composer_rich_text,
                (!enabled).then_some(false)
            );
        });
        chat.read_with(cx, |c, cx| {
            assert_eq!(c.input_state.read(cx).markdown_enabled(), enabled);
            assert_eq!(c.input_state.read(cx).value().as_str(), "猫 draft");
        });
    }
    chat.update_in(cx, |c, w, cx| {
        c.is_streaming = true;
        c.follow_up_steer = false;
        c.focus_composer(w, cx);
        c.input_state
            .update(cx, |f, cx| f.set_selected_range(0.."猫".len(), cx));
    });
    cx.run_until_parked();
    chat.update_in(cx, |c, w, cx| {
        assert!(c.input_state.read(cx).markdown_enabled());
        assert!(
            c.input_state.focus_handle(cx).is_focused(w),
            "composer must own focus"
        );
        assert_eq!(c.input_state.read(cx).selected_range(), 0.."猫".len());
        assert!(
            w.available_actions(cx)
                .iter()
                .any(|a| a.name().ends_with("ToggleBold")),
            "composer must receive formatting actions"
        );
    });
    let mac = cfg!(target_os = "macos");
    press_key(cx, if mac { "cmd-b" } else { "ctrl-b" });
    chat.read_with(cx, |c, cx| {
        assert_eq!(c.input_state.read(cx).value().as_str(), "**猫** draft")
    });
    press_key(cx, if mac { "cmd-z" } else { "ctrl-z" });
    chat.read_with(cx, |c, cx| {
        assert_eq!(c.input_state.read(cx).value().as_str(), "猫 draft")
    });
    press_key(cx, if mac { "cmd-i" } else { "ctrl-i" });
    press_key(cx, "enter");
    chat.read_with(cx, |c, _| {
        assert_eq!(c.prompt_queue.for_thread(&id)[0].text, "*猫* draft")
    });
    chat.update_in(cx, |c, w, cx| {
        c.set_composer_draft("- [ ] Review".into(), w, cx);
    });
    cx.run_until_parked();
    let checkbox = chat.read_with(cx, |c, cx| {
        c.input_state
            .read(cx)
            .range_to_bounds(&(2..5))
            .expect("task checkbox")
            .center()
    });
    cx.simulate_click(checkbox, Default::default());
    cx.run_until_parked();
    chat.read_with(cx, |c, cx| {
        assert_eq!(c.input_state.read(cx).value().as_str(), "- [x] Review")
    });

    chat.update_in(cx, |c, window, cx| {
        c.set_composer_draft("- [x] Review".into(), window, cx);
        c.focus_composer(window, cx);
    });
    press_key(cx, "shift-enter");
    chat.read_with(cx, |c, cx| {
        assert_eq!(
            c.input_state.read(cx).value().as_str(),
            "- [x] Review\n- [ ] "
        );
    });
    press_key(cx, "shift-enter");
    chat.read_with(cx, |c, cx| {
        assert_eq!(c.input_state.read(cx).value().as_str(), "- [x] Review\n");
    });
    let sidebar_before = workspace.update_in(cx, |ws, window, cx| {
        ws.workspace_focus_handle.focus(window, cx);
        ws.sidebar_visible
    });
    cx.run_until_parked();
    press_key(cx, if mac { "cmd-b" } else { "ctrl-b" });
    workspace.read_with(cx, |ws, _| assert_ne!(ws.sidebar_visible, sidebar_before));
}

#[gpui::test]
fn rich_composer_edits_the_selected_fence_language(cx: &mut gpui::TestAppContext) {
    let (ws, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    let chat = ws.update_in(cx, |ws, _, _| ws.active_thread().unwrap().chat.clone());
    let source = "```rs\nlet x = 2;\n```";
    chat.update_in(cx, |c, w, cx| c.set_composer_draft(source.into(), w, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "composer-code-language-0");
    cx.run_until_parked();
    chat.read_with(cx, |c, cx| {
        assert!(c.input_state.read(cx).code_language_menu_open())
    });
    let menu = cx.debug_bounds("composer-code-language-0-list").unwrap();
    let selected = cx
        .debug_bounds("composer-code-language-0-option-rust")
        .unwrap();
    assert!(menu.contains(&selected.center()));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    chat.read_with(cx, |c, cx| {
        assert_eq!(c.input_state.read(cx).value().as_str(), source)
    });
    click_debug_selector(cx, "composer-code-language-0");
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    chat.read_with(cx, |c, cx| {
        assert!(c.input_state.read(cx).value().starts_with("```scala\n"))
    });
    chat.update_in(cx, |c, w, cx| c.set_composer_draft(source.into(), w, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "composer-code-language-0");
    cx.simulate_input("Python");
    cx.run_until_parked();
    assert!(cx
        .debug_bounds("composer-code-language-0-option-python")
        .is_some());
    assert!(cx
        .debug_bounds("composer-code-language-0-option-rust")
        .is_none());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    chat.update_in(cx, |c, w, cx| {
        assert_eq!(
            c.input_state.read(cx).value().as_str(),
            "```python\nlet x = 2;\n```"
        );
        assert!(!c.input_state.read(cx).code_language_menu_open());
        assert!(c.input_state.focus_handle(cx).is_focused(w));
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    chat.read_with(cx, |c, cx| {
        assert_eq!(c.input_state.read(cx).value().as_str(), source)
    });

    let alias = "~~~GoLang  title=猫.go\nfunc main() {}\n~~~";
    chat.update_in(cx, |c, w, cx| c.set_composer_draft(alias.into(), w, cx));
    cx.run_until_parked();
    for (query, expected) in [
        ("golang", alias),
        ("js", "~~~javascript  title=猫.go\nfunc main() {}\n~~~"),
    ] {
        click_debug_selector(cx, "composer-code-language-0");
        cx.simulate_input(query);
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        chat.read_with(cx, |c, cx| {
            assert_eq!(c.input_state.read(cx).value().as_str(), expected);
            assert!(!c.input_state.read(cx).code_language_menu_open());
        });
    }

    let custom = "~~~MyDSL extra\n1\n~~~";
    chat.update_in(cx, |c, w, cx| c.set_composer_draft(custom.into(), w, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "composer-code-language-0");
    cx.simulate_input("mydsl");
    cx.run_until_parked();
    assert!(cx
        .debug_bounds("composer-code-language-0-option- -check")
        .is_some());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    chat.update_in(cx, |c, w, cx| {
        assert_eq!(c.input_state.read(cx).value().as_str(), custom);
        assert!(c.input_state.focus_handle(cx).is_focused(w));
    });

    let multiple = "```rs\n1\n```\n\n~~~py extra\n2\n~~~";
    chat.update_in(cx, |c, w, cx| c.set_composer_draft(multiple.into(), w, cx));
    cx.run_until_parked();
    click_debug_selector(cx, "composer-code-language-1");
    cx.simulate_input("zzzzz");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    chat.read_with(cx, |c, cx| {
        assert_eq!(c.input_state.read(cx).value().as_str(), multiple)
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    chat.read_with(cx, |c, cx| {
        assert!(!c.input_state.read(cx).code_language_menu_open())
    });
    click_debug_selector(cx, "composer-code-language-1");
    cx.run_until_parked();
    cx.simulate_input("Plain text");
    cx.run_until_parked();
    click_debug_selector(cx, "composer-code-language-1-option-");
    cx.run_until_parked();
    chat.read_with(cx, |c, cx| {
        assert_eq!(
            c.input_state.read(cx).value().as_str(),
            "```rs\n1\n```\n\n~~~text extra\n2\n~~~"
        )
    });
}

#[gpui::test]
fn typing_a_fence_keeps_enter_and_tab_in_the_composer(cx: &mut gpui::TestAppContext) {
    let (ws, cx, thread, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    let chat = ws.update_in(cx, |ws, _, _| ws.active_thread().unwrap().chat.clone());
    chat.update_in(cx, |c, w, cx| c.set_composer_draft("```rust".into(), w, cx));
    cx.run_until_parked();
    chat.update_in(cx, |c, w, cx| {
        assert!(c.input_state.read(cx).markdown_enabled());
        assert_eq!(c.input_state.read(cx).selected_range(), 7..7);
        assert!(c.input_state.focus_handle(cx).is_focused(w));
    });
    super::press_key(cx, "enter");
    let value = |cx: &mut gpui::VisualTestContext| {
        chat.read_with(cx, |c, cx| c.input_state.read(cx).value().to_string())
    };
    assert_eq!(value(cx), "```rust\n```");
    cx.simulate_input("  let x = 1;");
    super::press_key(cx, "enter");
    assert_eq!(value(cx), "```rust\n  let x = 1;\n  \n```");
    cx.simulate_input("next");
    super::press_key(cx, "tab");
    assert_eq!(value(cx), "```rust\n  let x = 1;\n  next  \n```");
    for _ in 0..3 {
        super::press_key(cx, "enter");
    }
    cx.simulate_input("after");
    assert_eq!(value(cx), "```rust\n  let x = 1;\n  next  \n```\nafter");
    let submitted = value(cx);
    chat.update_in(cx, |c, _, _| {
        c.is_streaming = true;
        c.follow_up_steer = false;
    });
    super::press_key(cx, "enter");
    chat.read_with(cx, |c, _| {
        assert_eq!(c.prompt_queue.for_thread(&thread)[0].text, submitted)
    });
}

#[gpui::test]
fn rich_composer_nested_list_keys_preserve_the_caret_and_undo(cx: &mut gpui::TestAppContext) {
    use super::{press_key, thread_menu_workspace};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let chat = workspace.read_with(cx, |ws, _| ws.active_thread().unwrap().chat.clone());
    let source = "10. Parent\n11. 猫Zebra\n12. Next";
    let nested = "10. Parent\n    1. 猫Zebra\n12. Next";
    chat.update_in(cx, |c, w, cx| {
        c.set_composer_draft(source.into(), w, cx);
        c.focus_composer(w, cx);
        let at = source.find('Z').unwrap();
        c.input_state
            .update(cx, |f, cx| f.set_selected_range(at..at, cx));
    });
    cx.run_until_parked();
    let undo = if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    };
    for (key, expected) in [
        ("tab", nested),
        ("shift-tab", source),
        (undo, nested),
        (
            "shift-enter",
            "10. Parent\n    1. 猫\n    2. Zebra\n12. Next",
        ),
        (undo, nested),
        (undo, source),
    ] {
        press_key(cx, key);
        chat.read_with(cx, |c, cx| {
            let input = c.input_state.read(cx);
            assert_eq!(input.value().as_str(), expected, "{key}");
            let at = expected.find('Z').unwrap();
            assert_eq!(input.selected_range(), at..at, "{key}");
        });
    }
    let start = source.find('猫').unwrap();
    let end = source.find("bra").unwrap();
    chat.update_in(cx, |c, _, cx| {
        c.input_state
            .update(cx, |f, cx| f.set_selected_range(start..end, cx))
    });
    press_key(cx, "tab");
    chat.read_with(cx, |c, cx| {
        assert_eq!(c.input_state.read(cx).selected_range(), start..end);
        assert_eq!(c.input_state.read(cx).value().as_str(), source);
    });
}

#[gpui::test]
fn meeting_recording_search_never_enables_recording(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("Minimum attendees", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert_eq!(ws.settings_section, SettingsSection::Meetings);
        assert!(!ws.meetings_hub.read(cx).prefs.auto_record.enabled);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-auto-record");
    assert_no_rendered_bounds(cx, "desktop-settings-row-min-attendees");
    assert_no_rendered_bounds(cx, "desktop-settings-row-always-skip");
    workspace.update(cx, |ws, cx| {
        ws.update_meeting_prefs(
            |prefs| {
                prefs.auto_record.enabled = true;
                prefs.suppressed_events.push("private-event".into());
            },
            cx,
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-min-attendees");
    assert_rendered_bounds(cx, "desktop-settings-row-prompt-before-starting");
    assert_rendered_bounds(cx, "desktop-settings-row-stop-delay");
    assert_rendered_bounds(cx, "desktop-settings-row-audio-driven");
    workspace.update(cx, |ws, cx| {
        ws.update_meeting_prefs(|prefs| prefs.auto_record.enabled = false, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-settings-row-audio-driven");
    assert_rendered_bounds(cx, "desktop-settings-skip-events");
}

#[gpui::test]
fn backup_restore_is_searchable(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search.update(cx, |input, cx| {
            input.set_value("restore backup", window, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert_eq!(ws.settings_section, super::super::SettingsSection::Backup);
    });
}

#[gpui::test]
fn maintenance_restart_scope_resets_to_the_environment_and_is_searchable(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.settings_search
            .update(cx, |input, cx| input.set_value("agent runs", window, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, window, cx);
        assert_eq!(
            ws.settings_section,
            super::super::SettingsSection::Maintenance,
            "search missed the description of the restart setting"
        );
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-continue-threads");
    cx.run_until_parked();
    click_debug_selector(cx, "settings-reset-continue-threads");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.settings_visible());
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", window, cx);
        ws.reveal_settings_row("desktop-settings-row-continue-threads".into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-continue-threads");
    workspace.update_in(cx, |ws, _, cx| {
        assert_eq!(
            ws.snapshot(cx).project_defaults["/tmp/alpha"].continue_threads,
            Some(false)
        );
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-reset-continue-threads");
    workspace.update_in(cx, |ws, _, cx| {
        assert!(ws
            .snapshot(cx)
            .project_defaults
            .get("/tmp/alpha")
            .is_none_or(|p| p.continue_threads.is_none()));
    });
}

#[gpui::test]
fn setting_sources_open_project_and_reset_only_this_preference(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    const ROW: &str = "desktop-settings-row-continue-threads";
    const SOURCE: &str = "settings-continue-threads-source";
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&OpenSettings, window, cx);
        ws.set_settings_section(super::super::SettingsSection::Maintenance, cx);
        ws.project_defaults
            .entry("/tmp/alpha".into())
            .or_default()
            .continue_threads = Some(true);
        let beta = ws.project_defaults.entry("/tmp/beta".into()).or_default();
        beta.continue_threads = Some(false);
        beta.snooze_limited = Some(true);
        ws.reveal_settings_row(ROW.into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, SOURCE);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "setting-source-project-/tmp/alpha");
    workspace.update_in(cx, |ws, w, _| {
        assert!(ws.first_override_project.is_focused(w))
    });
    cx.simulate_keystrokes("enter");
    workspace.update_in(cx, |ws, _, cx| {
        assert_eq!(ws.settings_project_scope, "/tmp/alpha");
        assert_eq!(ws.settings_open_dropdown(), None);
        assert_eq!(
            ws.snapshot(cx).project_defaults["/tmp/alpha"].continue_threads,
            Some(true)
        );
    });
    cx.run_until_parked();
    click_debug_selector(cx, SOURCE);
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, _| {
        assert_eq!(ws.settings_open_dropdown(), Some(ROW));
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, _| {
        assert!(ws.settings_visible());
        assert_eq!(ws.settings_open_dropdown(), None);
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, _| {
        assert_eq!(ws.settings_open_dropdown(), Some(ROW));
    });
    cx.simulate_keystrokes("escape");
    workspace.update_in(cx, |ws, w, cx| {
        assert!(ws.settings_visible());
        assert_eq!(ws.settings_open_dropdown(), None);
        ws.select_settings_option("settings-project-defaults-scope", "", w, cx);
        ws.reveal_settings_row(ROW.into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, SOURCE);
    cx.run_until_parked();
    click_debug_selector(cx, "setting-source-clear");
    workspace.update_in(cx, |ws, _, cx| {
        let saved = ws.snapshot(cx);
        assert!(!saved.project_defaults.contains_key("/tmp/alpha"));
        assert_eq!(saved.project_defaults["/tmp/beta"].continue_threads, None);
        assert_eq!(
            saved.project_defaults["/tmp/beta"].snooze_limited,
            Some(true)
        );
        assert!(ws.continue_threads("/tmp/beta"));
        assert!(ws.settings_visible());
        assert_eq!(ws.settings_open_dropdown(), None);
    });
}

#[gpui::test]
fn worktree_submodules_source_opens_advanced_project_and_resets_to_repo(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::logic::run_place::WorktreeSubmodules as Submodules;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1040.), px(820.)));
    let repo = bruhs_os::temp::tempdir().unwrap();
    std::fs::write(
        repo.path().join("bruhs.json"),
        r#"{"worktreeSubmodules":"top-level"}"#,
    )
    .unwrap();
    let path = super::super::role_settings_ui::project_value(repo.path().to_str().unwrap());
    let row = "desktop-settings-row-worktree-submodules";
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Worktrees, cx);
        ws.select_settings_option("settings-worktree-submodules", "inherit", w, cx);
        let project = ws.project_defaults.entry(path.to_owned()).or_default();
        project.submodules = Some(Submodules::None);
        project.start_from_remote = Some(true);
        ws.expand_settings_row(row);
        ws.reveal_settings_row(row.into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-worktree-submodules-source");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.settings_project_scope, path);
        assert!(ws.settings_advanced.contains("worktree-creation-advanced"));
        assert_eq!(ws.checkout_defaults.submodules, Some(Submodules::TopLevel));
    });
    click_debug_selector(cx, "settings-worktree-submodules-reset");
    workspace.update_in(cx, |ws, _, cx| {
        let saved = ws.snapshot(cx);
        assert_eq!(saved.project_defaults[path].submodules, None);
        assert_eq!(saved.project_defaults[path].start_from_remote, Some(true));
        assert_eq!(
            saved.worktree_prefs.unwrap().submodules,
            Submodules::FromProject
        );
    });
    std::fs::write(
        repo.path().join("bruhs.json"),
        r#"{"worktreeSubmodules":"recursive"}"#,
    )
    .unwrap();
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(ws.checkout_defaults.submodules, Some(Submodules::Recursive))
    });
}

#[gpui::test]
fn worktree_custom_after_off_keeps_cleanup_disabled_and_reset_restores_environment(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Worktrees, cx);
        ws.select_settings_option("settings-project-defaults-scope", "/tmp/alpha", w, cx);
        ws.cleanup_deleted_worktrees = true;
        ws.worktree_retention.inactive_days = Some(4);
        ws.select_settings_option("settings-worktree-cleanup-mode", "off", w, cx);
        ws.select_settings_option("settings-worktree-cleanup-mode", "custom", w, cx);
        let p = &ws.project_defaults["/tmp/alpha"];
        assert_eq!(p.cleanup_deleted_worktrees, Some(false));
        assert_eq!(p.worktree_retention.unwrap().inactive_days, None);
        ws.reveal_settings_row("settings-row-worktree-cleanup-mode".into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-worktree-cleanup-mode-reset");
    workspace.read_with(cx, |ws, _| {
        assert!(ws.cleanup_rules("/tmp/alpha").0);
        assert!(!ws.project_defaults.contains_key("/tmp/alpha"));
        assert_eq!(ws.worktree_retention.inactive_days, Some(4));
    });
}

#[gpui::test]
fn branch_prefix_source_resets_only_prefixes_across_projects(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Worktrees, cx);
        for (name, prefix) in [("/tmp/alpha", ""), ("/tmp/beta", "bruhs")] {
            let p = ws.project_defaults.entry(name.into()).or_default();
            p.branch_prefix = Some(prefix.into());
            p.branch_instructions = Some("Keep the issue ID.".into());
        }
        ws.reveal_settings_row("worktree-naming-prefix".into(), cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "worktree-naming-prefix-source");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "setting-source-project-/tmp/alpha");
    assert_rendered_bounds(cx, "setting-source-project-/tmp/beta");
    click_debug_selector(cx, "setting-source-clear");
    workspace.update_in(cx, |ws, _, cx| {
        for path in ["/tmp/alpha", "/tmp/beta"] {
            let saved = ws.snapshot(cx);
            assert_eq!(saved.project_defaults[path].branch_prefix, None);
            assert_eq!(
                saved.project_defaults[path].branch_instructions.as_deref(),
                Some("Keep the issue ID.")
            );
            assert_eq!(
                ws.effective_branch_naming(path).prefix,
                ws.branch_naming.prefix
            );
        }
    });
}

#[gpui::test]
fn worktree_submodule_defaults_preserve_existing_workspace_files(cx: &mut gpui::TestAppContext) {
    use super::launch::{init, launch};
    use bruhs_models::logic::run_place::WorktreeSubmodules;

    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let legacy = dir.path().join("existing.json");
    let mut upgrade = cx.clone();
    let (new, cx) = launch(cx, &dir.path().join("new.json"));
    let mut state = new.update_in(cx, |ws, _, cx| {
        assert_eq!(
            ws.worktree_prefs.submodules,
            WorktreeSubmodules::FromProject
        );
        serde_json::to_value(ws.snapshot(cx)).unwrap()
    });
    state.as_object_mut().unwrap().remove("worktree_prefs");
    std::fs::write(&legacy, serde_json::to_vec(&state).unwrap()).unwrap();
    let (upgraded, cx) = launch(&mut upgrade, &legacy);
    upgraded.read_with(cx, |ws, _| {
        assert_eq!(ws.worktree_prefs.submodules, WorktreeSubmodules::None);
    });
}

#[gpui::test]
fn new_thread_workspace_uses_scoped_defaults_and_preserves_draft_selection(
    cx: &mut gpui::TestAppContext,
) {
    use bruhs_models::logic::run_place::WorkspaceChoice::{Checkout, NewWorktree};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let repo = bruhs_os::temp::tempdir().unwrap();
    std::fs::write(
        repo.path().join("bruhs.json"),
        r#"{"defaultThreadEnvMode":"worktree"}"#,
    )
    .unwrap();
    let path = super::super::role_settings_ui::project_value(repo.path().to_str().unwrap());
    let id = "settings-new-thread-placement";
    let scope = "settings-project-defaults-scope";
    let (draft, sibling) = workspace.update_in(cx, |ws, w, cx| {
        ws.new_thread_in_project("Example".into(), path.into(), w, cx);
        let first = ws.active_thread().unwrap().chat.clone();
        ws.new_thread_in_project("Example".into(), path.into(), w, cx);
        (first, ws.active_thread().unwrap().chat.clone())
    });
    cx.run_until_parked();
    assert_eq!(
        sibling.read_with(cx, |chat, _| chat.run_choice),
        NewWorktree
    );
    draft.update(cx, |chat, cx| chat.choose_run_choice(Checkout, cx));
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, cx| {
        assert_eq!(ws.run_choice, None);
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Projects, cx);
        ws.select_settings_option(scope, "", w, cx);
        ws.select_settings_option(id, "checkout", w, cx);
        assert_eq!(sibling.read(cx).run_choice, Checkout);
        ws.select_settings_option(scope, path, w, cx);
        ws.select_settings_option(id, "new_worktree", w, cx);
        assert_eq!(sibling.read(cx).run_choice, NewWorktree);
        assert_eq!(draft.read(cx).run_choice, Checkout);
        let snapshot = ws.snapshot(cx);
        assert_eq!(snapshot.run_choice, "checkout");
        let saved = snapshot
            .threads
            .into_iter()
            .find(|t| draft.read(cx).thread_id.as_ref() == Some(&t.id))
            .unwrap();
        let loaded = Workspace::create_thread_from_persisted(
            saved,
            &ws.current_model,
            ws.permission_mode,
            w,
            cx,
        );
        ws.stamp_chat_run_prefs(&loaded.chat, cx);
        assert_eq!(loaded.chat.read(cx).run_choice, Checkout);
        assert_eq!(
            loaded
                .chat
                .read(cx)
                .draft_placement
                .as_ref()
                .unwrap()
                .choice,
            Checkout
        );
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, cx| {
        ws.select_settings_option(id, "inherit", w, cx);
        assert_eq!(sibling.read(cx).run_choice, Checkout);
        assert!(ws
            .project_defaults
            .get(path)
            .and_then(|p| p.placement)
            .is_none());
        ws.select_settings_option(scope, "", w, cx);
        ws.select_settings_option(id, "inherit", w, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        sibling.read_with(cx, |chat, _| chat.run_choice),
        NewWorktree
    );
    assert_eq!(draft.read_with(cx, |chat, _| chat.run_choice), Checkout);
    // Once placed, the same chip explicitly edits the default for future threads.
    draft.update(cx, |chat, cx| {
        chat.lock_place(None, None, cx);
        chat.choose_run_choice(Checkout, cx);
    });
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.project_defaults[path].placement, Some(Checkout));
        assert_eq!(ws.run_choice, None);
        assert_eq!(sibling.read(cx).run_choice, Checkout);
        assert_eq!(draft.read(cx).project_path, path);
        assert!(draft.read(cx).run_locked);
    });
}

#[gpui::test]
fn an_existing_environment_placement_survives_the_upgrade(cx: &mut gpui::TestAppContext) {
    use super::launch::{init, launch};
    use bruhs_models::logic::run_place::WorkspaceChoice;
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut upgrade = cx.clone();
    let (fresh, cx) = launch(cx, &dir.path().join("fresh.json"));
    let mut state = fresh.update_in(cx, |ws, _, cx| {
        assert!(ws.run_choice.is_none());
        serde_json::to_value(ws.snapshot(cx)).unwrap()
    });
    state["run_choice"] = "new_worktree".into();
    let path = dir.path().join("old.json");
    std::fs::write(&path, serde_json::to_vec(&state).unwrap()).unwrap();
    let (legacy, cx) = launch(&mut upgrade, &path);
    legacy.update_in(cx, |ws, _, cx| {
        assert_eq!(ws.run_choice, Some(WorkspaceChoice::NewWorktree));
        assert_eq!(ws.snapshot(cx).run_choice, "new_worktree");
    });
}

#[gpui::test]
fn default_model_automatic_prefers_a_ready_runtime_and_restores_an_explicit_model(
    cx: &mut gpui::TestAppContext,
) {
    use super::launch::{init, launch};
    use bruhs_core::agent::health::{ProviderHealth, Status};
    init(cx);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let mut restart = cx.clone();
    let (fresh, cx) = launch(cx, &path);
    let mut legacy = fresh.update_in(cx, |ws, window, cx| {
        assert!(ws.snapshot(cx).current_model.is_none());
        ws.thread_catalog = WriterCatalog::saved_model_metadata().into();
        ws.health_result = Some(vec![
            ProviderHealth::new(AgentProvider::Claude, Status::SignedOut),
            ProviderHealth::new(AgentProvider::Codex, Status::SignedIn),
        ]);
        ws.new_thread_in_project("Alpha".into(), "/tmp/alpha".into(), window, cx);
        assert_eq!(
            AgentProvider::for_model(&ws.active_thread().unwrap().chat.read(cx).model_id),
            AgentProvider::Codex
        );
        serde_json::to_value(ws.snapshot(cx)).unwrap()
    });
    legacy["current_model"] = "claude-sonnet-4-6".into();
    let path = dir.path().join("legacy.json");
    std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let (restored, cx) = launch(&mut restart, &path);
    restored.update_in(cx, |ws, w, cx| {
        assert!(ws.explicit_model);
        ws.health_result = Some(vec![ProviderHealth::new(
            AgentProvider::Codex,
            Status::SignedIn,
        )]);
        ws.new_general_thread(w, cx);
        assert_eq!(
            ws.active_thread().unwrap().chat.read(cx).model_id,
            "claude-sonnet-4-6"
        );
    });
}

#[gpui::test]
fn new_threads_use_the_last_model_to_start_a_turn(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    let chat = workspace.read_with(cx, |ws, _| ws.active_thread().unwrap().chat.clone());
    let original = workspace.read_with(cx, |ws, _| ws.current_model.clone());
    workspace.update(cx, |ws, cx| ws.set_current_model("gpt-5.5", cx));
    workspace.read_with(cx, |ws, _| assert_eq!(ws.current_model, original));
    chat.update(cx, |_, cx| {
        cx.emit(crate::views::chat::ChatViewEvent::TurnStarted {
            model_id: "gpt-5.5".into(),
            branch: None,
        });
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        assert_eq!(ws.snapshot(cx).current_model.as_deref(), Some("gpt-5.5"));
        ws.project_defaults
            .entry("/tmp/project".into())
            .or_default()
            .model = Some("sonnet".into());
        ws.new_thread_in_project("Project".into(), "/tmp/project".into(), window, cx);
        assert_eq!(
            ws.active_thread().unwrap().chat.read(cx).model_id,
            "gpt-5.5"
        );
    });
}

#[gpui::test]
fn settings_empty_project_list_opens_add_project_without_reassigning_the_thread(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::{PalettePickerPage, SettingsSection, TopLayer};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.threads.truncate(1);
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Projects, cx);
        assert!(ws.settings_project_options(cx).is_empty());
    });
    cx.run_until_parked();
    click_debug_selector(cx, "settings-add-project");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-project-picker-dialog");
    workspace.read_with(cx, |ws, _| {
        assert!(matches!(
            ws.top_layer,
            Some(TopLayer::ProjectPicker {
                palette_page: Some(PalettePickerPage::AddProject),
                thread: None,
                ..
            })
        ));
    });
}

#[gpui::test]
fn settings_task_and_source_scope_only_appear_with_a_choice(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.threads.truncate(1);
        ws.reactive_automations.update(cx, |panel, cx| {
            panel.show_snapshot_for_test(Default::default(), cx);
        });
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::ScheduledTasks, cx);
    });
    cx.run_until_parked();
    let scope = "settings-project-defaults-scope";
    assert_no_rendered_bounds(cx, scope);
    assert_rendered_bounds(cx, "reactive-New task");
    workspace.update(cx, |ws, cx| {
        ws.set_settings_section(SettingsSection::SourceControl, cx)
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, scope);
    assert_rendered_bounds(cx, "desktop-settings-row-auto-pull");
    workspace.update(cx, |ws, cx| {
        ws.project_defaults.entry("/tmp/alpha".into()).or_default();
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, scope);
    workspace.update(cx, |ws, cx| {
        ws.set_settings_section(SettingsSection::ScheduledTasks, cx)
    });
    cx.run_until_parked();
    click_debug_selector(cx, scope);
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-project-defaults-scope-option-/tmp/alpha");
}

#[gpui::test]
fn new_project_settings_search_opens_projects(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;

    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search.update(cx, |field, cx| {
            field.set_value("repository owner directory", w, cx)
        });
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(ws.settings_section, SettingsSection::Projects);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-project-start-folder");
    assert_rendered_bounds(cx, "desktop-settings-row-clone-host-folders");
}

#[gpui::test]
fn agent_notification_save_tracks_quiet_hours_and_reverted_switches(cx: &mut gpui::TestAppContext) {
    use bruhs_models::reactive::{QuietHours, ReactiveCommand, ReactiveSnapshot};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(1000.)));
    let mut snapshot = ReactiveSnapshot::default();
    snapshot.notification_settings.quiet_hours = Some(QuietHours {
        start: "22:00".into(),
        end: "07:00".into(),
        time_zone: "UTC".into(),
    });
    let panel = workspace.update_in(cx, |ws, w, cx| {
        ws.reactive_automations.update(cx, |panel, cx| {
            panel.show_snapshot_for_test(snapshot.clone(), cx)
        });
        ws.open_settings(&OpenSettings, w, cx);
        ws.reactive_automations.clone()
    });
    cx.run_until_parked();
    let save = "reactive-save-notifications";
    click_debug_selector(cx, "reactive-Updates");
    click_debug_selector(cx, "reactive-Updates");
    click_debug_selector(cx, save);
    panel.read_with(cx, |panel, _| assert!(panel.sent_for_test().is_empty()));
    click_debug_selector(cx, "settings-agent-notifications-Start-control");
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("21:30");
    cx.run_until_parked();
    snapshot.notification_settings.system_ask = true;
    panel.update(cx, |panel, cx| panel.show_snapshot_for_test(snapshot, cx));
    cx.run_until_parked();
    click_debug_selector(cx, save);
    panel.read_with(cx, |panel, _| {
        let [ReactiveCommand::SetNotificationSettings { settings }] = panel.sent_for_test() else {
            panic!("Expected one notification change");
        };
        assert_eq!(settings.quiet_hours.as_ref().unwrap().start, "21:30");
    });
}

#[gpui::test]
fn notifications_open_from_settings_search(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search
            .update(cx, |field, cx| field.set_value("Quiet hours", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(
            ws.settings_section,
            super::super::SettingsSection::Notifications
        );
        assert_eq!(ws.ui_language(), crate::views::language::Language::system());
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-settings-row-thread-notifications");
}

#[gpui::test]
fn settings_browser_labs_access_environments_and_devices_persist_across_relaunch(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        // Track 1: Browser recording & floating preview
        ws.set_settings_section(SettingsSection::Browser, cx);
        ws.select_settings_option("settings-browser-recording-frame-rate", "60", w, cx);
        let prefs = cx.default_global::<crate::views::browser_preferences::BrowserPreferences>();
        prefs.recording_show_key_presses = true;
        prefs.recording_show_mouse_presses = true;
        prefs.auto_show_floating_preview = false;
        let saved_browser = ws
            .snapshot(cx)
            .browser_preferences
            .expect("browser recording settings persisted");
        assert_eq!(saved_browser.effective_recording_frame_rate(), 60);
        assert!(saved_browser.recording_show_key_presses);
        assert!(saved_browser.recording_show_mouse_presses);
        assert!(!saved_browser.auto_show_floating_preview);
        assert_eq!(saved_browser.recording_preferences().frame_rate, 60);

        // Track 2: Labs + Access identity
        ws.set_settings_section(SettingsSection::Labs, cx);
        ws.labs_flags.guest_links = false;
        ws.labs_flags.simlock_hosts = true;
        ws.set_settings_section(SettingsSection::Access, cx);
        ws.select_settings_option("settings-environment-icon", "studio", w, cx);
        ws.access_preferences.require_device_approval = false;
        ws.access_preferences.hold_webhooks_while_offline = true;

        // Track 3: Connections load balancing & pull request sharing
        ws.set_settings_section(SettingsSection::Environments, cx);
        ws.environment_sharing.load_balancing_enabled = true;
        ws.environment_sharing.step_weight("local".into(), 50);
        ws.environment_sharing.pull_request_sharing = true;
        assert_eq!(ws.environment_sharing.weight_for("local"), 150);
        assert_eq!(
            ws.environment_sharing
                .select_weighted_target(&[("local", 0.5), ("remote", 0.6)])
                .as_deref(),
            Some("local")
        );

        // Track 4: Devices durable policy & Simlock source
        ws.set_settings_section(SettingsSection::Devices, cx);
        ws.select_settings_option("settings-device-policy", "persistent", w, cx);
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "device-add-simlock");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, w, cx| {
        ws.simlock_label_input
            .update(cx, |input, cx| input.set_value("Lab Studio", w, cx));
        ws.simlock_origin_input.update(cx, |input, cx| {
            input.set_value("https://gateway.example.ts.net:4700", w, cx)
        });
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "device-save-simlock");
    cx.run_until_parked();

    // Verify full snapshot JSON round-trips cleanly.
    let json = workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.device_preferences.simlock_hosts.len(), 1);
        assert_eq!(ws.device_preferences.simlock_hosts[0].label, "Lab Studio");
        serde_json::to_vec(&ws.snapshot(cx)).expect("serialize persisted state")
    });
    let restored: super::super::PersistedWorkspaceState =
        serde_json::from_slice(&json).expect("deserialize persisted state");
    assert_eq!(
        restored
            .browser_preferences
            .as_ref()
            .expect("browser prefs")
            .recording_frame_rate,
        60
    );
    assert!(!restored.labs_flags.guest_links);
    assert!(restored.labs_flags.simlock_hosts);
    assert_eq!(restored.access_preferences.environment_icon, "studio");
    assert!(!restored.access_preferences.require_device_approval);
    assert!(restored.access_preferences.hold_webhooks_while_offline);
    assert!(restored.environment_sharing.load_balancing_enabled);
    assert!(restored.environment_sharing.pull_request_sharing);
    assert_eq!(restored.device_preferences.policy.key(), "persistent");
    assert_eq!(restored.device_preferences.simlock_hosts.len(), 1);
}

#[gpui::test]
fn voice_picker_persists_a_preference_and_search_reveals_cleanup(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search
            .update(cx, |field, cx| field.set_value("test microphone", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(ws.settings_section, super::super::SettingsSection::Voice);
        ws.select_settings_option("settings-voice-microphone", "device:USB", w, cx);
        assert_eq!(
            ws.snapshot(cx)
                .dictation_prefs
                .unwrap()
                .ordered_microphones(),
            [Some("USB".into()), None]
        );
        ws.select_settings_option("settings-voice-microphone", "default", w, cx);
        assert_eq!(ws.dictation_prefs.ordered_microphones(), [None]);
        ws.settings_search
            .update(cx, |f, cx| f.set_value("Remove filler words", w, cx));
        ws.refresh_settings_search(cx);
        assert!(!ws.settings_search_results.is_empty());
        ws.open_settings_hit(0, w, cx);
        assert!(ws.settings_advanced.contains("voice-cleanup"));
    });
}

#[gpui::test]
fn voice_env_shared_favorites_builtin_presets_and_offline_webhooks(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);

        // Voice cross-environment transcription destination
        ws.set_settings_section(SettingsSection::Voice, cx);
        ws.select_settings_option("settings-voice-environment", "studio-host-1", w, cx);
        assert_eq!(
            ws.dictation_prefs.transcription_environment.as_deref(),
            Some("studio-host-1")
        );

        // Environments shared favorite models toggle
        ws.set_settings_section(SettingsSection::Environments, cx);
        assert!(ws.environment_sharing.share_favorite_models);
        ws.environment_sharing.share_favorite_models = false;
        ws.sync_linked_model_favorites(cx);

        // Scheduled tasks offline webhook toggle synced with Access
        ws.set_settings_section(SettingsSection::ScheduledTasks, cx);
        ws.access_preferences.hold_webhooks_while_offline = true;

        // Named built-in provider instance preset pre-populates command & config dir env var
        ws.set_settings_section(SettingsSection::Updates, cx);
        ws.open_provider_editor(None, w, cx);
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "acp-preset-claude");
    cx.run_until_parked();

    let json = workspace.read_with(cx, |ws, cx| {
        let (name, id, command, vars) = ws
            .provider_editor
            .as_ref()
            .expect("provider editor remains open after preset")
            .draft_summary(cx);
        assert_eq!(name, "Claude Work");
        assert_eq!(id, "claude-work");
        assert_eq!(command, "claude");
        assert!(vars.iter().any(|var| var == "CLAUDE_CONFIG_DIR"));
        serde_json::to_vec(&ws.snapshot(cx)).expect("serialize persisted state")
    });
    let restored: super::super::PersistedWorkspaceState =
        serde_json::from_slice(&json).expect("deserialize persisted state");
    let mut dictation = restored.dictation_prefs.expect("dictation prefs persisted");
    assert_eq!(
        dictation.transcription_environment.as_deref(),
        Some("studio-host-1")
    );
    assert!(!restored.environment_sharing.share_favorite_models);
    assert!(restored.access_preferences.hold_webhooks_while_offline);

    // Restoring dictation defaults clears remote transcription environment
    dictation.restore_defaults();
    assert!(dictation.transcription_environment.is_none());
}

#[gpui::test]
fn relay_simlock_and_guest_links_enforcement(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Access, cx);
        ws.access_preferences.publish_agent_activity = true;
        ws.access_preferences.preview_tunnel = false;
        ws.access_preferences.relay_url = "https://relay.bruhs.example".into();
        let relay = ws.access_preferences.to_relay_config();
        assert!(relay.enabled);
        assert!(relay.validate().is_ok());

        ws.set_settings_section(SettingsSection::Labs, cx);
        ws.labs_flags.guest_links = false;
        ws.sync_linked_labs_flags(cx);

        ws.set_settings_section(SettingsSection::Devices, cx);
        ws.select_settings_option("settings-device-policy", "off", w, cx);
        assert_eq!(
            ws.device_preferences.policy.to_wire(),
            bruhs_models::environment_parity::DeviceAccessPolicy::Off
        );
        cx.notify();
    });
    cx.run_until_parked();

    let json = workspace.read_with(cx, |ws, cx| {
        serde_json::to_vec(&ws.snapshot(cx)).expect("serialize state")
    });
    let restored: super::super::PersistedWorkspaceState =
        serde_json::from_slice(&json).expect("deserialize state");
    assert!(restored.access_preferences.publish_agent_activity);
    assert!(!restored.access_preferences.preview_tunnel);
    assert_eq!(
        restored.access_preferences.relay_url,
        "https://relay.bruhs.example"
    );
    assert!(!restored.labs_flags.guest_links);
    assert_eq!(restored.device_preferences.policy.key(), "off");
}

#[cfg(unix)]
#[gpui::test]
fn settings_providers_card_offers_inline_install_and_sign_in_actions(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::SettingsSection;
    use bruhs_core::agent::health::{ProviderHealth, Status};
    use std::os::unix::fs::PermissionsExt;

    cx.executor().allow_parking();
    let dir = bruhs_os::temp::tempdir().expect("fixture dir");
    let state = dir.path().join("signed-in");
    let script = dir.path().join("codex");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$1 $2\" in\n'--version ') echo 'codex 0.1.0' ;;\n'login status') if [ -f '{state}' ]; then echo 'Logged in using ChatGPT'; else echo 'Not logged in'; exit 1; fi ;;\n'login ') /usr/bin/touch '{state}' ;;\n*) exit 99 ;;\nesac\n",
            state = state.display(),
        ),
    )
    .expect("write codex fixture");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .expect("chmod codex fixture");

    let (workspace, visual, _, _) = thread_menu_workspace(cx);
    visual.simulate_resize(gpui::size(gpui::px(1200.0), gpui::px(900.0)));
    workspace.update_in(visual, |ws, w, cx| {
        cx.set_global(crate::views::chat::CodexProbe(Some(
            script.to_string_lossy().into_owned(),
        )));
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Updates, cx);
        ws.health_check = None;
        ws.health_result = Some(vec![
            ProviderHealth::new(AgentProvider::Claude, Status::SignedIn),
            ProviderHealth::new(AgentProvider::Codex, Status::NotInstalled),
            ProviderHealth::new(AgentProvider::Cursor, Status::NotInstalled),
            ProviderHealth::new(AgentProvider::Antigravity, Status::NotInstalled),
            ProviderHealth::new(AgentProvider::OpenCode, Status::Installed),
        ]);
        ws.sync_chat_provider_health(cx);
        cx.notify();
    });
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    for (name, logo) in [
        (
            "provider-health-name-claude",
            "desktop-provider-logo-claude",
        ),
        ("provider-health-name-codex", "desktop-provider-logo-codex"),
    ] {
        let name = rendered_bounds(visual, name);
        let logo = rendered_bounds(visual, logo);
        assert!(logo.right() < name.left());
        assert!((logo.center().y - name.center().y).abs() <= px(1.0));
    }

    assert!(visual.debug_bounds("provider-install-claude").is_none());
    assert!(visual.debug_bounds("provider-sign-in-claude").is_none());
    for (select, install, guide) in [
        (
            "provider-select-cursor",
            "provider-install-cursor",
            "provider-guide-cursor",
        ),
        (
            "provider-select-antigravity",
            "provider-install-antigravity",
            "provider-guide-antigravity",
        ),
    ] {
        click_debug_selector(visual, select);
        visual.run_until_parked();
        assert!(visual.debug_bounds(install).is_some());
        assert!(visual.debug_bounds(guide).is_some());
    }
    click_debug_selector(visual, "provider-select-codex");
    visual.run_until_parked();
    let install_codex = visual
        .debug_bounds("provider-install-codex")
        .expect("Install button for missing Codex");
    let guide_codex = visual
        .debug_bounds("provider-guide-codex")
        .expect("Install guide for missing Codex");
    assert!(guide_codex.right() < install_codex.left());
    assert!(visual.debug_bounds("provider-sign-in-cursor").is_none());
    assert!(visual.debug_bounds("provider-sign-in-opencode").is_none());

    // Clicking Install from Settings closes Settings and opens the prefilled terminal drawer.
    visual.simulate_click(install_codex.center(), gpui::Modifiers::default());
    visual.run_until_parked();
    workspace.read_with(visual, |ws, cx| {
        assert!(!ws.settings_visible());
        assert!(ws.terminal_drawer_open);
        assert!(ws.terminal_panel.read(cx).has_sessions());
    });

    // Return to Settings with Codex installed but signed out, and sign in inline.
    workspace.update_in(visual, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Updates, cx);
        ws.health_check = None;
        ws.health_result = Some(vec![
            ProviderHealth::new(AgentProvider::Claude, Status::SignedIn),
            ProviderHealth::new(AgentProvider::Codex, Status::SignedOut),
        ]);
        cx.notify();
    });
    visual.update(|window, _| window.refresh());
    visual.run_until_parked();

    let sign_in_codex = visual
        .debug_bounds("provider-sign-in-codex")
        .expect("Sign in button for signed-out Codex");
    visual.simulate_click(sign_in_codex.center(), gpui::Modifiers::default());

    for _ in 0..500 {
        visual.run_until_parked();
        let done = workspace.read_with(visual, |ws, cx| {
            !ws.provider_sign_in_pending.contains(&AgentProvider::Codex)
                && ws
                    .active_thread()
                    .is_some_and(|thread| thread.chat.read(cx).is_codex_authenticated())
        });
        if done {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    workspace.read_with(visual, |ws, cx| {
        assert!(!ws.provider_sign_in_pending.contains(&AgentProvider::Codex));
        assert!(
            ws.active_thread()
                .is_some_and(|thread| thread.chat.read(cx).is_codex_authenticated()),
            "open thread learns Codex sign-in from Settings"
        );
    });
}

#[gpui::test]
fn compact_providers_keep_the_selected_settings_in_view(cx: &mut gpui::TestAppContext) {
    use super::super::SettingsSection;
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(640.), px(480.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(SettingsSection::Updates, cx);
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "provider-select-claude");
    assert_no_rendered_bounds(cx, "desktop-role");
    click_debug_selector(cx, "settings-provider-picker");
    cx.run_until_parked();
    click_debug_selector(cx, "settings-provider-picker-option-codex");
    cx.run_until_parked();
    assert!(rendered_bounds(cx, "settings-health-codex").bottom() < px(440.));
    assert_no_rendered_bounds(cx, "settings-health-claude");
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "settings-provider-picker");
    assert_rendered_bounds(cx, "provider-select-codex");
    assert_rendered_bounds(cx, "settings-health-codex");
    click_debug_selector(cx, "desktop-settings-role-new");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-role");
    cx.simulate_input("Writer");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| assert_eq!(ws.roles.roles[0].name, "Writer"));
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn browser_profile_name_submits_on_enter_and_clears_stale_errors(cx: &mut gpui::TestAppContext) {
    use crate::views::browser_preferences::BrowserPreferences;
    if !objc2::available!(macos = 14.0) {
        return;
    }
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.set_settings_section(super::super::SettingsSection::Browser, cx);
    });
    cx.run_until_parked();
    click_debug_selector(cx, "browser-add-profile");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "browser-profile-error");
    click_debug_selector(cx, "browser-profile-name");
    cx.simulate_input("Work");
    press_key(cx, "enter");
    cx.run_until_parked();
    workspace.read_with(cx, |_, cx| {
        let prefs = BrowserPreferences::get(cx);
        assert_eq!(prefs.profiles.len(), 1);
        assert_eq!(prefs.profiles[0].name, "Work");
    });
    cx.simulate_input("work");
    press_key(cx, "enter");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "browser-profile-error");
    cx.simulate_input(" 2");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "browser-profile-error");
    click_debug_selector(cx, "browser-add-profile");
    cx.run_until_parked();
    workspace.read_with(cx, |_, cx| {
        assert_eq!(BrowserPreferences::get(cx).profiles.len(), 2)
    });
}

#[gpui::test]
fn devices_separate_local_access_from_simlock_settings(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, w, cx| {
        ws.open_settings(&OpenSettings, w, cx);
        ws.settings_search
            .update(cx, |field, cx| field.set_value("Android emulator", w, cx));
        ws.refresh_settings_search(cx);
        ws.open_settings_hit(0, w, cx);
        assert_eq!(ws.settings_section, super::super::SettingsSection::Devices);
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-agent-device-access");
    assert_rendered_bounds(cx, "device-settings-scan");
    assert_no_rendered_bounds(cx, "settings-device-sources");
    assert_no_rendered_bounds(cx, "settings-row-device-policy");
    workspace.update(cx, |ws, cx| {
        ws.labs_flags.simlock_hosts = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "settings-row-device-policy");
    assert_rendered_bounds(cx, "device-add-simlock");
}

#[gpui::test]
fn agenda_peel_project_delete_and_checkout_match_shipping_state(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    let dir = bruhs_os::temp::tempdir().unwrap();
    let folder = DesktopProjectLocation {
        path: dir.path().to_string_lossy().into_owned(),
        name: "Example".to_owned(),
    };
    let (state, personal) = workspace.update_in(cx, |ws, _, cx| {
        ws.active_view = AppView::Tasks;
        ws.remember_project(folder.clone(), cx);
        ws.create_project(cx);
        let personal = ws.selected_project_id.clone().unwrap();
        let linked = ws
            .project_list
            .project_id(&folder.path)
            .unwrap()
            .to_string();
        ws.work_items.clear();
        for (id, project_id, status) in [
            ("keep", linked, DesktopWorkItemStatus::Todo),
            ("closed", personal.clone(), DesktopWorkItemStatus::Done),
            ("open", personal.clone(), DesktopWorkItemStatus::Todo),
        ] {
            ws.work_items.push(DesktopWorkItem {
                source: None,
                id: id.into(),
                project_id: Some(project_id),
                title: id.into(),
                description: None,
                status,
                priority: DesktopPriority::Medium,
                due_date: (id == "keep").then(|| "2028-01-31".into()),
                planning: WorkItemPlanning::default(),
                updated_at: EpochMs::UNIX_EPOCH,
            });
        }
        ws.selected_work_item_id = None;
        cx.notify();
        (ws.snapshot(cx), personal)
    });
    cx.run_until_parked();
    let source = dir.path().join("shipping.json");
    let copy = dir.path().join("peel.json");
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
    let original = std::fs::read(&source).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    let key = u64::try_from(
        state
            .projects
            .iter()
            .position(|p| p.id == personal)
            .unwrap(),
    )
    .unwrap();
    assert!(ui.input("task-projects", Input::Open(key)));
    for cancel in [true, false] {
        hover_debug_selector(cx, project_row_debug_selector(&personal));
        cx.run_until_parked();
        click_debug_selector(cx, project_delete_debug_selector(&personal));
        cx.run_until_parked();
        assert_rendered_bounds(cx, "desktop-project-delete-prompt");
        assert!(ui.input("task-projects", Input::ContextMenu(key, "delete-project")));
        let prompt = workspace.read_with(cx, |ws, _| {
            assert_eq!(ws.project_delete_confirm_id(), Some(personal.as_str()));
            project_delete_prompt(
                &ws.projects.iter().find(|p| p.id == personal).unwrap().name,
                super::super::tasks_ui::project_task_count(&ws.work_items, &personal),
            )
        });
        assert_eq!(ui.node("remove-prompt").unwrap().control.name(), prompt);
        let (selector, action) = if cancel {
            ("desktop-project-delete-cancel", "remove-cancel")
        } else {
            ("desktop-project-delete-confirm", "remove-confirm")
        };
        click_debug_selector(cx, selector);
        cx.run_until_parked();
        assert!(ui.input(action, Input::Activate));
        assert_eq!(
            ui.node("tasks-heading").unwrap().control.name(),
            workspace.read_with(cx, |ws, _| ws
                .projects
                .iter()
                .find(|p| Some(&p.id) == ws.selected_project_id.as_ref())
                .map_or("All tasks".to_owned(), |p| p.name.clone()))
        );
    }
    click_debug_selector(cx, "desktop-choose-workspace-project");
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        ws.apply_thread_project(Some(folder.clone()), window, cx)
    });
    cx.run_until_parked();
    assert!(ui.input("task-folder", Input::Activate));
    assert!(ui.input("project-filter", Input::Edit(folder.path.clone())));
    assert!(ui.input("project-filter", Input::Activate));
    workspace.update_in(cx, |ws, window, cx| {
        ws.select_work_item_by_id("keep", window, cx)
    });
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-task-detail-title-input");
    assert_rendered_bounds(cx, "desktop-task-detail-description-input");
    let title = "Updated 🍊";
    let description = "First line\n東京";
    let due = "2028-02-29";
    click_debug_selector(cx, "desktop-task-detail-due-picker");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-date-picker-next");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-date-picker-day-2028-02-29");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-date-picker-popover");
    workspace.update_in(cx, |ws, _, cx| {
        ws.update_selected_work_item_title(title.into(), cx);
        ws.update_selected_work_item_description(description.into(), cx);
        ws.update_work_item_priority("keep", DesktopPriority::High, cx);
        ws.cycle_selected_work_item_estimate(cx);
        ws.cycle_selected_work_item_recurrence(cx);
        ws.update_selected_work_item_planning_text(true, "Release".into(), cx);
        ws.update_selected_work_item_planning_text(false, "QA".into(), cx);
    });
    cx.run_until_parked();
    assert!(ui.input("task-list", Input::Open(0)));
    assert!(ui.input("task-detail-title", Input::Edit(title.into())));
    assert!(ui.input("task-body", Input::Edit(description.into())));
    assert!(ui.input("task-detail-due-picker", Input::Activate));
    assert!(ui.input("next-month", Input::Activate));
    assert!(ui.input("day-29", Input::Activate));
    assert!(ui.input("task-detail-high", Input::Activate));
    assert!(ui.input("task-estimate", Input::Activate));
    assert!(ui.input("task-repeat", Input::Activate));
    assert!(ui.input("task-cycle", Input::Edit("Release".into())));
    assert!(ui.input("task-waiting-on", Input::Edit("QA".into())));
    let (open, waiting) = workspace.read_with(cx, |ws, _| {
        (
            ws.open_task_counts().0,
            ws.task_view_count(super::super::tasks_sidebar_ui::TaskView::WaitingOn),
        )
    });
    assert_eq!((open, waiting), (1, 1));
    for (key, expected) in [("task-all", open), ("task-waiting", waiting)] {
        let actual = ui
            .node(key)
            .unwrap()
            .control
            .name()
            .split_whitespace()
            .next_back()
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert_eq!(actual, expected, "{key}");
    }
    drop(ui);
    let saved = super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    assert_eq!(saved.work_items.len(), 1);
    assert_eq!(reference.work_items.len(), 1);
    let a = &saved.work_items[0];
    let b = &reference.work_items[0];
    assert_eq!(a.title, title);
    assert_eq!(a.title, b.title);
    assert_eq!(a.description, b.description);
    assert_eq!(a.priority, b.priority);
    assert_eq!(a.due_date.as_deref(), Some(due));
    assert_eq!(a.due_date, b.due_date);
    assert_eq!(a.planning, b.planning);
    assert_eq!(saved.work_items[0].id, reference.work_items[0].id);
    assert_eq!(saved.selected_project_id, saved.work_items[0].project_id);
    assert_eq!(saved.selected_project_id, reference.selected_project_id);
    assert_eq!(
        saved.active_project.unwrap().path,
        reference.active_project.unwrap().path
    );
    assert_eq!(
        saved.projects.iter().map(|p| &p.id).collect::<Vec<_>>(),
        reference.projects.iter().map(|p| &p.id).collect::<Vec<_>>()
    );
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn agenda_peel_board_drag_matches_shipping_repeating_task(cx: &mut gpui::TestAppContext) {
    use peel::{Input, RowPointer, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    let state = workspace.update_in(cx, |ws, _, cx| {
        ws.active_view = AppView::Tasks;
        ws.task_view_mode = DesktopTaskViewMode::Board;
        ws.selected_project_id = None;
        ws.selected_work_item_id = None;
        ws.work_items = vec![DesktopWorkItem {
            id: "daily".into(),
            title: "Review".into(),
            description: None,
            source: None,
            project_id: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::High,
            due_date: Some("2028-01-31".into()),
            planning: WorkItemPlanning {
                recurrence: Some(bruhs_models::RecurrenceRule::Daily),
                ..Default::default()
            },
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        cx.notify();
        ws.snapshot(cx)
    });
    cx.run_until_parked();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("board.json");
    let copy = dir.path().join("copy.json");
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));

    let from = rendered_bounds(cx, task_card_debug_selector("daily")).center();
    let to = rendered_bounds(
        cx,
        task_board_column_debug_selector(DesktopWorkItemStatus::Done),
    );
    let end = gpui::point(to.center().x, to.top() + px(15.));
    let left = gpui::MouseButton::Left;
    cx.simulate_mouse_down(from, left, gpui::Modifiers::default());
    for p in [gpui::point(from.x + px(18.), from.y), end] {
        cx.simulate_mouse_move(p, Some(left), gpui::Modifiers::default());
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(end, left, gpui::Modifiers::default());
    cx.run_until_parked();
    let reference = workspace.read_with(cx, |ws, cx| {
        assert!(ws.selected_work_item_id.is_none());
        assert_eq!(ws.work_items.len(), 1);
        assert_eq!(ws.work_items[0].status, DesktopWorkItemStatus::Done);
        ws.snapshot(cx)
    });
    let a = ui.node("board-todo").unwrap().bounds;
    let b = ui.node("board-done-title").unwrap().bounds;
    assert!(ui.row_pointer(RowPointer::Press("board-todo", 0, a.x + 48., a.y + 10.)));
    assert!(ui.row_pointer(RowPointer::Move(b.x + 30., b.y + 10.)));
    assert!(ui.row_pointer(RowPointer::Release(b.x + 30., b.y + 10.)));
    assert_eq!(ui.node("board-done").unwrap().selected, None);
    assert!(ui.node("task-body").is_none());
    drop(ui);
    let saved = super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert_eq!(saved.work_items.len(), 1);
    let a = &saved.work_items[0];
    let b = &reference.work_items[0];
    assert_eq!(a.id, b.id);
    assert_eq!(a.status, b.status);
    assert_eq!(a.planning, b.planning);
    assert_eq!(a.due_date, b.due_date);
    assert!(a.updated_at > EpochMs::UNIX_EPOCH);
}

#[gpui::test]
fn agenda_find_time_matches_shipping_slot_and_task_link(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    let state = workspace.update_in(cx, |ws, _, cx| {
        ws.active_view = AppView::Calendar;
        ws.calendar_rail_hidden = false;
        ws.calendar_events.clear();
        let day = bruhs_ui::calendar::now().date() + bruhs_ui::calendar::Span::days(3);
        let rule = &mut ws.scheduling_preferences.availability[0];
        rule.weekdays = vec![u8::try_from(day.weekday().num_days_from_sunday()).unwrap()];
        rule.start_minute = 8 * 60;
        rule.end_minute = 9 * 60;
        ws.work_items = vec![DesktopWorkItem {
            id: "review".into(),
            title: "Draft review".into(),
            description: None,
            source: None,
            project_id: None,
            status: DesktopWorkItemStatus::Todo,
            priority: DesktopPriority::High,
            due_date: None,
            planning: WorkItemPlanning {
                estimate_minutes: Some(10),
                ..Default::default()
            },
            updated_at: EpochMs::UNIX_EPOCH,
        }];
        cx.notify();
        ws.snapshot(cx)
    });
    cx.run_until_parked();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    super::super::write_desktop_state_atomically(&source, &state, 1).unwrap();
    let original = std::fs::read(&source).unwrap();
    workspace.update_in(cx, |ws, _, cx| ws.adjust_availability(true, 30, cx));
    cx.run_until_parked();
    click_debug_selector(
        cx,
        leaked_debug_selector(format!(
            "desktop-calendar-rail-task-find-{}",
            super::super::element_key("review")
        )),
    );
    cx.run_until_parked();
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    assert_eq!(reference.calendar_events.len(), 1);
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("availability-start-plus", Input::Activate));
    assert!(ui.input("calendar-find-0", Input::Activate));
    assert!(ui.node("calendar-rail-empty").is_some());
    drop(ui);
    let saved = super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    for result in [&reference, &saved] {
        assert_eq!(
            result.scheduling_preferences.availability[0].start_minute,
            510
        );
        assert_eq!(result.calendar_events.len(), 1);
        let event = &result.calendar_events[0];
        let task = &result.work_items[0];
        assert_eq!(
            task.planning.time_block_event_ids,
            std::slice::from_ref(&event.id)
        );
        assert_eq!(task.status, DesktopWorkItemStatus::Todo);
        assert!(task.updated_at > EpochMs::UNIX_EPOCH);
        assert_eq!(
            event.end_at_ms.unwrap() - event.start_at_ms.unwrap(),
            900_000
        );
    }
    let a = &reference.calendar_events[0];
    let b = &saved.calendar_events[0];
    assert_eq!(
        (&a.title, &a.notes, &a.color, a.all_day),
        (&b.title, &b.notes, &b.color, b.all_day)
    );
    assert_eq!((a.start_at_ms, a.end_at_ms), (b.start_at_ms, b.end_at_ms));
    assert_eq!((&a.start_at, &a.end_at), (&b.start_at, &b.end_at));
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[gpui::test]
fn agenda_booking_matches_the_shipping_calendar_and_buffers(cx: &mut gpui::TestAppContext) {
    use peel::{Input, Session};
    let (workspace, cx, _, _) = thread_menu_workspace(cx);
    cx.simulate_resize(gpui::size(px(1280.), px(900.)));
    let snapshot = workspace.update_in(cx, |ws, _, cx| {
        ws.active_view = AppView::Calendar;
        ws.calendar_rail_hidden = false;
        ws.work_items.clear();
        ws.calendar_events.clear();
        let mut link = bruhs_models::SchedulingLink::new("Intro", 30);
        link.buffer_before_minutes = 10;
        link.buffer_after_minutes = 5;
        let day = bruhs_ui::calendar::now().date() + bruhs_ui::calendar::Span::days(3);
        ws.scheduling_preferences.availability[0].weekdays =
            vec![u8::try_from(day.weekday().num_days_from_sunday()).unwrap()];
        ws.scheduling_preferences.links = vec![link];
        cx.notify();
        ws.snapshot(cx)
    });
    cx.run_until_parked();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("original");
    let copy = dir.path().join("copy");
    super::super::write_desktop_state_atomically(&source, &snapshot, 1).unwrap();
    let original = std::fs::read(&source).unwrap();
    click_debug_selector(cx, "desktop-scheduling-link-open-0");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-booking-page");
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("booking-links", Input::Open(0)));
    assert!(ui.node("apps").is_none());
    assert_eq!(ui.take_focus(), Some("booking-name"));
    for width in [600u16, 640] {
        cx.simulate_resize(gpui::size(px(f32::from(width)), px(900.)));
        cx.run_until_parked();
        ui.resize(f64::from(width), 900.);
        let side_by_side = rendered_bounds(cx, "desktop-booking-slot-0").top()
            == rendered_bounds(cx, "desktop-booking-slot-1").top();
        assert_eq!(side_by_side, width == 640);
        assert_eq!(
            ui.node("booking-slot-0").unwrap().bounds.y
                == ui.node("booking-slot-1").unwrap().bounds.y,
            side_by_side
        );
    }
    workspace.update_in(cx, |ws, window, cx| {
        ws.booking
            .name
            .update(cx, |input, cx| input.set_value("Ada", window, cx));
    });
    click_debug_selector(cx, "desktop-booking-slot-0");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-booking-status");
    assert!(ui.input("booking-name", Input::Edit("Ada".into())));
    assert!(ui.input("booking-slot-0", Input::Activate));
    assert!(ui.node("booking-slot-0").is_none());
    drop(ui);
    let reference = workspace.read_with(cx, |ws, cx| ws.snapshot(cx));
    let saved = super::super::load_desktop_state_from_path(&copy)
        .unwrap()
        .unwrap();
    assert_eq!(saved.calendar_events.len(), 1);
    let a = &saved.calendar_events[0];
    let b = &reference.calendar_events[0];
    assert_eq!(a.title, "Intro, Ada");
    assert_eq!(
        (&a.title, &a.color, &a.notes),
        (&b.title, &b.color, &b.notes)
    );
    assert_eq!((a.start_at_ms, a.end_at_ms), (b.start_at_ms, b.end_at_ms));
    assert_eq!(a.end_at_ms.unwrap() - a.start_at_ms.unwrap(), 45 * 60_000);
    assert_eq!(std::fs::read(&source).unwrap(), original);
}
