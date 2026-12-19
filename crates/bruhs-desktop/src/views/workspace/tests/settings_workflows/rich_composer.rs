use super::*;

#[gpui::test]
fn rich_composer_preserves_draft_and_queues_markdown(cx: &mut gpui::TestAppContext) {
    use super::super::{press_key, thread_menu_workspace};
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
    super::super::press_key(cx, "enter");
    let value = |cx: &mut gpui::VisualTestContext| {
        chat.read_with(cx, |c, cx| c.input_state.read(cx).value().to_string())
    };
    assert_eq!(value(cx), "```rust\n```");
    cx.simulate_input("  let x = 1;");
    super::super::press_key(cx, "enter");
    assert_eq!(value(cx), "```rust\n  let x = 1;\n  \n```");
    cx.simulate_input("next");
    super::super::press_key(cx, "tab");
    assert_eq!(value(cx), "```rust\n  let x = 1;\n  next  \n```");
    for _ in 0..3 {
        super::super::press_key(cx, "enter");
    }
    cx.simulate_input("after");
    assert_eq!(value(cx), "```rust\n  let x = 1;\n  next  \n```\nafter");
    let submitted = value(cx);
    chat.update_in(cx, |c, _, _| {
        c.is_streaming = true;
        c.follow_up_steer = false;
    });
    super::super::press_key(cx, "enter");
    chat.read_with(cx, |c, _| {
        assert_eq!(c.prompt_queue.for_thread(&thread)[0].text, submitted)
    });
}

#[gpui::test]
fn rich_composer_nested_list_keys_preserve_the_caret_and_undo(cx: &mut gpui::TestAppContext) {
    use super::super::{press_key, thread_menu_workspace};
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
