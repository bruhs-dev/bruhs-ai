use super::*;

#[gpui::test]
fn desktop_thread_menu_disables_regeneration_only_while_the_title_is_pending(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, _, id) = thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, _, cx| {
        ws.text_generation_model = Some("local".into());
        ws.sidebar_working_open = true;
        let thread = ws.threads.iter().find(|t| t.id == id).unwrap();
        thread.chat.update(cx, |chat, cx| {
            chat.thread_title = "Previous title".into();
            chat.messages = vec![crate::views::chat::Message::user("Repair radar imports")];
            chat.is_streaming = true;
            cx.notify();
        });
        ws.title_requests.insert(
            id.clone(),
            super::super::thread_titles::PendingTitle::new(1, "Previous title".into(), None),
        );
        cx.notify();
    });
    cx.run_until_parked();
    open_thread_menu_by_pointer(cx, &id);
    click_debug_selector(cx, "desktop-thread-menu-regenerate");
    workspace.update_in(cx, |ws, _, cx| {
        assert_eq!(ws.thread_menu_id.as_ref(), Some(&id));
        assert!(ws.title_requests.remove(&id).is_some());
        cx.notify();
    });
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-menu-regenerate");
    workspace.update_in(cx, |ws, _, cx| {
        assert!(ws.thread_menu_id.is_none());
        let thread = ws.threads.iter().find(|t| t.id == id).unwrap();
        assert_eq!(thread.chat.read(cx).thread_title, "Repair radar imports");
    });
}

/// The card's "…" menu opens under the button that opened it (web: the
/// button's left edge, 4 px below it), and Escape closes it again.
#[gpui::test]
fn desktop_thread_menu_should_open_under_its_trigger_like_web(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, general_id, code_id) = thread_menu_workspace(cx);
    workspace.update_in(cx, |workspace, window, cx| {
        let input = workspace.threads[0].chat.read(cx).input_state.clone();
        input.update(cx, |input, cx| input.set_value("Unsaved draft", window, cx));
    });
    for id in [&general_id, &code_id] {
        open_thread_menu_by_pointer(cx, id);
        workspace.update_in(cx, |workspace, _window, _cx| {
            assert_eq!(workspace.thread_menu_id.as_deref(), Some(id.as_str()));
        });
        let trigger = rendered_bounds(cx, thread_actions_debug_selector(id));
        let menu = rendered_bounds(cx, "desktop-thread-menu");
        assert_eq!(
            menu.origin,
            gpui::point(trigger.left(), trigger.bottom() + gpui::px(4.0)),
            "the menu should hang 4 px under its trigger ({trigger:?}), not {menu:?}"
        );
        assert_no_rendered_bounds(cx, "desktop-thread-menu-hour");
        assert_no_rendered_bounds(cx, "desktop-thread-menu-custom");
        assert_no_rendered_bounds(cx, "desktop-thread-menu-wake");
        let mut rows = vec![
            "desktop-thread-menu-pin",
            "desktop-thread-menu-settle",
            "desktop-thread-menu-snooze",
            "desktop-thread-menu-rename",
            "desktop-thread-menu-regenerate",
        ];
        if id == &general_id {
            rows.push("desktop-thread-menu-discard");
            assert_no_rendered_bounds(cx, "desktop-thread-menu-project-settings");
        } else {
            rows.push("desktop-thread-menu-project-settings");
            assert_no_rendered_bounds(cx, "desktop-thread-menu-discard");
        }
        rows.extend(["desktop-thread-menu-archive", "desktop-thread-menu-delete"]);
        let tops: Vec<_> = rows
            .into_iter()
            .map(|selector| rendered_bounds(cx, selector).top())
            .collect();
        assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        workspace.update_in(cx, |workspace, _window, _cx| {
            assert_eq!(workspace.thread_menu_id, None, "Escape closes the menu");
        });
        assert_no_rendered_bounds(cx, "desktop-thread-menu");
    }
}

#[gpui::test]
fn sidebar_new_thread_shows_a_tooltip_on_hover(cx: &mut gpui::TestAppContext) {
    let (_workspace, cx, _, _) = thread_menu_workspace(cx);
    hover_debug_selector(cx, "desktop-sidebar-new-thread");
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    cx.run_until_parked();
    assert_rendered_bounds(cx, "tooltip-bubble");

    hover_debug_selector(cx, "desktop-sidebar-search");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "tooltip-bubble");
}

/// The sidebar follows the shared size scale (docs/ui-standards.md):
/// 32px controls and menu rows, 24px card actions.
#[gpui::test]
fn desktop_sidebar_should_use_the_shared_size_scale(cx: &mut gpui::TestAppContext) {
    let (_workspace, cx, general_id, _code_id) = thread_menu_workspace(cx);
    let control = gpui::size(gpui::px(theme::CONTROL_PX), gpui::px(theme::CONTROL_PX));
    assert_eq!(
        rendered_bounds(cx, "desktop-sidebar-search").size.height,
        gpui::px(theme::CONTROL_PX)
    );
    for button in ["desktop-sidebar-new-project", "desktop-sidebar-new-thread"] {
        assert_eq!(rendered_bounds(cx, button).size, control, "{button}");
    }
    open_thread_menu_by_pointer(cx, &general_id);
    assert_eq!(
        rendered_bounds(cx, thread_actions_debug_selector(&general_id)).size,
        gpui::size(
            gpui::px(theme::CONTROL_XS_PX),
            gpui::px(theme::CONTROL_XS_PX)
        )
    );
    for row in [
        "desktop-thread-menu-pin",
        "desktop-thread-menu-settle",
        "desktop-thread-menu-snooze",
        "desktop-thread-menu-regenerate",
    ] {
        assert_eq!(
            rendered_bounds(cx, row).size.height,
            gpui::px(theme::CONTROL_PX),
            "{row}"
        );
    }
}

/// Keyboard: the menu takes focus, arrows move through it, Escape hands
/// focus back to "…", Tab moves on from it, and Enter runs an item. A click
/// outside closes it without reaching what is underneath.
#[gpui::test]
fn desktop_thread_menu_should_keep_focus_and_dismiss_like_a_menu(cx: &mut gpui::TestAppContext) {
    let (workspace, cx, general_id, code_id) = thread_menu_workspace(cx);
    let entity = workspace.update_in(cx, |workspace, _window, _cx| {
        workspace.threads[0].chat.entity_id()
    });
    // The focused item's slot: Pin 0, Settle 1, Wake 2, In 1 hour 3, Later
    // today 4, Tomorrow 5, Next week 6, Regenerate title 7, Discard draft 8,
    // Custom… 9, Archive 10, Delete 11.
    let item_focused = |workspace: &Entity<Workspace>, cx: &mut gpui::VisualTestContext| {
        workspace.update_in(cx, |workspace, window, _cx| {
            workspace
                .thread_menu_items
                .iter()
                .position(|handle| handle.is_focused(window))
        })
    };
    // Which of the card's targets has focus: card 0, "…" 1.
    let row_focused = |workspace: &Entity<Workspace>, cx: &mut gpui::VisualTestContext| {
        workspace.update_in(cx, |workspace, window, _cx| {
            workspace
                .sidebar_viewport
                .borrow()
                .row_targets(entity)
                .expect("the card is listed")
                .iter()
                .position(|handle| handle.is_focused(window))
        })
    };

    workspace.update_in(cx, |workspace, window, cx| {
        workspace
            .sidebar_viewport
            .borrow()
            .row_targets(entity)
            .expect("the card is listed")[0]
            .focus(window, cx);
    });
    press_key(cx, "shift-f10");
    assert_eq!(
        workspace.read_with(cx, |workspace, _| workspace.thread_menu_id.clone()),
        Some(general_id.clone())
    );
    assert_eq!(item_focused(&workspace, cx), Some(0), "Pin takes focus");
    cx.simulate_keystrokes("down");
    assert_eq!(item_focused(&workspace, cx), Some(1));
    cx.simulate_keystrokes("up up");
    assert_eq!(
        item_focused(&workspace, cx),
        Some(11),
        "Up from Pin reaches Delete, the last row"
    );
    cx.simulate_keystrokes("up");
    assert_eq!(
        item_focused(&workspace, cx),
        Some(10),
        "Archive is above it"
    );
    cx.simulate_keystrokes("home");
    assert_eq!(item_focused(&workspace, cx), Some(0));
    cx.simulate_keystrokes("end");
    assert_eq!(item_focused(&workspace, cx), Some(11));

    cx.simulate_keystrokes("escape");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.thread_menu_id, None, "Escape closes the menu");
    });
    assert_eq!(row_focused(&workspace, cx), Some(1), "Escape returns to …");

    // Enter on the focused button opens the menu; Tab closes it and moves
    // on past the card, Shift+Tab back to the card.
    press_key(cx, "enter");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.thread_menu_id.as_deref(),
            Some(general_id.as_str())
        );
    });
    assert_eq!(item_focused(&workspace, cx), Some(0));
    press_key(cx, "tab");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.thread_menu_id, None, "Tab closes the menu");
    });
    assert_eq!(row_focused(&workspace, cx), None, "Tab moves on from …");
    open_thread_menu_by_pointer(cx, &general_id);
    press_key(cx, "shift-tab");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.thread_menu_id, None);
    });
    assert_eq!(row_focused(&workspace, cx), Some(0), "Shift+Tab moves back");

    // Enter on Pin pins and hands focus back to "…".
    open_thread_menu_by_pointer(cx, &general_id);
    press_key(cx, "enter");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.thread_menu_id, None);
        assert!(workspace.threads[0].pinned, "Enter on Pin pins the thread");
    });
    assert_eq!(row_focused(&workspace, cx), Some(1), "focus returns to …");

    // Settle moves the card into the Settled fold. Wherever focus lands,
    // workspace shortcuts keep working.
    open_thread_menu_by_pointer(cx, &general_id);
    cx.simulate_keystrokes("down");
    press_key(cx, "enter");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.thread_menu_id, None);
        assert!(workspace.threads[0].settled, "Enter on Settle settles it");
    });
    cx.simulate_keystrokes("cmd-k");
    assert_rendered_bounds(cx, "desktop-command-bar");
    cx.simulate_keystrokes("escape");
    assert_no_rendered_bounds(cx, "desktop-command-bar");

    // A shortcut that opens another surface closes the menu and its
    // backdrop, so neither sits above the command bar.
    open_thread_menu_by_pointer(cx, &code_id);
    cx.simulate_keystrokes("cmd-k");
    assert_rendered_bounds(cx, "desktop-command-bar");
    assert_no_rendered_bounds(cx, "desktop-thread-menu");
    assert_no_rendered_bounds(cx, "desktop-thread-menu-backdrop");
    cx.simulate_keystrokes("escape");

    // A click outside lands on the backdrop: the menu closes and the button
    // under the pointer (new thread) does not run.
    open_thread_menu_by_pointer(cx, &code_id);
    assert_rendered_bounds(cx, "desktop-thread-menu-backdrop");
    let threads_before = workspace.update_in(cx, |workspace, _window, _cx| workspace.threads.len());
    click_debug_selector(cx, "desktop-sidebar-new-thread");
    cx.run_until_parked();
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(
            workspace.thread_menu_id, None,
            "the backdrop closes the menu"
        );
        assert!(!workspace.project_picker_visible());
        assert_eq!(
            workspace.threads.len(),
            threads_before,
            "the click does not reach the button under the backdrop"
        );
    });
    assert_no_rendered_bounds(cx, "desktop-thread-menu-backdrop");

    // A menu whose card goes away (here ⌘B hides the sidebar) takes its
    // backdrop along, so no invisible layer swallows the next click.
    let active_before = workspace.read_with(cx, |workspace, _| workspace.active_thread_id.clone());
    let row = cx
        .debug_bounds(thread_row_debug_selector(&code_id))
        .expect("second thread row is visible");
    cx.simulate_event(gpui::MouseDownEvent {
        button: gpui::MouseButton::Right,
        position: row.center(),
        modifiers: gpui::Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
    workspace.read_with(cx, |workspace, _| {
        assert_eq!(workspace.thread_menu_id.as_deref(), Some(code_id.as_str()));
        assert_eq!(workspace.active_thread_id, active_before);
    });
    assert_rendered_bounds(cx, "desktop-thread-menu-backdrop");
    workspace.update_in(cx, |workspace, _window, cx| {
        workspace.sidebar_visible = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-thread-menu-backdrop");
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.thread_menu_id, None);
    });
}

#[gpui::test]
fn desktop_thread_menu_snooze_returns_to_parent_and_applies_to_clicked_thread(
    cx: &mut gpui::TestAppContext,
) {
    let (workspace, cx, active, target) = thread_menu_workspace(cx);
    open_thread_menu_by_right_click(cx, &target);
    cx.simulate_keystrokes("down down");
    let snooze_focus = workspace.update_in(cx, |_, window, cx| window.focused(cx).unwrap());

    for (open, back) in [("right", "left"), ("enter", "escape"), ("enter", "click")] {
        press_key(cx, open);
        assert_no_rendered_bounds(cx, "desktop-thread-menu-pin");
        let tops = [
            "desktop-thread-menu-back",
            "desktop-thread-menu-hour",
            "desktop-thread-menu-later",
            "desktop-thread-menu-tomorrow",
            "desktop-thread-menu-next-week",
            "desktop-thread-menu-custom",
        ]
        .map(|selector| rendered_bounds(cx, selector).top());
        assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");

        if back == "click" {
            click_debug_selector(cx, "desktop-thread-menu-back");
            cx.run_until_parked();
        } else {
            press_key(cx, back);
        }
        assert_rendered_bounds(cx, "desktop-thread-menu-snooze");
        assert_no_rendered_bounds(cx, "desktop-thread-menu-custom");
        workspace.update_in(cx, |_, window, _| assert!(snooze_focus.is_focused(window)));
    }

    press_key(cx, "escape");
    assert_no_rendered_bounds(cx, "desktop-thread-menu");
    open_thread_menu_by_pointer(cx, &target);
    click_debug_selector(cx, "desktop-thread-menu-snooze");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-menu-hour");
    cx.run_until_parked();
    assert_no_rendered_bounds(cx, "desktop-thread-menu");
    workspace.update_in(cx, |ws, _, cx| {
        assert_eq!(ws.active_thread_id.as_deref(), Some(active.as_str()));
        assert!(ws.threads[0].snoozed_until_ms.is_none());
        assert!(ws.threads[1].snoozed_until_ms.is_some());
        ws.sidebar_snoozed_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    open_thread_menu_by_right_click(cx, &target);
    let settle = rendered_bounds(cx, "desktop-thread-menu-settle");
    let wake = rendered_bounds(cx, "desktop-thread-menu-wake");
    let snooze = rendered_bounds(cx, "desktop-thread-menu-snooze");
    assert!(settle.top() < wake.top() && wake.top() < snooze.top());
}

/// "Custom…" opens the web's "Snooze until" dialog. A duration wins and
/// counts from now, a picked time snoozes until then, and an empty or past
/// entry keeps the dialog open.
#[gpui::test]
fn desktop_thread_menu_custom_snooze_should_match_web(cx: &mut gpui::TestAppContext) {
    use bruhs_models::logic::sidebar::SnoozeUnit;

    let (workspace, cx, general_id, code_id) = thread_menu_workspace(cx);
    let snoozed_until =
        |workspace: &Entity<Workspace>, cx: &mut gpui::VisualTestContext, id: &str| {
            workspace.update_in(cx, |workspace, _window, _cx| {
                workspace
                    .threads
                    .iter()
                    .find(|thread| thread.id == id)
                    .and_then(|thread| thread.snoozed_until_ms)
            })
        };
    open_thread_menu_by_pointer(cx, &general_id);
    click_debug_selector(cx, "desktop-thread-menu-snooze");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-menu-custom");
    cx.run_until_parked();
    let dialog = rendered_bounds(cx, "desktop-snooze-custom");
    let picker = rendered_bounds(cx, "desktop-snooze-until-picker");
    // The trigger spans its field, as the dialog's other controls do.
    assert!(
        picker.size.width > dialog.size.width / 2.0,
        "the date trigger spans its field"
    );
    assert_eq!(f32::from(picker.size.height), theme::CONTROL_PX);
    workspace.update_in(cx, |workspace, _window, _cx| {
        assert_eq!(workspace.thread_menu_id, None, "the menu closes");
        assert_eq!(
            workspace.snooze_custom(),
            Some((general_id.as_str(), SnoozeUnit::Hours, false)),
            "the dialog starts empty, on hours"
        );
    });

    // Nothing entered: Snooze keeps the dialog open.
    click_debug_selector(cx, "desktop-snooze-submit");
    cx.run_until_parked();
    assert_rendered_bounds(cx, "desktop-snooze-custom");
    assert_eq!(snoozed_until(&workspace, cx, &general_id), None);

    // Two days from now.
    workspace.update_in(cx, |workspace, window, cx| {
        workspace
            .snooze_inputs
            .amount
            .update(cx, |input, cx| input.set_value("2", window, cx));
    });
    click_debug_selector(cx, "desktop-snooze-unit");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-snooze-unit-option-days");
    cx.run_until_parked();
    let before = EpochMs::now().as_millis();
    click_debug_selector(cx, "desktop-snooze-submit");
    cx.run_until_parked();
    let after = EpochMs::now().as_millis();
    assert_no_rendered_bounds(cx, "desktop-snooze-custom");
    let two_days = 2 * 86_400_000;
    let until = snoozed_until(&workspace, cx, &general_id).expect("snoozed for two days");
    assert!(
        (before + two_days..=after + two_days).contains(&until),
        "{until} is two days from the click"
    );

    // A past time keeps the dialog open; a future one snoozes until then.
    open_thread_menu_by_pointer(cx, &code_id);
    click_debug_selector(cx, "desktop-thread-menu-snooze");
    cx.run_until_parked();
    click_debug_selector(cx, "desktop-thread-menu-custom");
    cx.run_until_parked();
    for (picked, closes) in [("2001-01-01T09:00", false), ("2099-06-15T09:30", true)] {
        workspace.update_in(cx, |workspace, window, cx| {
            workspace
                .snooze_inputs
                .when
                .update(cx, |input, cx| input.set_value(picked, window, cx));
        });
        click_debug_selector(cx, "desktop-snooze-submit");
        cx.run_until_parked();
        if closes {
            assert_no_rendered_bounds(cx, "desktop-snooze-custom");
        } else {
            assert_rendered_bounds(cx, "desktop-snooze-custom");
        }
    }
    assert_eq!(
        snoozed_until(&workspace, cx, &code_id),
        super::super::snooze_ui::local_datetime_ms("2099-06-15T09:30"),
        "snoozed until the picked local time"
    );
}
