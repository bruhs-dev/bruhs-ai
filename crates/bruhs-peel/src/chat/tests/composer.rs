use super::*;
use bruhs_models::agent::{AgentProvider, PermissionMode};

fn finish(log: &Log, index: usize, ui: &mut Session<impl App>) {
    log.borrow()[index].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
}

#[cfg(target_os = "macos")]
#[test]
fn interrupt_insets_the_stop_glyph_and_keeps_the_footer_still_while_typing() {
    let (mut ui, _) = window_with_store(Some(test_store()));
    send(&mut ui, "first");
    let interrupt = ui.node("send").unwrap();
    let Control::Button {
        style: Some(style), ..
    } = &interrupt.control
    else {
        panic!("expected a styled interrupt button")
    };
    assert!(
        style.leading && style.text_padding.is_some_and(|(x, _)| x >= 9),
        "stop glyph sits against the edge of Interrupt"
    );
    assert!(!style.icon_only);
    assert_eq!(style.svg_spacing + 2, 6);
    let glyph = style.svg.expect("stop glyph");
    let bounds = interrupt.bounds;
    assert!(ui.hover_at(Some((bounds.x + 12., bounds.y + 12.))));
    assert!(ui.hover_at(None));
    assert!(ui.input("draft", Input::Edit("next".into())));
    let stop = ui.node("stop").unwrap();
    let Control::Button {
        style: Some(style), ..
    } = &stop.control
    else {
        panic!("expected a styled stop button")
    };
    assert_eq!(style.svg, Some(glyph));
    assert!(style.icon_only);
    assert_eq!(stop.bounds.x, bounds.x);
    let queue = ui.node("send").unwrap().bounds;
    assert_eq!(queue.x + queue.width, bounds.x + bounds.width);
    assert!(ui.input("draft", Input::Edit(String::new())));
    ui.resize(320., 740.);
    let compact = ui.node("send").unwrap();
    assert_eq!(compact.bounds.width, compact.bounds.height);
    assert_eq!(compact.control.accessibility_label(), Some("Interrupt"));
    assert!(
        matches!(&compact.control, Control::Button { style: Some(style), .. }
        if style.icon_only && style.svg == Some(glyph) && style.text_padding.is_none())
    );
}

#[cfg(target_os = "macos")]
#[test]
fn interrupt_has_readable_text_at_rest_and_on_hover_in_every_preset() {
    let color = |peel::Rgb(r, g, b)| bruhs_models::theme::color::Rgb::from_rgba8([r, g, b, 255]);
    for family in bruhs_ui::tokens::ThemeFamily::ALL {
        for scheme in ["dark", "light"] {
            let (mut model, _) = test_model(None);
            model.appearance = crate::appearance::Desktop::from_saved(&serde_json::json!({
                "scheme": scheme, "light_theme": family, "dark_theme": family
            }));
            let mut ui = Session::new(model, 1280., 740.);
            send(&mut ui, "first");
            let interrupt = ui.node("send").unwrap();
            let bounds = interrupt.bounds;
            let Control::Button {
                style: Some(style), ..
            } = &interrupt.control
            else {
                panic!("missing interrupt style")
            };
            let ink = color(style.text.foreground.unwrap());
            for hover in [false, true] {
                if hover {
                    assert!(ui.hover_at(Some((bounds.x + 12., bounds.y + 12.))));
                }
                let fill = ui
                    .backgrounds()
                    .iter()
                    .find(|b| b.bounds == bounds)
                    .unwrap();
                assert!(
                    ink.contrast(color(fill.color)) >= 4.5,
                    "{family:?} {scheme} interrupt contrast, hover={hover}"
                );
            }
        }
    }
}

#[test]
fn stop_shows_beside_queue_while_typing_and_keeps_the_draft() {
    let (mut ui, log) = window();
    send(&mut ui, "first");
    assert!(ui.node("stop").is_none(), "an empty draft keeps one Stop");
    assert_eq!(ui.node("send").unwrap().control.name(), "Interrupt");
    assert!(ui.input("draft", Input::Edit("next 🍊".into())));
    assert_eq!(ui.node("send").unwrap().control.name(), "Queue");
    let stop = ui.node("stop").expect("separate stop while typing");
    assert_eq!(stop.control.accessibility_label(), Some("Stop generation"));
    for width in [640., 700., 860., 1280.] {
        ui.resize(width, 740.);
        let [model, stop, send] = ["model", "stop", "send"].map(|key| ui.node(key).unwrap().bounds);
        assert!(
            model.x + model.width <= stop.x
                && stop.x + stop.width <= send.x
                && stop.width >= 32.
                && send.x + send.width <= width - 12.,
            "{width} {model:?} {stop:?} {send:?}"
        );
    }
    ui.resize(400., 740.);
    assert!(ui.node("stop").is_none(), "compact keeps one control");
    ui.resize(1280., 740.);
    assert!(ui.input("stop", Input::Activate));
    assert!(log.borrow()[0].borrow().dropped);
    assert!(shown(&ui).ends_with("Stopped"));
    assert_eq!(draft(&ui), "next 🍊");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("stop").is_none());
    assert_eq!(ui.node("send").unwrap().control.name(), "Send");
    assert!(ui.input("send", Input::Activate));
    assert_eq!(log.borrow()[1].borrow().request.prompt, "next 🍊");
}

#[test]
fn stop_while_typing_holds_the_queue_until_resumed() {
    let (mut ui, log) = window();
    send(&mut ui, "first");
    send(&mut ui, "queued");
    assert!(ui.input("draft", Input::Edit("draft".into())));
    assert!(ui.input("stop", Input::Activate));
    assert_eq!(log.borrow().len(), 1);
    assert_eq!(queued(&ui).len(), 1);
    assert!(ui.node("stop").is_none());
    assert!(ui.input("draft", Input::Edit(String::new())));
    assert_eq!(ui.node("send").unwrap().control.name(), "Resume");
}

#[test]
fn up_and_down_walk_sent_prompts_from_an_empty_draft() {
    let (mut ui, log) = window();
    assert!(!ui.input("draft", Input::Up), "no history yet");
    send(&mut ui, "one");
    finish(&log, 0, &mut ui);
    send(&mut ui, "two 🍊");
    finish(&log, 1, &mut ui);
    ui.input("draft", Input::Down);
    assert_eq!(draft(&ui), "", "nothing newer to walk to");
    assert!(ui.input("draft", Input::Up));
    assert_eq!(draft(&ui), "two 🍊");
    assert!(ui.input("draft", Input::Up));
    assert_eq!(draft(&ui), "one");
    assert!(ui.input("draft", Input::Up));
    assert_eq!(draft(&ui), "one", "the oldest prompt stays put");
    assert!(ui.input("draft", Input::Down));
    assert_eq!(draft(&ui), "two 🍊");
    assert!(ui.input("draft", Input::Down));
    assert_eq!(draft(&ui), "");
    assert!(ui.input("draft", Input::Up));
    assert!(ui.input("draft", Input::Edit("two 🍊 edited".into())));
    assert!(
        !ui.input("draft", Input::Up),
        "an edited draft keeps its caret"
    );
    assert!(ui.input("draft", Input::Edit("line\nbreak".into())));
    assert!(!ui.input("draft", Input::Up));
}

#[test]
fn recall_leaves_multiline_and_queue_edits_to_the_caret() {
    let (mut ui, log) = window();
    send(&mut ui, "first\nsecond line");
    finish(&log, 0, &mut ui);
    assert!(ui.input("draft", Input::Up));
    assert_eq!(draft(&ui), "first\nsecond line");
    assert!(
        !ui.input("draft", Input::Up),
        "a multi-line prompt keeps the caret"
    );
    assert!(ui.input("draft", Input::Edit(String::new())));
    send(&mut ui, "active");
    send(&mut ui, "queued");
    let id = queued(&ui)[0].0;
    assert!(ui.input("queued", Input::Open(id)));
    assert!(ui.input("draft", Input::Edit(String::new())));
    assert!(!ui.input("draft", Input::Up), "editing a queued message");
}

#[test]
fn escape_in_the_draft_cancels_a_queued_edit() {
    let (mut ui, _log) = window();
    send(&mut ui, "active");
    send(&mut ui, "queued");
    assert!(ui.input("draft", Input::Edit("mine".into())));
    let id = queued(&ui)[0].0;
    assert!(ui.input("queued", Input::Open(id)));
    assert_eq!(draft(&ui), "queued");
    assert!(ui.input("draft", Input::Edit("changed".into())));
    assert!(ui.input("draft", Input::Cancel));
    assert_eq!(draft(&ui), "mine");
    assert_eq!(queued(&ui)[0].1, "queued");
    assert_eq!(ui.node("send").unwrap().control.name(), "Queue");
}

#[test]
fn stop_stays_beside_save_while_a_queued_message_is_edited() {
    let (mut ui, log) = window();
    send(&mut ui, "active");
    send(&mut ui, "queued");
    let id = queued(&ui)[0].0;
    assert!(ui.input("queued", Input::Open(id)));
    assert_eq!(ui.node("send").unwrap().control.name(), "Save");
    assert!(ui.node("stop").is_some(), "the running turn can still stop");
    assert!(ui.input("stop", Input::Activate));
    assert!(log.borrow()[0].borrow().dropped);
}

#[test]
fn option_up_at_the_start_edits_the_newest_queued_message() {
    let alt_up = peel::Shortcut {
        primary: false,
        shift: false,
        alt: true,
        key: peel::ShortcutKey::Up,
    };
    let (mut ui, _log) = window();
    assert!(
        ui.shortcut(alt_up, Some("draft")),
        "the composer keeps the key with nothing queued"
    );
    assert_eq!(draft(&ui), "");
    send(&mut ui, "active");
    send(&mut ui, "older");
    send(&mut ui, "newest");
    assert!(!ui.shortcut(alt_up, Some("reply")));
    assert!(ui.input("draft", Input::Edit("typed".into())));
    assert!(
        ui.shortcut(alt_up, Some("draft")),
        "away from the start the key does not move the caret"
    );
    assert_eq!(draft(&ui), "typed");
    assert_eq!(ui.node("send").unwrap().control.name(), "Queue");
    assert!(
        ui.press_shortcut(alt_up, Some("draft"), 126, false, |_| Some((
            "typed".into(),
            0..0
        )))
    );
    assert_eq!(draft(&ui), "newest");
    assert_eq!(ui.node("send").unwrap().control.name(), "Save");
    assert!(ui.input("queue-cancel", Input::Activate));
    assert_eq!(draft(&ui), "typed");
    let Control::List { rows, .. } = &ui.node("queued").unwrap().control else {
        panic!("expected queued rows")
    };
    let older = rows.items()[0].id;
    assert!(ui.input("queued", Input::Open(older)));
    assert_eq!(draft(&ui), "older");
    assert!(
        ui.press_shortcut(alt_up, Some("draft"), 126, false, |_| Some((
            "older".into(),
            0..0
        )))
    );
    assert_eq!(draft(&ui), "newest", "editing moves to the newest message");
    assert!(ui.input("queue-cancel", Input::Activate));
    assert_eq!(draft(&ui), "typed");
}

#[test]
fn a_long_draft_counts_characters_before_the_limit() {
    let (mut ui, _log) = window();
    assert!(ui.input("draft", Input::Edit("a".repeat(95_999))));
    assert!(ui.node("message-limit").is_none());
    assert!(ui.input("draft", Input::Edit("🍊".repeat(100_000))));
    let Control::Label { text, .. } = &ui.node("message-limit").unwrap().control else {
        panic!("expected the limit hint")
    };
    assert_eq!(text.as_str(), "100,000 of 120,000 characters");
    assert!(matches!(
        ui.node("send").unwrap().control,
        Control::Button { enabled: true, .. }
    ));
    assert!(ui.input("draft", Input::Edit("a".repeat(120_001))));
    assert!(ui.node("message-limit").is_none());
    assert!(matches!(
        ui.node("send").unwrap().control,
        Control::Button { enabled: false, .. }
    ));
}

fn settings(ui: &Session<impl App>) -> Vec<(u64, String, bool)> {
    let Control::List { rows, .. } = &ui.node("model-options").unwrap().control else {
        panic!("expected model settings")
    };
    rows.items()
        .iter()
        .filter(|item| {
            item.detail.as_deref() == Some("Mode")
                || crate::model_picker::Choice::all().any(|choice| {
                    matches!(choice, crate::model_picker::Choice::Mode(mode)
                        if Some(mode.description(Some(AgentProvider::Codex))) == item.detail.as_deref()
                            && *item.label == *mode.label())
                })
        })
        .map(|item| {
            (
                item.id,
                item.label.to_string(),
                item.trailing.as_deref() == Some("✓"),
            )
        })
        .collect()
}

fn choose(ui: &mut Session<impl App>, label: &str) {
    let id = settings(ui)
        .into_iter()
        .find(|(_, l, _)| l == label)
        .unwrap()
        .0;
    assert!(ui.input("model-options", Input::Open(id)));
}

fn checked(ui: &Session<impl App>) -> Vec<String> {
    settings(ui)
        .into_iter()
        .filter(|(_, _, on)| *on)
        .map(|(_, label, _)| label)
        .collect()
}

#[test]
fn access_mode_is_chosen_in_the_picker_shown_in_the_footer_and_sent() {
    let (mut ui, log) = window();
    assert!(ui.node("access-mode").is_none());
    assert!(ui.input("model", Input::Activate));
    let labels: Vec<_> = settings(&ui).into_iter().map(|(_, l, _)| l).collect();
    assert_eq!(
        labels,
        ["Build", "Plan", "Default", "Accept edits", "Full access"]
    );
    assert_eq!(checked(&ui), ["Build", "Default"]);
    choose(&mut ui, "Accept edits");
    assert_eq!(checked(&ui), ["Build", "Accept edits"]);
    assert_eq!(ui.take_focus(), Some("model-options"));
    choose(&mut ui, "Plan");
    assert_eq!(checked(&ui), ["Plan", "Accept edits"]);
    assert!(ui.dismiss_dialog());
    let chip = ui.node("access-mode").expect("plan chip");
    assert_eq!(chip.control.name(), "Plan");
    assert_eq!(
        chip.control.accessibility_label(),
        Some("Plan mode is active. Change mode or access")
    );
    send(&mut ui, "plan it");
    assert_eq!(
        log.borrow()[0].borrow().request.permission_mode,
        PermissionMode::Plan
    );
    finish(&log, 0, &mut ui);
    assert!(ui.input("access-mode", Input::Activate));
    choose(&mut ui, "Build");
    assert_eq!(checked(&ui), ["Build", "Accept edits"]);
    assert!(ui.dismiss_dialog());
    assert_eq!(
        ui.node("access-mode").unwrap().control.name(),
        "Accept edits"
    );
    send(&mut ui, "build it");
    assert_eq!(
        log.borrow()[1].borrow().request.permission_mode,
        PermissionMode::AcceptEdits
    );
    assert_eq!(
        ui.node("access-mode").unwrap().control.name(),
        "Accept edits"
    );
    assert!(ui.node("notice").is_none());
}

#[test]
fn choosing_access_while_planning_waits_for_build() {
    let (mut ui, log) = window();
    assert!(ui.input("model", Input::Activate));
    choose(&mut ui, "Plan");
    choose(&mut ui, "Full access");
    assert_eq!(checked(&ui), ["Plan", "Full access"]);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.node("access-mode").unwrap().control.name(), "Plan");
    send(&mut ui, "first");
    assert_eq!(
        log.borrow()[0].borrow().request.permission_mode,
        PermissionMode::Plan
    );
    finish(&log, 0, &mut ui);
    assert!(ui.input("access-mode", Input::Activate));
    choose(&mut ui, "Build");
    assert!(ui.dismiss_dialog());
    assert_eq!(
        ui.node("access-mode").unwrap().control.name(),
        "Full access"
    );
    send(&mut ui, "second");
    assert_eq!(
        log.borrow()[1].borrow().request.permission_mode,
        PermissionMode::BypassPermissions
    );
    assert!(ui.input("access-mode", Input::Activate));
    choose(&mut ui, "Default");
    assert!(ui.dismiss_dialog());
    assert!(ui.node("access-mode").is_none());
}

#[test]
fn saved_access_restores_safely() {
    use crate::model_picker::{Access, Choice};
    let mut access = Access::default();
    assert!(access.apply(Choice::Mode(PermissionMode::AcceptEdits)));
    assert!(!access.apply(Choice::Mode(PermissionMode::AcceptEdits)));
    assert!(!access.apply(Choice::Mode(PermissionMode::Plan)));
    assert!(access.apply(Choice::Plan(true)));
    let saved: Access = serde_json::from_value(serde_json::to_value(access).unwrap()).unwrap();
    assert_eq!(saved, access);
    assert_eq!(saved.mode(), PermissionMode::Plan);
    assert_eq!(saved.chosen(), PermissionMode::AcceptEdits);
    let odd: Access =
        serde_json::from_str(r#"{"mode":"acceptEdits","plan_return":"plan"}"#).unwrap();
    assert_eq!(odd.sanitized().chosen(), PermissionMode::AcceptEdits);
    let mut back = odd.sanitized();
    back.apply(Choice::Plan(true));
    back.apply(Choice::Plan(false));
    assert_eq!(back.mode(), PermissionMode::AcceptEdits);
    assert!(serde_json::from_str::<Access>(r#"{"mode":"sudo"}"#).is_err());
    assert_eq!(
        Access::from_mode(PermissionMode::Plan).chosen(),
        PermissionMode::Default
    );
    assert!(Access::default().is_default());
}

#[test]
fn a_queued_edit_shows_its_banner_inside_the_composer() {
    let (mut ui, _log) = window();
    send(&mut ui, "active");
    send(&mut ui, "older");
    send(&mut ui, "newer");
    assert!(ui.node("queue-editing").is_none());
    let id = queued(&ui)[1].0;
    assert!(ui.input("queued", Input::Open(id)));
    let text = |ui: &Session<_>, key| match &ui.node(key).expect("banner text").control {
        Control::Label { text, .. } => text.as_str().to_owned(),
        _ => panic!("{key} is a label"),
    };
    assert_eq!(text(&ui, "queue-editing"), "Editing queued message");
    assert_eq!(
        text(&ui, "queue-editing-hint"),
        "Enter to save  Esc to cancel"
    );
    for (key, spoken) in [
        ("queue-cancel", "Cancel editing queued message"),
        ("queue-save", "Save queued message"),
    ] {
        assert_eq!(
            ui.node(key).unwrap().control.accessibility_label(),
            Some(spoken)
        );
    }
    for key in ["queue-earlier", "queue-later", "queue-remove"] {
        assert!(ui.node(key).is_none(), "{key} moved onto the queued rows");
    }
    for width in [320., 390., 640., 860., 1280.] {
        ui.resize(width, 740.);
        let [banner, draft, list, save] = ["queue-editing", "draft", "queued", "queue-save"]
            .map(|key| ui.node(key).unwrap().bounds);
        let ink = crate::appearance::small_action_width(&text(&ui, "queue-editing"), 12);
        assert!(
            banner.width >= f64::from(ink)
                && banner.x + f64::from(ink) <= ui.node("queue-cancel").unwrap().bounds.x,
            "queue edit title clips before Cancel at {width}"
        );
        assert!(
            list.y + list.height <= banner.y
                && banner.y + banner.height <= draft.y
                && save.x + save.width <= width
                && save.y + save.height <= draft.y,
            "{width} {list:?} {banner:?} {save:?} {draft:?}"
        );
        assert!(
            ui.backgrounds().iter().any(|fill| fill.bounds.height == 1.
                && fill.bounds.y >= save.y + save.height
                && fill.bounds.y + 1. <= draft.y
                && fill.bounds.width > save.x + save.width - banner.x),
            "the banner keeps GPUI's blueberry bottom border"
        );
    }
    ui.resize(400., 740.);
    assert!(
        ui.node("queue-editing-hint").is_none(),
        "compact drops the hint"
    );
    assert!(ui.node("queue-save").is_some());
    ui.resize(1280., 740.);
    assert!(ui.input("draft", Input::Edit("newer 🍊".into())));
    assert!(ui.input("queue-save", Input::Activate));
    assert_eq!(queued(&ui)[1].1, "newer 🍊");
    assert!(ui.node("queue-editing").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
}

#[test]
fn the_composer_rings_persimmon_only_while_the_draft_has_focus() {
    let (mut ui, _log) = window();
    let ring = crate::appearance::focus_ring(crate::appearance::composer().fill);
    let rings = |ui: &Session<_>| {
        ui.backgrounds()
            .iter()
            .filter(|fill| fill.color == ring)
            .map(|fill| fill.bounds)
            .collect::<Vec<_>>()
    };
    assert!(rings(&ui).is_empty());
    assert!(ui.set_focus(Some("draft")));
    let [bounds] = rings(&ui)[..] else {
        panic!("one composer ring")
    };
    let draft = ui.node("draft").unwrap().bounds;
    assert!(
        bounds.x < draft.x
            && bounds.y < draft.y
            && bounds.x + bounds.width > draft.x + draft.width
            && bounds.y + bounds.height > draft.y + draft.height,
        "{bounds:?} {draft:?}"
    );
    assert!(ui.set_focus(Some("send")));
    assert!(rings(&ui).is_empty(), "Send focus leaves the ring at rest");
    assert!(ui.set_focus(Some("draft")));
    assert!(ui.input("draft", Input::Edit("typing 🍊".into())));
    assert_eq!(rings(&ui).len(), 1, "a new layout keeps the ring");
    assert!(ui.set_focus(Some("new")));
    assert!(rings(&ui).is_empty());
}

fn row_commands(ui: &Session<impl App>) -> Vec<(String, Vec<&'static str>)> {
    let Control::List { rows, .. } = &ui.node("queued").unwrap().control else {
        panic!("expected queued rows")
    };
    rows.items()
        .iter()
        .map(|item| {
            let keys = item
                .commands
                .as_deref()
                .unwrap_or_default()
                .iter()
                .filter(|command| item.command_enabled(command.key))
                .map(|command| command.key)
                .collect();
            (item.label.to_string(), keys)
        })
        .collect()
}

#[test]
fn queued_rows_carry_gpuis_move_edit_and_remove_controls() {
    let (mut ui, log) = window();
    send(&mut ui, "active");
    send(&mut ui, "older");
    send(&mut ui, "newer");
    assert_eq!(
        row_commands(&ui),
        [
            (
                "older".to_owned(),
                vec!["queued-later", "queued-edit", "queued-remove"]
            ),
            (
                "newer".to_owned(),
                vec!["queued-earlier", "queued-edit", "queued-remove"]
            ),
        ]
    );
    let Control::List { rows, .. } = &ui.node("queued").unwrap().control else {
        panic!("expected queued rows")
    };
    rows.cell(0, crate::appearance::theme())
        .expect("queued status is still part of the truncated title");
    assert!(rows
        .buttons()
        .iter()
        .all(|button| button.width == 24 && button.icon.is_some()));
    let (older, newer) = (queued(&ui)[0].0, queued(&ui)[1].0);
    assert!(ui.input("queued", Input::ContextMenu(newer, "queued-earlier")));
    assert_eq!(queued(&ui)[0].1, "newer");
    assert!(ui.input("queued", Input::ContextMenu(newer, "queued-edit")));
    assert_eq!(draft(&ui), "newer");
    assert_eq!(
        row_commands(&ui)[0].1,
        ["queued-later", "queued-save", "queued-cancel"],
        "the edited row offers Save and Cancel"
    );
    assert!(ui.input("draft", Input::Edit("newer 🍊".into())));
    assert!(ui.input("queued", Input::ContextMenu(newer, "queued-save")));
    assert_eq!(queued(&ui)[0].1, "newer 🍊");
    assert_eq!(draft(&ui), "");
    assert!(ui.input("queued", Input::ContextMenu(older, "queued-remove")));
    assert_eq!(queued(&ui).len(), 1);
    assert_eq!(ui.take_focus(), Some("draft"));
    log.borrow()[0].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert_eq!(log.borrow().len(), 2, "the remaining row still sends");
    assert_eq!(log.borrow()[1].borrow().request.prompt, "newer 🍊");
}

#[test]
fn composer_parity_matches_the_top_and_bottom_insets() {
    let (mut ui, _) = window();
    for width in [1280., 600., 390.] {
        ui.resize(width, 820.);
        for content in ["", "first\nsecond"] {
            ui.input("draft", Input::Edit(content.into()));
            let frame = ui
                .backgrounds()
                .iter()
                .find(|b| b.radius == bruhs_ui::tokens::CHAT_COMPOSER_RADIUS)
                .expect("composer")
                .bounds;
            let draft = ui.node("draft").expect("editor");
            let Control::Editor {
                style: Some(style), ..
            } = &draft.control
            else {
                panic!("styled editor")
            };
            let top = draft.bounds.y - frame.y + f64::from(style.text_padding.expect("padding").1);
            let send = ui.node("send").expect("send").bounds;
            let bottom = frame.y + frame.height - send.y - send.height;
            assert!(
                (bottom - top).abs() <= 0.5,
                "unequal composer padding at {width}: top {top}, bottom {bottom}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn footer_parity_saved_prompt_count_is_part_of_the_button() {
    let (mut ui, _) = window();
    assert!(ui.input("draft", Input::Edit("Save this prompt".into())));
    assert!(ui.shortcut(peel::Shortcut::character('s', false, false), Some("draft")));
    for width in [1280., 390.] {
        ui.resize(width, 740.);
        let stash = ui.node("stash").unwrap();
        assert_eq!(
            stash.control.accessibility_label(),
            Some("Saved prompts (1)")
        );
        assert_eq!(
            stash.control.name(),
            "1",
            "the count is outside the bookmark button"
        );
        assert_eq!(stash.control.expanded(), Some(false));
        assert!(stash.bounds.width <= 48.);
        assert!(ui.input("stash", Input::Activate));
        assert!(ui.node("saved-prompts").is_some());
        assert!(ui.input("close-prompts", Input::Activate));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn footer_parity_hover_highlights_only_the_pointed_button_without_relayout() {
    let (mut ui, _) = window_with_store(Some(FileStore::new(|_, _| Err("unused"), |_| false)));
    let original = ui.backgrounds().to_vec();
    for key in ["attach", "stash", "model"] {
        let bounds = ui.node(key).unwrap().bounds;
        let point = (bounds.x + bounds.width / 2., bounds.y + bounds.height / 2.);
        assert!(
            ui.hover_at(Some(point)),
            "missing composer button hover for {key}"
        );
        assert!(!ui.hover_at(Some((point.0 + 1., point.1))));
        assert_eq!(ui.node(key).unwrap().bounds, bounds);
        let changed: Vec<_> = original
            .iter()
            .zip(ui.backgrounds())
            .filter(|(before, after)| before.color != after.color)
            .map(|(_, fill)| fill.bounds)
            .collect();
        assert_eq!(changed, [bounds]);
        assert!(ui.hover_at(None));
        assert_eq!(ui.backgrounds(), original);
    }
}

#[cfg(target_os = "macos")]
fn header_window(rules: Vec<bruhs_models::logic::keybindings::Keybinding>) -> Session<Sidebar> {
    let (mut model, _) = test_model(None);
    model.terminal.launch = Some(Box::new(|_| panic!("unexpected shell")));
    model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
    model.keybindings = crate::dock::keyboard::Shortcuts::new(rules);
    Session::new(model, 1280., 740.)
}

#[cfg(target_os = "macos")]
#[test]
fn header_toggles_match_desktop_hover_spacing_and_state() {
    let mut ui = header_window(bruhs_models::logic::keybindings::default_keybindings());
    let mut end = None;
    for key in ["details-toggle", "terminal-toggle", "panel-toggle"] {
        let bounds = ui.node(key).unwrap().bounds;
        let original = ui.backgrounds().to_vec();
        assert!(
            ui.hover_at(Some((bounds.x + 14., bounds.y + 14.))),
            "missing header hover for {key}"
        );
        let changed: Vec<_> = original
            .iter()
            .zip(ui.backgrounds())
            .filter(|(a, b)| a.color != b.color)
            .map(|(_, b)| b.bounds)
            .collect();
        assert_eq!(changed.len(), 1, "missing header highlight for {key}");
        let fill = changed[0];
        assert_eq!((fill.width, fill.height), (28., 28.));
        assert_eq!((fill.x, fill.y), (bounds.x + 2., bounds.y + 2.));
        if let Some(right) = end {
            assert_eq!(fill.x - right, 4.);
        }
        end = Some(fill.x + fill.width);
        assert!(ui.hover_at(None));
        assert_eq!(ui.backgrounds(), original);
        assert_eq!(ui.node(key).unwrap().control.expanded(), Some(false));
    }
    assert!(ui.shortcut(peel::Shortcut::character('b', false, true), Some("draft")));
    assert_eq!(
        ui.node("panel-toggle").unwrap().control.expanded(),
        Some(true)
    );
    assert!(ui.node("panel-launcher").is_some());
    assert!(ui.input("panel-toggle", Input::Activate));
    assert_eq!(
        ui.node("panel-toggle").unwrap().control.expanded(),
        Some(false)
    );
    ui.resize(1800., 800.);
    assert_eq!(
        ui.node("details-toggle").unwrap().control.expanded(),
        Some(true)
    );
    assert!(ui.input("details-toggle", Input::Activate));
    assert_eq!(
        ui.node("details-toggle").unwrap().control.expanded(),
        Some(false)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn header_toggles_advertise_only_assigned_shortcuts() {
    use bruhs_models::logic::keybindings::default_keybindings;
    let mut rules = default_keybindings();
    let ui = header_window(rules.clone());
    assert_eq!(
        ui.node("terminal-toggle").unwrap().control.name(),
        "Toggle terminal (⌘J)",
        "missing terminal shortcut hint"
    );
    assert_eq!(
        ui.node("panel-toggle").unwrap().control.name(),
        "Toggle right panel (⌘⌥B)"
    );
    rules.retain(|r| r.command != "terminal.toggle");
    rules
        .iter_mut()
        .find(|r| r.command == "rightPanel.toggle")
        .unwrap()
        .key = "mod+u".into();
    let mut ui = header_window(rules);
    assert_eq!(
        ui.node("terminal-toggle").unwrap().control.name(),
        "Toggle terminal"
    );
    assert_eq!(
        ui.node("panel-toggle").unwrap().control.name(),
        "Toggle right panel (⌘U)"
    );
    assert!(ui.shortcut(peel::Shortcut::character('u', false, false), Some("draft")));
    assert!(ui.node("panel-launcher").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn chat_action_spacing_keeps_the_provider_mark_next_to_the_model() {
    let (mut ui, _) = window();
    for width in [1280., 740., 390.] {
        ui.resize(width, 820.);
        let model = ui.node("model").expect("model chip");
        let Control::Button {
            style: Some(style), ..
        } = &model.control
        else {
            panic!("styled model button");
        };
        assert!(style.svg.is_some());
        if !style.icon_only {
            assert_eq!(
                style.svg_spacing + 2,
                6,
                "model icon separated from its label"
            );
            assert!(style.leading);
            assert_eq!(style.text_padding, Some((10, 0)));
        } else {
            assert_eq!(style.text_padding, None);
        }
        assert!(model
            .control
            .accessibility_label()
            .unwrap()
            .contains("Change model"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn chat_action_spacing_and_hover_match_the_small_desktop_sign_in_buttons() {
    use bruhs_models::logic::cli_login::CliSetupStep;
    let project = bruhs_os::temp::tempdir().unwrap();
    let app = desktop_with_setup(
        project.path(),
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        Some(Account::new(|_, _| {
            std::future::ready(AccountStatus::Needs(CliSetupStep::SignIn))
        })),
        |_| panic!("unexpected submission"),
    )
    .unwrap();
    let mut ui = Session::new(app, 1280., 900.);
    ui.poll_local(|| {});
    for width in [1280., 740., 640.] {
        ui.resize(width, 900.);
        let original = ui.backgrounds().to_vec();
        let mut edge = None;
        for key in ["setup-login", "setup-check"] {
            let button = ui.node(key).unwrap();
            let bounds = button.bounds;
            let Control::Button {
                style: Some(style), ..
            } = &button.control
            else {
                panic!("styled sign-in button");
            };
            assert_eq!(
                style.text.size, 12,
                "sign-in actions need the small desktop type"
            );
            assert!(style.text.font == crate::appearance::small_action().font);
            if let Some(right) = edge {
                assert_eq!(bounds.x - right, 4.);
                assert_eq!(style.svg_size, Some(12));
                assert_eq!(style.svg_spacing + 2, 6);
                assert_eq!(style.text_padding, Some((9, 0)));
            }
            edge = Some(bounds.x + bounds.width);
            assert!(
                ui.hover_at(Some((bounds.x + 4., bounds.y + 4.))),
                "missing hover on {key}"
            );
            let changed: Vec<_> = original
                .iter()
                .zip(ui.backgrounds())
                .filter(|(old, new)| old.color != new.color)
                .map(|(_, new)| new.bounds)
                .collect();
            assert_eq!(changed, [bounds]);
            assert!(ui.hover_at(None));
            assert_eq!(ui.backgrounds(), original);
        }
    }
}

#[test]
fn composer_auto_grow_counts_visual_rows_and_keeps_the_footer_in_place() {
    let (mut ui, log) = window();
    send(&mut ui, "previous turn");
    finish(&log, 0, &mut ui);
    ui.resize(1280., 900.);
    let height = ui.node("draft").unwrap().bounds.height;
    let footer = ui.node("send").unwrap().bounds;
    let text = "word ".repeat(70);
    assert!(ui.input("draft", Input::Edit(text.clone())));
    let wrapped = ui.node("draft").unwrap().bounds.height;
    assert!(wrapped >= height + 60., "soft-wrapped draft did not grow");
    assert_eq!(ui.node("send").unwrap().bounds, footer);
    ui.resize(740., 900.);
    assert!(ui.node("draft").unwrap().bounds.height > wrapped);
    ui.resize(1280., 900.);
    assert_eq!(ui.node("draft").unwrap().bounds.height, wrapped);
    assert_eq!(draft(&ui), text);
    for (draft, extra) in [
        ("first\nsecond", 0.),
        ("first\r\nsecond\r\n", 20.),
        ("1\n2\n3\n4\n5\n6", 80.),
        ("1\n2\n3\n4\n5\n6\n7\n8\n9\n10", 160.),
        ("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12", 160.),
        ("", 0.),
    ] {
        assert!(ui.input("draft", Input::Edit(draft.into())));
        assert_eq!(
            ui.node("draft").unwrap().bounds.height,
            height + extra,
            "{draft:?}"
        );
        assert_eq!(ui.node("send").unwrap().bounds, footer);
    }
}

#[test]
fn composer_auto_grow_bounds_pasted_text_in_short_windows() {
    let (mut ui, _) = window();
    let text = "x".repeat(40_000);
    for width in [390., 740., 1280.] {
        ui.resize(width, 900.);
        let base = ui.node("draft").unwrap().bounds.height;
        assert!(ui.input("draft", Input::Edit(text.clone())));
        assert_eq!(
            ui.node("draft").unwrap().bounds.height,
            base + 160.,
            "long token must fill ten rows"
        );
        ui.resize(width, 360.);
        let editor = ui.node("draft").unwrap().bounds;
        let send = ui.node("send").unwrap().bounds;
        assert!(editor.height < base + 160.);
        assert!(editor.height >= base && editor.y >= 0.);
        assert!(editor.y + editor.height <= send.y);
        assert!(send.y + send.height <= 360.);
        assert_eq!(draft(&ui), text);
        assert!(ui.input("draft", Input::Edit(String::new())));
    }
}

#[test]
fn composer_auto_grow_matches_the_prompt_font_wrap_boundary() {
    let (mut ui, _) = window();
    let initial = ui.node("draft").unwrap().bounds;
    assert_eq!(initial.width, 734.);
    for (count, growth) in [(162, 0.), (163, 20.), (243, 20.), (244, 40.)] {
        assert!(ui.input("draft", Input::Edit("x".repeat(count))));
        assert_eq!(
            ui.node("draft").unwrap().bounds.height,
            initial.height + growth,
            "the measured prompt width fits 81 glyphs per row"
        );
    }
    let Control::Editor {
        style: Some(style), ..
    } = &ui.node("draft").unwrap().control
    else {
        panic!("styled composer");
    };
    assert_eq!(style.line_height, Some(20.));
}

#[cfg(target_os = "macos")]
#[test]
fn composer_auto_grow_uses_textkit_for_fallback_fonts_and_combining_marks() {
    let (mut ui, _) = window();
    let initial = ui.node("draft").unwrap().bounds.height;
    for (text, growth) in [
        ("好".repeat(140), 20.),
        ("e\u{301}".repeat(100), 0.),
        ("👩‍💻".repeat(100), 20.),
        ("好\r\n\r\n".to_owned(), 20.),
        ("好".repeat(600), 160.),
        ("好".repeat(100), 0.),
    ] {
        assert!(ui.input("draft", Input::Edit(text)));
        assert_eq!(
            ui.node("draft").unwrap().bounds.height,
            initial + growth,
            "draft growth must count shaped lines"
        );
    }
}

#[test]
fn composer_model_and_effort_use_the_regular_small_label_face() {
    let app = build(
        "Example".into(),
        None,
        "claude-sonnet-4-6".into(),
        Box::new(|_| panic!("no turn during layout")),
    );
    let ui = Session::new(app, 1280., 820.);
    for name in ["model", "effort"] {
        let Control::Button {
            style: Some(style), ..
        } = &ui.node(name).expect("footer chip").control
        else {
            panic!("styled chip")
        };
        assert!(
            style.text.font == crate::appearance::small_label().font,
            "composer chip uses a heavier face than the desktop footer: {name}"
        );
        assert_eq!(style.text.size, 12);
    }
}

#[test]
fn composer_shortcut_moves_from_search_to_effort_before_closing() {
    let (mut app, log) = test_model(None);
    app.threads.get_mut(&app.current).unwrap().model =
        crate::model_picker::Selection::new("gpt-5.5".into());
    let mut ui = Session::new(app, 1280., 820.);
    let effort = peel::Shortcut::character('e', true, false);
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    assert!(ui.shortcut(peel::Shortcut::character('m', true, false), Some("draft")));
    assert_eq!(ui.take_focus(), Some("model-query"));
    assert!(ui.input("model-query", Input::Edit("5.4".into())));
    assert!(ui.node("model-options").is_some());
    assert!(ui.shortcut(effort, Some("model-query")));
    assert_eq!(
        ui.take_focus(),
        Some("model-options"),
        "effort shortcut closed the filtered model picker"
    );
    assert!(
        matches!(&ui.node("model-query").unwrap().control, Control::Field { value, .. } if value == "5.4")
    );
    assert!(ui.shortcut(effort, Some("model-options")));
    assert!(ui.node("model-query").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert_eq!(draft(&ui), "keep 🍊");
    assert_eq!(ui.node("model").unwrap().control.name(), "GPT-5.5");
    assert!(log.borrow().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn composer_shortcut_hint_tracks_the_active_model_binding() {
    use bruhs_models::logic::keybindings::default_keybindings;
    let mut rules = default_keybindings();
    let tip = |ui: &Session<Sidebar>| {
        ui.node("model")
            .unwrap()
            .control
            .accessibility_label()
            .unwrap()
            .to_owned()
    };
    let mut ui = header_window(rules.clone());
    for width in [1280., 390.] {
        ui.resize(width, 740.);
        assert!(
            tip(&ui).ends_with(" (⌘⇧M)"),
            "model button omits the picker shortcut"
        );
    }
    let index = rules
        .iter()
        .position(|r| r.command == "model.picker")
        .unwrap();
    rules[index].key = "mod+u".into();
    let mut ui = header_window(rules.clone());
    assert!(tip(&ui).ends_with(" (⌘U)"));
    assert!(ui.shortcut(peel::Shortcut::character('u', false, false), Some("draft")));
    assert_eq!(ui.take_focus(), Some("model-query"));
    rules[index].when = Some("composerFocus".into());
    assert!(!tip(&header_window(rules.clone())).contains('⌘'));
    rules[index].when = None;
    let mut conflict = rules[index].clone();
    conflict.command = "sidebar.toggle".into();
    rules.push(conflict);
    assert!(!tip(&header_window(rules)).contains('⌘'));
}

#[test]
fn composer_shortcut_does_not_offer_permissions_as_effort() {
    let (mut ui, _) = window();
    assert!(ui.node("effort").is_none());
    let effort = peel::Shortcut::character('e', true, false);
    assert!(
        !ui.shortcut(effort, Some("draft")),
        "model without options opened the effort menu"
    );
    assert!(ui.input("model", Input::Activate));
    assert_eq!(ui.take_focus(), Some("model-query"));
    assert!(!ui.shortcut(effort, Some("model-query")));
    assert!(ui.node("model-query").is_some());
    assert_eq!(ui.take_focus(), None);
}

#[test]
fn composer_shortcut_waits_for_choices_unless_search_resumes() {
    use bruhs_models::delivery::writer_catalog::WriterCatalog;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let model = desktop_with_catalog(
        dir.path(),
        "gpt-5.5".into(),
        |_| Ok(WriterCatalog::saved_model_metadata()),
        |_| panic!("picker must not send"),
    )
    .unwrap();
    let mut ui = Session::new(model, 1280., 740.);
    for resume in [false, true] {
        assert!(ui.input("model", Input::Activate));
        assert_eq!(ui.take_focus(), Some("model-query"));
        let catalog = ui.take_requests().pop().unwrap();
        assert!(ui.input("model-query", Input::Edit("5".into())));
        assert!(ui.shortcut(
            peel::Shortcut::character('e', true, false),
            Some("model-query")
        ));
        assert!(ui.node("model-loading").is_some());
        assert!(ui.take_requests().is_empty());
        if resume {
            assert!(ui.input("model-query", Input::Edit("5.4".into())));
        }
        assert!(ui.complete(catalog.run().unwrap()));
        assert_eq!(
            ui.take_focus(),
            Some(if resume {
                "model-query"
            } else {
                "model-options"
            })
        );
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("draft"));
    }
}

#[test]
fn composer_shortcut_keeps_search_focus_if_the_catalog_removes_effort() {
    use bruhs_models::delivery::writer_catalog::WriterCatalog;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let model = desktop_with_catalog(
        dir.path(),
        "gpt-5.5".into(),
        |_| {
            let mut catalog = WriterCatalog::saved_model_metadata();
            catalog
                .models
                .iter_mut()
                .find(|m| m.id == "gpt-5.5")
                .unwrap()
                .options
                .clear();
            Ok(catalog)
        },
        |_| panic!("picker must not send"),
    )
    .unwrap();
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.shortcut(peel::Shortcut::character('e', true, false), Some("draft")));
    let catalog = ui.take_requests().pop().unwrap();
    assert!(ui.complete(catalog.run().unwrap()));
    assert_eq!(
        ui.take_focus(),
        Some("model-query"),
        "late catalog redirected effort to permissions"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn composer_auto_grow_measures_visible_markdown() {
    let (mut ui, _) = window();
    let initial = ui.node("draft").unwrap().bounds.height;
    for (text, growth, reason) in [
        (
            format!("**{}**\nlast", "x".repeat(79)),
            0.,
            "hidden delimiters added a blank row",
        ),
        (
            format!("- [ ] {}\nlast", "x".repeat(76)),
            0.,
            "task source added a blank row",
        ),
        (
            format!("9. {}\n10. next", "x".repeat(78)),
            20.,
            "ordered list gutter clipped the last row",
        ),
    ] {
        assert!(ui.input("draft", Input::Edit(text.clone())));
        assert_eq!(
            ui.node("draft").unwrap().bounds.height,
            initial + growth,
            "{reason}"
        );
        assert_eq!(draft(&ui), text);
    }
}

#[test]
fn composer_auto_grow_plain_mode_counts_literal_markers() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("desktop-state.json");
    std::fs::write(&path, r#"{"threads":[],"composer_rich_text":false}"#).unwrap();
    let (app, _) = test_model(None);
    let app = recovery::open_store(app, dir.path(), &path).unwrap();
    let mut ui = Session::new(app, 1280., 740.);
    let initial = ui.node("draft").unwrap().bounds.height;
    let source = format!("**{}**\nlast", "x".repeat(79));
    assert!(ui.input("draft", Input::Edit(source.clone())));
    assert_eq!(ui.node("draft").unwrap().bounds.height, initial + 20.);
    assert_eq!(draft(&ui), source);
}

#[cfg(target_os = "macos")]
#[test]
fn composer_language_places_a_control_on_each_fence() {
    let (mut ui, _) = window();
    let source = "🍎\n```py\npass\n```\n\n~~~js title=demo\nlet fruit = \"🍊 café\";\n~~~\nDone";
    assert!(ui.input("draft", Input::Edit(source.into())));
    assert!(
        ui.node("draft-language").is_none(),
        "language picker still takes a separate composer row"
    );
    assert_eq!(draft(&ui), source);
}

fn draft_token(ink: peel::Rgb, background: peel::Rgb) -> peel::Rgb {
    let color = |peel::Rgb(r, g, b)| bruhs_models::theme::color::Rgb::from_rgba8([r, g, b, 255]);
    peel::Rgb::from_hex(color(ink).contrasting(color(background), 4.5).to_hex())
}

#[test]
fn composer_syntax_follows_the_language() {
    let (mut ui, _) = window();
    let source = "🍊\n```rs title=example\nfn greet(name: String) {\n    let count = 42; // café\n    println!(\"Hello 🍎\");\n}\n```";
    assert!(ui.input("draft", Input::Edit(source.into())));
    let syntax = crate::appearance::transcript().layout.unwrap().code.syntax;
    let peel::Control::Editor {
        style: Some(style),
        presentation: Some(paint),
        ..
    } = &ui.node("draft").unwrap().control
    else {
        unreachable!()
    };
    let style = style.clone();
    let paint = *paint;
    let layout = (paint.render)(source, &style, paint.accent);
    for (text, index) in [
        ("fn", 2),
        ("greet", 4),
        ("String", 5),
        ("42", 3),
        ("// café", 0),
        ("\"Hello 🍎\"", 1),
    ] {
        let start = source.find(text).unwrap();
        let token = layout
            .spans
            .iter()
            .find(|s| s.range.contains(&start))
            .expect("draft skipped syntax highlighting");
        assert_eq!(&source[token.range.clone()], text);
        assert_eq!(
            token.style.foreground,
            Some(draft_token(syntax[index], layout.headers[0].background))
        );
    }
    assert_eq!(
        style.text.foreground,
        Some(peel::Rgb::from_hex(
            crate::appearance::transcript().palette.text[0]
        )),
        "composer must use the primary text color"
    );
    let mut inverted = style.as_ref().clone();
    inverted.text.foreground = Some(peel::Rgb(0, 0, 0));
    let layout = (paint.render)(source, &inverted, paint.accent);
    let color = |peel::Rgb(r, g, b)| bruhs_models::theme::color::Rgb::from_rgba8([r, g, b, 255]);
    let background = color(layout.headers[0].background);
    for span in &layout.spans {
        if layout.headers[0].body.contains(&span.range.start) {
            assert!(
                color(span.style.foreground.unwrap()).contrast(background) >= 4.5,
                "custom field made code unreadable"
            );
        }
    }
    let input = Input::EditorHeader(Some("🍊\n".len()), None);
    assert!(ui.input_with_selection("draft", input, |_| Some((source.into(), 0..4))));
    assert!(ui.input("language-search", Input::Edit("plaintext".into())));
    assert!(ui.input("language-search", Input::Activate));
    let plain = source.replace("```rs", "```text");
    assert_eq!(draft(&ui), plain);
    assert_eq!(ui.take_editor_selection(), Some(("draft", Some(0..4))));
    let layout = (paint.render)(&plain, &style, paint.accent);
    assert!(!layout
        .spans
        .iter()
        .any(|s| layout.headers[0].body.contains(&s.range.start)));
}

#[cfg(target_os = "macos")]
#[test]
fn composer_compact_code_adapts_to_available_space() {
    let (mut ui, _) = window();
    let initial = ui.node("draft").unwrap().bounds.height;
    let short = "```rs\nfn main() {}\n```";
    assert!(ui.input("draft", Input::Edit(short.into())));
    assert_eq!(
        ui.node("draft").unwrap().bounds.height,
        initial + 20.,
        "short snippet wasted a full header row"
    );
    let mixed = "```py\nprint('🍊')\n```\n```js\nconst count = 42;\n```";
    assert!(ui.input("draft", Input::Edit(mixed.into())));
    assert_eq!(ui.node("draft").unwrap().bounds.height, initial + 80.);
    for source in ["```rs\nfn f() {\n}\n```", "```py\n# step\npass\n```"] {
        assert!(ui.input("draft", Input::Edit(source.into())));
        assert_eq!(
            ui.node("draft").unwrap().bounds.height,
            initial + 60.,
            "multiline needs a separate language row"
        );
    }
    let near = format!("```javascript\nconst label = '{}';\n```", "a".repeat(43));
    assert!(ui.input("draft", Input::Edit(near.clone())));
    assert_eq!(ui.node("draft").unwrap().bounds.height, initial + 20.);
    ui.resize(590., 740.);
    assert!(
        ui.node("draft").unwrap().bounds.height >= initial + 40.,
        "menu must clear long code when narrow"
    );
    ui.resize(1280., 740.);
    assert_eq!(ui.node("draft").unwrap().bounds.height, initial + 20.);
    assert_eq!(draft(&ui), near);
}

#[cfg(target_os = "macos")]
#[test]
fn composer_compact_viewport_fits_the_last_row() {
    let (mut ui, _) = window();
    let normal = ui.node("draft").unwrap().bounds.height;
    for width in [590., 460., 620., 1280.] {
        ui.resize(width, 740.);
        for (source, extra) in [
            ("abc\nxyz", 0.),
            ("a\nb\nc", 20.),
            ("1\n2\n3\n4\n5\n6\n7\n8\n9\n10", 160.),
        ] {
            assert!(ui.input("draft", Input::Edit(source.into())));
            assert_eq!(
                ui.node("draft").unwrap().bounds.height,
                normal + extra,
                "compact composer fell one point short at {width}"
            );
        }
    }
}

#[test]
fn queue_parity_highlights_only_the_edited_prompt() {
    let (mut ui, log) = window();
    send(&mut ui, "running");
    send(&mut ui, "older");
    send(&mut ui, "newer");
    let first = queued(&ui)[0].0;
    let second = queued(&ui)[1].0;
    fn selected(ui: &Session<impl App>) -> Option<u64> {
        ui.node("queued").unwrap().selected
    }
    assert_eq!(
        selected(&ui),
        None,
        "idle queue incorrectly highlights the first prompt"
    );
    assert!(ui.input("draft", Input::Edit("unsent 🍊".into())));
    assert!(ui.input("queued", Input::Activate));
    assert_eq!(draft(&ui), "older");
    assert_eq!(selected(&ui), Some(first));
    assert!(ui.input("queue-cancel", Input::Activate));
    assert_eq!(selected(&ui), None);
    assert_eq!(draft(&ui), "unsent 🍊");
    assert!(ui.input("queued", Input::Down));
    assert_eq!(selected(&ui), Some(first));
    assert!(ui.input("queued", Input::Down));
    assert_eq!(selected(&ui), Some(second));
    assert!(ui.input("queued", Input::Activate));
    assert_eq!(draft(&ui), "newer");
    assert!(ui.input("queued", Input::ContextMenu(second, "queued-earlier")));
    assert_eq!(queued(&ui)[0].0, second);
    assert_eq!(selected(&ui), Some(second));
    assert!(ui.input("draft", Input::Edit("revised".into())));
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Text("chunk".into()));
    ui.poll_local(|| {});
    assert_eq!(selected(&ui), Some(second));
    assert!(ui.input("queue-save", Input::Activate));
    assert_eq!(selected(&ui), None);
    assert_eq!(draft(&ui), "unsent 🍊");
    assert_eq!(queued(&ui)[0].1, "revised");
    assert!(ui.input("queued", Input::ContextMenu(first, "queued-edit")));
    assert_eq!(selected(&ui), Some(first));
    assert_eq!(draft(&ui), "older");
    assert!(ui.input("queue-cancel", Input::Activate));
    assert_eq!(selected(&ui), None);
    assert_eq!(log.borrow().len(), 1);
}

#[test]
fn queue_parity_keeps_the_queue_inside_the_composer() {
    let (mut ui, _) = window();
    send(&mut ui, "running");
    send(&mut ui, "pending");
    for width in [1280., 640., 390., 320.] {
        ui.resize(width, 740.);
        for editing in [false, true] {
            if editing {
                assert!(ui.input("queued", Input::Activate));
            }
            let frame = ui
                .backgrounds()
                .iter()
                .find(|b| b.radius == bruhs_ui::tokens::CHAT_COMPOSER_RADIUS)
                .unwrap()
                .bounds;
            let queue = ui.node("queued").unwrap().bounds;
            assert!(
                queue.y > frame.y && queue.y + queue.height < frame.y + frame.height,
                "queued rows must share the composer surface at {width}: {queue:?} in {frame:?}"
            );
            assert!(queue.x > frame.x && queue.x + queue.width < frame.x + frame.width);
            assert!(queue.y + queue.height <= ui.node("draft").unwrap().bounds.y);
            assert!(ui.node("reply").unwrap().bounds.height >= 48.);
            if editing {
                assert!(queue.y + queue.height <= ui.node("queue-save").unwrap().bounds.y);
                assert!(ui.input("queue-cancel", Input::Activate));
            }
        }
    }
}

#[test]
fn embedded_expressions_match_in_drafts_and_partial_replies() {
    let (mut ui, _) = window();
    let prose = crate::appearance::transcript();
    let syntax = prose.layout.unwrap().code.syntax;
    for suffix in ["", "}`;", "}`;\n```"] {
        let fence = format!("🍊\n\n```ts\nconst path = `/users/${{id.toString(){suffix}");
        assert!(ui.input("draft", Input::Edit(fence.clone())));
        let peel::Control::Editor {
            style: Some(style),
            presentation: Some(paint),
            ..
        } = &ui.node("draft").unwrap().control
        else {
            unreachable!()
        };
        let layout = (paint.render)(&fence, style, paint.accent);
        let reply = prose.stream(&fence).snapshot();
        let text = reply.text();
        assert_eq!(text, fence.replace("```ts\n", "").trim_end_matches("\n```"));
        for (token, index) in [("const", 2), ("/users/", 1), ("toString", 4)] {
            let start = fence.find(token).unwrap();
            let span = layout
                .spans
                .iter()
                .find(|span| span.range.contains(&start))
                .unwrap();
            assert_eq!(
                span.style.foreground,
                Some(draft_token(syntax[index], layout.headers[0].background)),
                "composer lost {token}"
            );
            let start = text.find(token).unwrap();
            let runs = reply.runs();
            let run = runs.iter().find(|run| run.bytes.contains(&start)).unwrap();
            assert_eq!(
                run.style.foreground,
                Some(syntax[index]),
                "reply lost {token}"
            );
        }
        assert_eq!(draft(&ui), fence);
    }
}
