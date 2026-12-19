use super::{
    settings_rows_stack, SettingsSection, Workspace, SETTINGS_PAGE_CLOSE_ICON_PX,
    SETTINGS_PAGE_X_PADDING_PX,
};
use crate::{app_state::DesktopState, theme};
use ::core::prelude::v1::test;
use gpui::{px, size, AppContext, TestAppContext};
use std::{cell::RefCell, rc::Rc};

#[gpui::test]
fn settings_search_finds_device_and_webhook_controls_in_every_locale(cx: &mut TestAppContext) {
    use crate::views::language::{Language, LANGUAGES};

    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&super::OpenSettings, window, cx);
        ws.system_language = Language::En;
        ws.settings_search
            .update(cx, |input, cx| input.set_value("devices", window, cx));
        ws.refresh_language_ui(window, cx);
        let controls = [
            "settings-access-require-approval",
            "settings-access-hold-webhooks",
            "settings-scheduled-hold-webhooks",
        ]
        .map(|id| {
            let hit = ws
                .settings_search_catalog
                .iter()
                .find(|hit| hit.selector.as_deref() == Some(id))
                .unwrap_or_else(|| panic!("missing settings row {id}"));
            (id, hit.title.clone())
        });
        for &(locale, tag, _) in LANGUAGES {
            if matches!(locale, Language::System | Language::En) {
                continue;
            }
            ws.system_language = locale;
            ws.refresh_language_ui(window, cx);
            for (id, source) in &controls {
                let title = locale.translation(source).expect("catalog translation");
                for query in [title, source.as_ref()] {
                    ws.settings_search.update(cx, |input, cx| {
                        input.set_value(query.to_owned(), window, cx)
                    });
                    ws.refresh_settings_search(cx);
                    assert!(
                        ws.settings_search_results
                            .iter()
                            .any(|hit| hit.selector.as_deref() == Some(*id)
                                && hit.title.as_ref() == title),
                        "missing localized access setting {id} for {tag} using {query}"
                    );
                }
            }
        }
    });
}

#[gpui::test]
fn about_rows_navigate_across_the_whole_width(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    cx.simulate_resize(size(px(1280.), px(960.)));
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&super::OpenSettings, window, cx);
        ws.set_settings_section(SettingsSection::About, cx);
    });
    cx.run_until_parked();
    let button = cx.debug_bounds("about-open-licenses").expect("licenses");
    assert!(button.size.width > px(600.));
    cx.simulate_click(
        gpui::point(button.left() + px(24.), button.center().y),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        assert!(ws.license_browser.is_some());
        ws.return_to_about(window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, _| {
        assert!(ws.license_trigger.is_focused(window))
    });
    let phone = cx.debug_bounds("about-open-mobile").expect("phone access");
    cx.simulate_click(
        gpui::point(phone.right() - px(12.), phone.center().y),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    assert_eq!(
        workspace.read_with(cx, |ws, _| ws.settings_section),
        SettingsSection::Access
    );
}

#[test]
fn settings_rows_stack_when_labels_and_controls_cannot_fit() {
    // Switching from the icon rail to the full navigation reduces the row width.
    for (viewport, stacked) in [
        (640., true),
        (697., true),
        (698., false),
        (767., false),
        (768., true),
        (913., true),
        (914., false),
        (1920., false),
    ] {
        assert_eq!(
            settings_rows_stack(viewport),
            stacked,
            "{viewport}px viewport"
        );
    }
}

#[gpui::test]
fn settings_search_finds_worktree_cleanup_rules(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&super::OpenSettings, window, cx);
        for (query, selector) in [
            ("ignored .env", "settings-row-worktree-keep-when"),
            ("worktree local changes", "settings-row-worktree-keep-when"),
            ("deleted threads worktree", "settings-row-cleanup-deleted"),
            ("inactive worktree", "settings-row-cleanup-inactive"),
            ("settled days", "settings-row-cleanup-settled"),
            ("unchanged branch", "settings-row-cleanup-unchanged"),
            ("merged PR", "settings-row-cleanup-merged"),
        ] {
            ws.settings_search
                .update(cx, |field, cx| field.set_value(query, window, cx));
            ws.refresh_settings_search(cx);
            assert_eq!(
                ws.settings_search_results
                    .first()
                    .and_then(|hit| hit.selector.as_deref()),
                Some(selector),
                "{query}"
            );
        }
    });
}

#[gpui::test]
fn settings_search_finds_recovery_and_writing_controls(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&super::OpenSettings, window, cx);
        for (query, selector) in [
            ("reopens", "desktop-settings-row-continue-threads"),
            (
                "recovery after crash",
                "desktop-settings-row-continue-threads",
            ),
            (
                "threads continue restart",
                "desktop-settings-row-continue-threads",
            ),
            ("conventional commits", "settings-row-writing-style"),
            ("git branch model", "settings-row-writer-model"),
            ("commit message model", "settings-row-writer-model"),
            ("review checklist", "settings-row-review-guides"),
            ("squash credits", "desktop-settings-row-merge-credits"),
            ("default merge method", "desktop-settings-row-merge-method"),
            ("committed template", "desktop-settings-row-pr-templates"),
            ("instructions for review", "settings-row-review-guides"),
            ("health interval", "settings-row-provider-health-interval"),
            (
                "provider health check interval",
                "settings-row-provider-health-interval",
            ),
            (
                "turn off scheduled checks",
                "settings-row-provider-health-interval",
            ),
        ] {
            ws.settings_search
                .update(cx, |field, cx| field.set_value(query, window, cx));
            ws.refresh_settings_search(cx);
            assert_eq!(
                ws.settings_search_results
                    .first()
                    .and_then(|hit| hit.selector.as_deref()),
                Some(selector),
                "{query}"
            );
        }
    });
}

#[gpui::test]
fn theme_settings_search_finds_current_names_and_previous_choices(cx: &mut TestAppContext) {
    let (workspace, cx, _, _) = super::super::tests::thread_menu_workspace(cx);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&super::OpenSettings, window, cx);
        for query in [
            "Pandan",
            "blueberry dark",
            "PERSIMMON",
            "light Mangosteen",
            "Grove",
            "Ocean",
            "Ember",
            "Iris",
            "theme CSS",
            "VS Code theme",
            "Open VSX",
        ] {
            ws.settings_search
                .update(cx, |input, cx| input.set_value(query, window, cx));
            ws.refresh_settings_search(cx);
            assert_eq!(
                ws.settings_search_results
                    .first()
                    .and_then(|hit| hit.selector.as_deref()),
                Some("desktop-settings-row-themes"),
                "{query}"
            );
        }
    });
}

#[gpui::test]
fn settings_search_opens_the_selected_row_from_the_keyboard(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state"));
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    for width in [1100., 650.] {
        cx.simulate_resize(size(px(width), px(700.)));
        workspace.update_in(cx, |workspace, window, cx| {
            workspace.open_settings(&super::OpenSettings, window, cx);
            workspace.set_settings_section(SettingsSection::Notifications, cx);
        });
        cx.run_until_parked();
        let notifications = cx
            .debug_bounds(SettingsSection::Notifications.selector())
            .expect("Notifications tab");
        cx.simulate_click(notifications.center(), gpui::Modifiers::default());
        cx.simulate_keystrokes("down end down");
        workspace.update_in(cx, |ws, window, _| {
            assert_eq!(ws.settings_section, SettingsSection::Notifications);
            assert!(ws.settings_nav_focus.last().unwrap().is_focused(window));
        });
        cx.simulate_keystrokes("home up down enter");
        cx.run_until_parked();
        workspace.read_with(cx, |ws, _| {
            assert_eq!(ws.settings_section, SettingsSection::Appearance)
        });
        if width < 768. {
            let search = cx
                .debug_bounds("desktop-settings-show-search")
                .expect("compact search button");
            cx.simulate_click(search.center(), gpui::Modifiers::default());
        } else {
            cx.simulate_keystrokes("/");
        }
        cx.run_until_parked();
        let nav = cx
            .debug_bounds("desktop-settings-nav")
            .expect("search navigation");
        let dialog = cx
            .debug_bounds("desktop-settings-dialog")
            .expect("settings dialog");
        if width < 768. {
            assert!(nav.size.width >= dialog.size.width - px(2.));
            assert!(cx.debug_bounds("desktop-settings-content").is_none());
        } else {
            assert!(nav.size.width < dialog.size.width / 2.);
            assert!(cx.debug_bounds("desktop-settings-content").is_some());
            let search_header = cx
                .debug_bounds("desktop-settings-search-header")
                .expect("search header");
            let pane_header = cx
                .debug_bounds("desktop-settings-header")
                .expect("settings header");
            let links = cx
                .debug_bounds("desktop-settings-links")
                .expect("settings links");
            assert!(
                (f32::from(search_header.bottom()) - f32::from(pane_header.bottom())).abs() <= 1.0
            );
            assert!(links.top() >= search_header.bottom() - px(1.0));
        }
        cx.simulate_input("project");
        cx.run_until_parked();
        let count = workspace.read_with(cx, |workspace, _| workspace.settings_search_results.len());
        assert!(count > 1);
        cx.simulate_keystrokes("up");
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, _| {
            assert_eq!(workspace.settings_search_index, count - 1)
        });
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, _| {
            assert_eq!(workspace.settings_search_index, 0)
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        workspace.read_with(cx, |workspace, cx| {
            assert!(workspace.settings_visible());
            assert!(workspace.settings_search.read(cx).value().is_empty());
        });
        cx.simulate_input("no such setting exists");
        cx.run_until_parked();
        assert!(cx.debug_bounds("desktop-settings-no-results").is_some());
        let clear = cx
            .debug_bounds("settings-clear-search")
            .expect("clear search button");
        cx.simulate_click(clear.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.simulate_input("clone destination folders");
        cx.run_until_parked();
        assert!(
            cx.debug_bounds("desktop-settings-hit-0").is_some(),
            "missing search result at {width}"
        );
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let row = cx
            .debug_bounds("desktop-settings-row-clone-host-folders")
            .expect("selected setting");
        let viewport = cx
            .debug_bounds("desktop-settings-content")
            .expect("viewport");
        assert!(
            row.top() < viewport.bottom() && row.bottom() > viewport.top(),
            "selected row {row:?} should be visible in {viewport:?}"
        );
        workspace.read_with(cx, |workspace, _| {
            assert_eq!(workspace.settings_section, SettingsSection::Projects)
        });
    }
}

#[gpui::test]
fn settings_search_finds_current_shortcuts_and_opens_unassigned_commands(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state"));
    });
    let (workspace, cx) = cx.add_window_view(Workspace::new);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_settings(&super::OpenSettings, window, cx);
        ws.keybindings.retain(|rule| rule.command != "chat.new");
        let palette = ws
            .keybindings
            .iter_mut()
            .find(|rule| rule.command == "command.palette")
            .unwrap();
        palette.key = "mod+alt+f12".into();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-f");
    cx.run_until_parked();
    cx.simulate_input("mod+alt+f12");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, _| {
        assert_eq!(
            ws.settings_search_results[0].command.as_deref(),
            Some("command.palette")
        );
    });
    cx.simulate_keystrokes("ctrl-f");
    cx.run_until_parked();
    cx.simulate_input("chát.new");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.settings_search.read(cx).value().as_ref(), "chát.new");
        assert_eq!(
            ws.settings_search_results[0].command.as_deref(),
            Some("chat.new")
        );
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    workspace.read_with(cx, |ws, cx| {
        assert_eq!(ws.settings_section, SettingsSection::Keyboard);
        assert_eq!(ws.keybinding_filter.read(cx).value().as_ref(), "New thread");
        assert_eq!(
            ws.keybinding_draft
                .as_ref()
                .and_then(|draft| draft.command.as_deref()),
            Some("chat.new")
        );
        assert!(ws
            .settings_keybindings()
            .iter()
            .all(|rule| rule.command != "chat.new"));
    });
}

#[gpui::test]
fn desktop_settings_minimum_window_keeps_visible_stack_and_jump(cx: &mut TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
        cx.set_global(DesktopState::new().expect("desktop state"));
    });
    let capture = Rc::new(RefCell::new(None));
    let captured = capture.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let workspace = cx.new(|cx| Workspace::new(window, cx));
        *captured.borrow_mut() = Some(workspace.clone());
        bruhs_ui::Root::new(workspace, window, cx)
    });
    let workspace = capture.borrow().clone().expect("workspace");
    cx.simulate_resize(size(px(641.0), px(481.0)));
    workspace.update_in(cx, |workspace, window, cx| {
        workspace.open_settings(&super::OpenSettings, window, cx);
        workspace.set_settings_section(SettingsSection::Meetings, cx);
    });
    cx.run_until_parked();
    let overlay = cx
        .debug_bounds("desktop-settings-overlay")
        .expect("settings overlay");
    let dialog = cx
        .debug_bounds("desktop-settings-dialog")
        .expect("settings dialog");
    assert_eq!(overlay.size, size(px(641.0), px(481.0)));
    assert!(dialog.left() > overlay.left() && dialog.right() < overlay.right());
    let label = cx
        .debug_bounds("desktop-settings-row-transcription-provider-label")
        .expect("provider label");
    let control = cx
        .debug_bounds("desktop-settings-row-transcription-provider-control")
        .expect("provider control");
    assert!(
        label.size.width >= px(240.0),
        "label must not become a glyph column"
    );
    assert!(control.top() >= label.bottom(), "narrow rows must stack");
    assert!(
        label.top() >= px(52.0) && label.top() < px(481.0),
        "section jump must bring its label into view: {label:?}"
    );

    for (width, stacked) in [(913., true), (914., false), (767., false), (768., true)] {
        cx.simulate_resize(size(px(width), px(850.)));
        cx.run_until_parked();
        let header = cx.debug_bounds("desktop-settings-header").unwrap();
        let close = cx.debug_bounds("desktop-settings-close").unwrap();
        let glyph_right = close.center().x + px(SETTINGS_PAGE_CLOSE_ICON_PX * 7.0 / 24.0);
        let right_inset = header.right() - glyph_right;
        assert!(
            (right_inset - px(SETTINGS_PAGE_X_PADDING_PX)).abs() <= px(1.0),
            "{width}px viewport: close glyph inset is {right_inset:?}"
        );
        let label = cx
            .debug_bounds("desktop-settings-row-transcription-provider-label")
            .unwrap();
        let control = cx.debug_bounds("desktop-transcription-provider").unwrap();
        let row = cx
            .debug_bounds("desktop-settings-row-transcription-provider")
            .unwrap();
        assert_eq!(control.size.width, px(320.));
        assert!(control.right() <= row.right());
        if stacked {
            assert_eq!(control.left(), label.left());
            assert_eq!(control.top() - label.bottom(), px(12.));
        } else {
            assert_eq!(control.left() - label.right(), px(32.));
            assert!((control.center().y - label.center().y).abs() <= px(1.));
        }
        if width == 913. {
            cx.simulate_click(control.center(), gpui::Modifiers::default());
            cx.run_until_parked();
            assert!(cx
                .debug_bounds("desktop-transcription-provider-list")
                .is_some());
        }
        if width == 914. {
            let menu = cx
                .debug_bounds("desktop-transcription-provider-list")
                .unwrap();
            assert!((menu.left() - control.left()).abs() <= px(1.));
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert!(cx
                .debug_bounds("desktop-transcription-provider-list")
                .is_none());
            assert!(cx.debug_bounds("desktop-settings-dialog").is_some());
        }
    }

    cx.simulate_resize(size(px(641.), px(950.)));
    workspace.update_in(cx, |ws, window, cx| ws.set_zoom(2.0, window, cx));
    cx.run_until_parked();
    let control = cx.debug_bounds("desktop-transcription-provider").unwrap();
    let row = cx
        .debug_bounds("desktop-settings-row-transcription-provider")
        .unwrap();
    let pane = cx.debug_bounds("desktop-settings-content").unwrap();
    let close = cx.debug_bounds("desktop-settings-close").unwrap();
    assert!(close.left() >= pane.left() && close.right() <= pane.right());
    assert!(row.left() >= pane.left() && row.right() <= pane.right());
    assert!(control.left() >= row.left() && control.right() <= row.right());
    assert!(
        control.size.width < px(320. * 2.),
        "the wide selector shrinks with its column"
    );
    workspace.update_in(cx, |ws, window, cx| ws.set_zoom(1.0, window, cx));
}
