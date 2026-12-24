use crate::chat::{desktop_with_files, DesktopServices, FileStore};
use bruhs_ui::tokens::{ThemeFamily, ThemeMode};
use peel::{App, Control, Input, Rgb, Session};
use serde_json::{json, Value};

pub(super) fn snapshot(mut workspace: Value) -> Session<crate::Sidebar> {
    workspace["threads"] = json!([{
        "id":"a", "title":"One", "project_name":"",
        "messages":[{
            "role":"assistant", "thinking":"Review notes", "content":"[Notes](https://example.org)"
        }]
    }]);
    let bytes = serde_json::to_vec(&workspace).unwrap();
    let model = crate::snapshot::decode(&bytes, bruhs_models::EpochMs::now()).unwrap();
    Session::new(model, 1280., 740.)
}

pub(super) fn assert_palette(ui: &Session<impl App>, family: ThemeFamily, mode: ThemeMode) {
    assert_colors(ui, family.palette(mode), mode);
}

fn assert_colors(ui: &Session<impl App>, palette: &bruhs_ui::tokens::Palette, mode: ThemeMode) {
    let theme = ui.model().theme().unwrap();
    assert_eq!(theme.dark, mode == ThemeMode::Dark);
    assert_eq!(theme.window, Rgb::from_hex(palette.surface[0]));
    assert_eq!(theme.surface, Rgb::from_hex(palette.surface[1]));
    assert_eq!(
        theme.checks.unwrap().selected,
        Rgb::from_hex(palette.accent[4])
    );
    let Control::Editor {
        style: Some(style), ..
    } = &ui.node("draft").unwrap().control
    else {
        panic!("expected styled composer")
    };
    assert_eq!(style.text.foreground, Some(Rgb::from_hex(palette.text[0])));
}

#[test]
fn interleaved_snapshots_rebuild_transcripts_with_their_own_palettes() {
    let open = |scheme| {
        snapshot(json!({
            "appearance":{"scheme":scheme, "light_theme":"ocean", "dark_theme":"iris"}
        }))
    };
    let mut light = open("light");
    let mut dark = open("dark");
    for expanded in [true, false] {
        for (ui, family, mode) in [
            (&mut light, ThemeFamily::Ocean, ThemeMode::Light),
            (&mut dark, ThemeFamily::Iris, ThemeMode::Dark),
        ] {
            assert!(crate::snapshot::toggle_activity(ui));
            assert_palette(ui, family, mode);
            let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
                panic!("expected a transcript")
            };
            assert_eq!(text.text().contains("Review notes"), expanded);
            let link = text
                .runs()
                .into_iter()
                .find(|run| run.style.underline)
                .unwrap();
            assert_eq!(
                link.style.foreground,
                Some(Rgb::from_hex(family.palette(mode).accent[3]))
            );
        }
    }
}

#[test]
fn absent_or_invalid_snapshot_appearance_keeps_dark_bruhs() {
    for workspace in [
        json!({}),
        json!({"appearance":false}),
        json!({"appearance":{"scheme":"invalid"}}),
        json!({"appearance":{"scheme":"dark", "dark_theme":"retired"}}),
    ] {
        assert_palette(&snapshot(workspace), ThemeFamily::Bruhs, ThemeMode::Dark);
    }
}

#[test]
fn live_desktop_uses_the_supplied_appearance_for_the_composer() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
    let services = DesktopServices::from(files).with_appearance(&json!({
        "scheme":"light", "light_theme":"grove", "dark_theme":"ember", "contrast":112
    }));
    let app = desktop_with_files(
        None,
        Some(dir.path()),
        "codex/fixture".into(),
        |_| panic!("unexpected catalog request"),
        None,
        services,
        |_| panic!("unexpected turn"),
    )
    .unwrap();
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("Preview".into())));
    let mut palette = *ThemeFamily::Grove.palette(ThemeMode::Light);
    if cfg!(target_os = "macos") {
        palette.surface[..2].copy_from_slice(&[0xf9f6f2, 0xfaf8f5]);
        palette.accent[4] = 0x2e3e15;
        palette.text[0] = 0x100d0a;
    }
    assert_colors(&ui, &palette, ThemeMode::Light);
}

#[test]
fn nested_desktop_rendering_restores_the_outer_theme_and_mobile_defaults() {
    let before = super::theme();
    for (id, family) in [
        ("bruhs", ThemeFamily::Bruhs),
        ("grove", ThemeFamily::Grove),
        ("ocean", ThemeFamily::Ocean),
        ("ember", ThemeFamily::Ember),
        ("iris", ThemeFamily::Iris),
    ] {
        let outer = super::Desktop::from_saved(&json!({"scheme":"light", "light_theme":id}));
        let _outer = outer.enter();
        let expected = *family.palette(ThemeMode::Light);
        assert_eq!(super::prose().palette, expected);
        {
            let _nested = super::Desktop::default().enter();
            assert!(super::theme() == before);
        }
        assert_eq!(super::prose().palette, expected);
        assert!(super::theme_for(ThemeMode::Dark) == before);
    }
    assert!(super::theme() == before);
}

fn saved_colors() -> Value {
    json!({
        "light":"dawn", "dark":"night",
        "themes":[
            {"bruhs-theme":1, "name":"Night","modes":{"dark":{"canvas":"bad literal"}}},
            {"bruhs-theme":1, "name":"Night","modes":{"dark":{
                "canvas":"#152235", "surface":"#233653", "accent":"#8bdfff",
                "accent-fill":"#2456ad","text":"#c0deff","text-body":"#a0bedd","sidebar":"#132332",
                "field":"#253847", "ring":"#5689ac"
            }}},
            {"bruhs-theme":1, "name":"Night","modes":{"dark":{"canvas":"#000000"}}},
            {"bruhs-theme":1, "name":"Dawn","modes":{"light":{"canvas":"#fff6f2"}}}
        ]
    })
}

#[test]
fn custom_theme_colors_survive_thread_rendering_and_stay_window_local() {
    let open = |scheme| {
        snapshot(json!({
            "appearance":{"scheme":scheme,"dark_theme":"ember"},
            "custom_themes":saved_colors(),
        }))
    };
    let mut dark = open("dark");
    let light = open("light");
    for _ in 0..2 {
        assert!(crate::snapshot::toggle_activity(&mut dark));
        let theme = dark.model().theme().unwrap();
        assert_eq!(
            theme.window,
            Rgb::from_hex(0x152235),
            "ignored selected custom canvas"
        );
        assert_eq!(theme.surface, Rgb::from_hex(0x233653));
        assert_eq!(theme.checks.unwrap().selected, Rgb::from_hex(0x2456ad));
        assert_custom_chrome(&dark);
        assert_eq!(
            light.model().theme().unwrap().window,
            Rgb::from_hex(0xfff6f2)
        );
        let Control::Document { text, .. } = &dark.node("reply").unwrap().control else {
            panic!("expected a transcript")
        };
        assert_eq!(
            text.runs()
                .into_iter()
                .find(|run| run.style.underline)
                .unwrap()
                .style
                .foreground,
            Some(Rgb::from_hex(0x8bdfff))
        );
    }
}

fn assert_custom_chrome(ui: &Session<impl App>) {
    let backgrounds = ui.backgrounds();
    assert_eq!(backgrounds[0].color, Rgb::from_hex(0x132332));
    for (radius, color) in [
        (bruhs_ui::tokens::CHAT_COMPOSER_RADIUS, 0x5689ac),
        (bruhs_ui::tokens::CHAT_COMPOSER_RADIUS - 1, 0x253847),
    ] {
        assert!(backgrounds
            .iter()
            .any(|b| b.radius == radius && b.color == Rgb::from_hex(color)));
    }
    let Control::Editor {
        style: Some(style), ..
    } = &ui.node("draft").unwrap().control
    else {
        panic!("expected styled composer")
    };
    assert_eq!(style.text.foreground, Some(Rgb::from_hex(0xc0deff)));
}

#[test]
fn custom_theme_invalid_library_missing_selection_and_wrong_mode_use_saved_preset() {
    let mut wrong_mode = saved_colors();
    wrong_mode["dark"] = json!("dawn");
    for library in [
        json!(false),
        json!({"themes":[],"dark":"gone"}),
        json!({"dark":5}),
        wrong_mode,
    ] {
        let ui = snapshot(json!({
            "appearance":{"scheme":"dark","dark_theme":"ocean"},
            "custom_themes":library
        }));
        assert_palette(&ui, ThemeFamily::Ocean, ThemeMode::Dark);
    }
}

#[test]
fn custom_theme_applies_to_live_launch_and_composer_edits() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
    let services = DesktopServices::from(files)
        .with_appearance(&json!({"scheme":"dark","dark_theme":"iris"}))
        .with_custom_themes(Some(saved_colors()));
    let app = desktop_with_files(
        None,
        Some(dir.path()),
        "codex/fixture".into(),
        |_| panic!("unexpected catalog request"),
        None,
        services,
        |_| panic!("unexpected turn"),
    )
    .unwrap();
    let mut ui = Session::new(app, 1280., 740.);
    assert_custom_chrome(&ui);
    assert!(ui.input("draft", Input::Edit("Preview".into())));
    assert_custom_chrome(&ui);
}

#[test]
fn custom_theme_field_paints_editor_and_composer_as_one_surface() {
    let ui = snapshot(json!({
        "appearance":{"scheme":"dark"},
        "custom_themes":{"dark":"ink","themes":[
            {"bruhs-theme":1,"name":"Ink","modes":{"dark":{"surface":"#233653","field":"#253847"}}}
        ]}
    }));
    let Control::Editor {
        style: Some(style), ..
    } = &ui.node("draft").unwrap().control
    else {
        panic!("expected styled composer")
    };
    let fill = Rgb::from_hex(0x253847);
    assert_eq!(
        style.fill,
        Some(fill),
        "native editor covers the custom field"
    );
    assert!(ui
        .backgrounds()
        .iter()
        .any(|b| b.color == fill && b.radius == bruhs_ui::tokens::CHAT_COMPOSER_RADIUS - 1));
}

#[test]
fn custom_theme_inputs_share_a_readable_field_across_settings_and_tasks() {
    let mut ui = snapshot(json!({
        "appearance":{"scheme":"dark"},
        "custom_themes":{"dark":"paper","themes":[
            {"bruhs-theme":1,"name":"Paper","modes":{"dark":{
                "field":"#fffdfc","text-body":"#efefef","text":"#fefefe",
                "ring":"#795533","field-placeholder":"#444455"
            }}}
        ]}
    }));
    let check = |ui: &Session<_>, key| {
        let style = match &ui.node(key).unwrap().control {
            Control::Field { style, .. } => style.as_deref(),
            Control::Editor { style, .. } => style.as_deref(),
            _ => panic!("expected an editable field"),
        }
        .expect("input ignored custom field colors");
        assert_eq!(style.fill, Some(Rgb::from_hex(0xfffdfc)), "{key}");
        assert_eq!(
            style.text.foreground,
            Some(Rgb::from_hex(0)),
            "unreadable {key}"
        );
    };
    assert!(ui.input("settings", Input::Activate));
    check(&ui, "settings-search");
    assert!(ui.input("settings-keyboard", Input::Activate));
    check(&ui, "keyboard-search");
    assert!(ui.input("settings-close", Input::Activate));
    check(&ui, "draft");
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    check(&ui, "task-title");
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    for key in ["task-detail-title", "task-body", "task-detail-due"] {
        check(&ui, key);
    }
}

#[test]
fn custom_theme_composer_actions_stay_legible_on_a_light_field_in_dark_mode() {
    let mut ui = snapshot(json!({
        "appearance":{"scheme":"dark"},
        "custom_themes":{"dark":"snow","themes":[
            {"bruhs-theme":1,"name":"Snow","modes":{"dark":{
                "field":"white","text":"white","text-body":"white",
                "text-secondary":"white","text-tertiary":"white"
            }}}
        ]}
    }));
    assert!(ui.input("draft", Input::Edit("```sh\npwd\n```".into())));
    for key in ["stash", "model", "effort", "draft-language"] {
        if key == "draft-language" && cfg!(target_os = "macos") {
            let Control::Editor {
                style: Some(style),
                presentation: Some(paint),
                value,
                ..
            } = &ui.node("draft").unwrap().control
            else {
                unreachable!()
            };
            let layout = (paint.render)(value, style, paint.accent);
            assert_eq!(layout.headers[0].text.foreground, Some(Rgb::from_hex(0)));
            continue;
        }
        let Control::Button {
            style: Some(style), ..
        } = &ui.node(key).unwrap().control
        else {
            panic!("expected a styled action")
        };
        assert_eq!(
            style.text.foreground,
            Some(Rgb::from_hex(0)),
            "unreadable composer action {key}"
        );
    }
}

#[test]
fn task_fields_composite_over_the_panel_instead_of_the_canvas() {
    let mut ui = snapshot(json!({"appearance":{"scheme":"dark"}}));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    let check = |ui: &Session<_>, key| {
        let fill = match &ui.node(key).unwrap().control {
            Control::Field { style, .. } | Control::Editor { style, .. } => {
                style.as_ref().and_then(|style| style.fill)
            }
            _ => panic!("expected a task field"),
        };
        assert_eq!(
            fill,
            Some(Rgb(40, 37, 34)),
            "task field did not composite over the panel: {key}"
        );
    };
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    ui.resize(1280., 900.);
    for key in [
        "task-body",
        "task-detail-title",
        "task-detail-due",
        "task-cycle",
        "task-waiting-on",
    ] {
        check(&ui, key);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn saved_prompt_count_remains_visible_on_a_light_composer() {
    let mut ui = snapshot(json!({
        "appearance":{"scheme":"dark"},
        "custom_themes":{"dark":"snow","themes":[
            {"bruhs-theme":1,"name":"Snow","modes":{"dark":{
                "field":"white","text":"white","text-body":"white"
            }}}
        ]}
    }));
    assert!(ui.input("draft", Input::Edit("Review the changes".into())));
    assert!(ui.shortcut(peel::Shortcut::character('s', false, false), Some("draft")));
    let Control::Button { style, title, .. } = &ui.node("stash").unwrap().control else {
        panic!("expected saved prompt count")
    };
    assert_eq!(title.as_str(), "1");
    assert_eq!(
        style.as_deref().and_then(|s| s.text.foreground),
        Some(Rgb(0, 0, 0)),
        "unreadable saved prompt count"
    );
}

#[test]
fn modal_backdrops_use_the_window_theme_without_dimming_menus() {
    for scheme in ["light", "dark"] {
        let mut ui = snapshot(json!({"appearance":{"scheme":scheme}}));
        fn check(ui: &Session<impl App>, alpha: u8) {
            let window = ui.model().theme().unwrap().window;
            assert!(ui.dialog_bounds().is_some());
            assert_eq!(
                ui.model().dialog_backdrop(),
                Some((window, alpha)),
                "modal backdrop ignored the window theme"
            );
        }
        assert!(ui.input("settings", Input::Activate));
        check(&ui, 179);
        assert!(ui.input("settings-close", Input::Activate));
        assert!(ui.input("apps", Input::Activate));
        check(&ui, 0);
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("task-new", Input::Activate));
        check(&ui, 179);
        assert!(ui.input("task-title", Input::Edit("Keep me".into())));
        assert!(ui.input("task-create", Input::Activate));
        assert!(ui.input("task-list", Input::Open(0)));
        assert!(ui.input("task-detail-due-picker", Input::Activate));
        check(&ui, 0);
        assert!(ui.dismiss_dialog());
        assert!(ui.input("task-delete", Input::Activate));
        check(&ui, 179);
        assert_eq!(ui.take_focus(), Some("remove-cancel"));
        let bounds = ui.dialog_bounds().unwrap();
        assert!(ui
            .backgrounds()
            .iter()
            .any(|fill| fill.bounds == bounds && fill.radius == 22));
        assert!(ui.input("remove-cancel", Input::Activate));
        assert_eq!(ui.take_focus(), Some("task-delete"));
        assert!(
            matches!(&ui.node("task-detail-title").unwrap().control, Control::Field {value, ..} if value == "Keep me")
        );
    }
}

#[test]
fn copied_list_items_start_with_their_marker() {
    let mut buffer = peel::TextBuffer::default();
    super::transcript().append(
        &mut buffer,
        &bruhs_ui::text::document::parse_markdown("1. First\n2. Second\n\n- Loose"),
    );
    let text = buffer.snapshot().text();
    let gap = if cfg!(any(target_os = "macos", target_os = "ios")) {
        "\t"
    } else {
        " "
    };
    for item in ["1.", "2.", "•"] {
        assert!(
            text.lines()
                .any(|line| line.starts_with(&format!("{item}{gap}"))),
            "{item} in {text:?}"
        );
    }
}

#[test]
fn effort_display_restores_bars_and_updates_the_accessible_choice() {
    let workspace = json!({
        "appearance":{"scheme":"dark","effort_label":false},
        "threads":[{"id":"first","title":"Example","project_name":"","messages":[],
            "model_id":"gpt-5.5","model_options":{"effort":"medium"}}]
    });
    let bytes = serde_json::to_vec(&workspace).unwrap();
    let app = crate::snapshot::decode(&bytes, bruhs_models::EpochMs::now()).unwrap();
    let mut ui = Session::new(app, 1280., 740.);
    let effort = ui.node("effort").unwrap();
    assert_eq!(
        effort.control.hit_label(),
        Some("Change reasoning effort, Medium"),
        "saved bar display must replace the visible effort word"
    );
    let bounds = effort.bounds;
    let bars = |ui: &Session<crate::Sidebar>| {
        ui.backgrounds()
            .iter()
            .filter(|fill| {
                let b = fill.bounds;
                b.width == 2.
                    && b.x >= bounds.x
                    && b.x + b.width <= bounds.x + bounds.width
                    && b.y >= bounds.y
                    && b.y + b.height <= bounds.y + bounds.height
            })
            .map(|fill| (fill.bounds.height, fill.color))
            .collect::<Vec<_>>()
    };
    let before = bars(&ui);
    assert!(before.len() >= 3);
    assert_eq!(before[0].0, 3.);
    assert_eq!(before[1].0, 5.);
    assert_eq!(before[2].0, 7.);
    assert_eq!(before[0].1, before[1].1);
    assert_ne!(before[1].1, before[2].1);
    assert!(ui.input("draft", Input::Edit("unsent".into())));
    assert!(ui.input("effort", Input::Activate));
    assert_eq!(ui.take_focus(), Some("model-options"));
    assert!(ui.input("model-options", Input::Down));
    assert!(ui.input("model-options", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    let effort = ui.node("effort").unwrap();
    assert_eq!(
        effort.control.hit_label(),
        Some("Change reasoning effort, High")
    );
    assert_eq!(effort.bounds, bounds);
    assert_eq!(bars(&ui)[2].1, before[0].1);
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="unsent")
    );
}

#[test]
fn effort_display_is_window_local_across_themes_and_narrow_layouts() {
    let open = |value| {
        let app = json!({
            "appearance":{"scheme":"dark","effort_label":value},
            "custom_themes":saved_colors(),
            "threads":[{"id":"first","title":"Example","project_name":"","messages":[],
                "model_id":"claude-sonnet-4-6"}]
        });
        let bytes = serde_json::to_vec(&app).unwrap();
        Session::new(
            crate::snapshot::decode(&bytes, bruhs_models::EpochMs::now()).unwrap(),
            1280.,
            740.,
        )
    };
    let mut bars = open(json!(false));
    for mut words in [open(json!(true)), open(json!("false")), open(Value::Null)] {
        for width in [1280., 740., 1280.] {
            words.resize(width, 740.);
            bars.resize(width, 740.);
            let label = &words.node("effort").unwrap().control;
            assert_eq!(label.name(), "High");
            let effort = bars.node("effort").unwrap();
            assert_eq!(effort.control.hit_label(), label.accessibility_label());
            assert_eq!(
                bars.model().theme().unwrap().window,
                Rgb::from_hex(0x152235)
            );
            let model = bars.node("model").unwrap().bounds;
            let send = bars.node("send").unwrap().bounds;
            assert!(model.x + model.width <= effort.bounds.x);
            assert!(effort.bounds.x + effort.bounds.width <= send.x);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn reply_snippet_leaves_copy_space_once() {
    let source = "Before 🍊\n\n```rs\nlet x = 42;\nlet y = x;\n```\n\nAfter";
    let snapshot = super::transcript().stream(source).snapshot();
    let text = snapshot.text();
    assert_eq!(text, "Before 🍊\n\nlet x = 42;\nlet y = x;\n\nAfter");
    let space = |needle: &str| {
        let pos = text.find(needle).unwrap();
        snapshot
            .runs()
            .iter()
            .find(|r| r.bytes.contains(&pos))
            .unwrap()
            .paragraph
            .unwrap()
            .before
    };
    assert!(
        space("let x") >= 24,
        "reply code has no space for a copy control"
    );
    assert_eq!(space("let y"), 0);
    assert_eq!(space("After"), 0);
}

#[test]
fn reply_wrap_respects_saved_word_wrap() {
    let panel = |workspace| {
        let ui = snapshot(workspace);
        let _colors = ui.model().appearance.enter();
        super::transcript().layout.unwrap().code
    };
    let default = panel(json!({}));
    assert_eq!(default, panel(json!({"fonts":{"wrap":false}})));
    assert_eq!(default, panel(json!({"fonts":{"wrap":"on"}})));
    assert_ne!(
        default,
        panel(json!({"fonts":{"wrap":true}})),
        "reply code ignored saved Word wrap"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_switch_repaints_the_existing_reply_and_preserves_the_draft() {
    let mut ui = snapshot(
        json!({"appearance":{"scheme":"dark","light_theme":"ocean","dark_theme":"grove"},"custom_themes":saved_colors()}),
    );
    assert!(ui.input("draft", Input::Edit("Keep this 🍊".into())));
    let settings = |ui: &mut Session<crate::Sidebar>| {
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-appearance", Input::Activate));
    };
    settings(&mut ui);
    assert!(
        ui.input("theme-light-family", Input::Activate),
        "missing light theme chooser"
    );
    assert!(ui.input("theme-choices", Input::Open(2)));
    assert!(ui.input("theme-scheme", Input::Activate));
    assert!(ui.input("theme-choices", Input::Open(1)));
    assert!(ui.dismiss_dialog());
    assert_palette(&ui, ThemeFamily::Ocean, ThemeMode::Light);
    let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
        panic!("reply")
    };
    let link = text
        .runs()
        .into_iter()
        .find(|run| run.style.underline)
        .unwrap();
    assert_eq!(
        link.style.foreground,
        Some(Rgb::from_hex(
            ThemeFamily::Ocean.palette(ThemeMode::Light).accent[3]
        )),
        "existing message retained stale ink"
    );
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor {value,..} if value=="Keep this 🍊")
    );
    settings(&mut ui);
    assert!(ui.input("theme-scheme", Input::Activate));
    assert!(ui.input("theme-choices", Input::Open(2)));
    assert!(ui.input("theme-dark-family", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("theme-dark-family"));
    assert!(ui.dismiss_dialog());
    assert_custom_chrome(&ui);
}

#[test]
fn settings_theme_switch_recolors_saved_sidebar_text_after_dismissal() {
    let mut ui = Session::new(crate::Sidebar::fixture(), 1280., 900.);
    let ink = |ui: &Session<crate::Sidebar>| {
        let Control::Document { text, .. } = &ui.node("reply").unwrap().control else {
            panic!("reply")
        };
        text.runs()
            .into_iter()
            .find_map(|run| run.style.foreground)
            .expect("saved text")
    };
    let dark = ink(&ui);
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.input("theme-scheme", Input::Activate));
    assert!(ui.input("theme-choices", Input::Open(1)));
    assert!(ui.dismiss_dialog());
    assert_ne!(ink(&ui), dark, "restored transcript kept dark mode ink");
}

#[cfg(target_os = "macos")]
#[test]
fn settings_palette_editor_previews_real_colors_without_persisting_the_cancelled_draft() {
    let mut ui = snapshot(json!({"appearance":{"scheme":"dark","dark_theme":"grove"}}));
    assert!(ui.input("draft", Input::Edit("Keep the plan 🍊".into())));
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(
        ui.node("settings-add-theme").is_some(),
        "Appearance has no custom palette editor"
    );
    assert!(ui.input("settings-add-theme", Input::Activate));
    assert_eq!(ui.take_focus(), Some("theme-editor-name"));
    assert!(ui.input("theme-editor-name", Input::Edit("Forest".into())));
    assert!(ui.input("theme-role-canvas", Input::Edit("#163925".into())));
    assert_eq!(ui.model().theme().unwrap().window, Rgb::from_hex(0x163925));
    assert!(ui.model().layout.themes.edits.is_empty());
    assert!(ui.dismiss_dialog());
    assert!(ui.node("theme-editor-name").is_none());
    assert_eq!(ui.take_focus(), Some("settings-add-theme"));
    assert!(ui.dismiss_dialog());
    assert!(ui.model().layout.themes.edits.is_empty());
    assert_palette(&ui, ThemeFamily::Grove, ThemeMode::Dark);
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="Keep the plan 🍊")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn contrast_keeps_custom_themes_isolated_and_never_retones_the_previous_frame() {
    let launch = |contrast| {
        Desktop::from_saved(&json!({"scheme":"dark","contrast":contrast})).with_custom_themes(Some(
            json!({"dark":"sky","themes":[{
                "bruhs-theme":1,"id":"sky","name":"Sky","modes":{"dark":{
                    "canvas":"#101010","sidebar":"#112233","text":"#ffffff"
                }}
            }]}),
        ))
    };
    use super::Desktop;
    let dark = launch(200);
    let standard = launch(100);
    let light = launch(50);
    assert_eq!(dark.palette.surface[0], 0x020202);
    assert_eq!(light.palette.surface[0], 0x2d2d2d);
    assert_eq!(standard.palette.surface[0], 0x101010);
    assert_eq!(dark.palette, launch(255).palette);
    assert_eq!(light.palette, launch(0).palette);
    for scene in [dark, light, standard, dark] {
        let _active = scene.enter();
        assert_eq!(scene.sidebar, Some(Rgb(17, 34, 51)));
        assert_eq!(
            super::theme().window,
            Rgb::from_hex(scene.palette.surface[0])
        );
        assert_eq!(scene.palette.text[0], 0xffffff);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn contrast_slider_steps_from_saved_intermediate_values_and_blocks_stale_input() {
    use peel::DrawEvent;
    let mut ui = snapshot(json!({"appearance":{"scheme":"dark","contrast":112}}));
    let original = ui.model().theme().unwrap().window;
    assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
    let value = |ui: &Session<crate::Sidebar>| {
        ui.node("contrast-percent")
            .unwrap()
            .control
            .name()
            .to_owned()
    };
    let key = |ui: &mut Session<crate::Sidebar>, key: &str, primary| {
        ui.draw_input(
            "contrast-value",
            DrawEvent::Key {
                key: key.into(),
                primary,
                shift: false,
            },
        )
    };
    assert_eq!(value(&ui), "112%");
    let Control::Canvas {
        name,
        drawing: Some(layer),
        ..
    } = &ui.node("contrast-value").unwrap().control
    else {
        panic!("contrast slider")
    };
    assert_eq!(name, "Contrast");
    assert_eq!(layer.adjustable_value.as_deref(), Some("112%"));
    let stale = (layer.change)(DrawEvent::Key {
        key: "end".into(),
        primary: false,
        shift: false,
    })
    .expect("a slider key");
    assert!(!key(&mut ui, "tab", false));
    assert!(!key(&mut ui, "right", true));
    assert_eq!(ui.model().theme().unwrap().window, original);
    for (name, display) in [
        ("right", "115%"),
        ("left", "110%"),
        ("home", "50%"),
        ("down", "50%"),
        ("end", "200%"),
        ("up", "200%"),
    ] {
        assert!(key(&mut ui, name, false), "{name}");
        assert_eq!(value(&ui), display, "{name}");
        assert_eq!(ui.take_focus(), Some("contrast-value"));
    }
    assert!(ui.input("contrast-reset", Input::Activate));
    assert_eq!(ui.take_focus(), Some("contrast-value"));
    assert!(ui.node("contrast-reset").is_none());
    assert!(ui.input("settings-close", Input::Activate));
    ui.dispatch(stale);
    assert_eq!(ui.model().theme().unwrap().window, Rgb::from_hex(0x141210));
}

#[cfg(target_os = "macos")]
#[test]
fn contrast_slider_follows_a_drag_that_started_on_it() {
    use peel::DrawEvent;
    for window in [1100., 430.] {
        let mut ui = Session::new(crate::Sidebar::fixture(), window, 720.);
        assert!(ui.shortcut(peel::Shortcut::character(',', false, false), Some("draft")));
        let width = ui.node("contrast-value").unwrap().bounds.width;
        let contrast = |ui: &Session<crate::Sidebar>| ui.model().layout.themes.contrast();
        let before = contrast(&ui);
        ui.draw_input("contrast-value", DrawEvent::Drag { x: width, y: 11. });
        assert_eq!(contrast(&ui), before, "a drag from elsewhere");
        assert!(ui.draw_input(
            "contrast-value",
            DrawEvent::Press {
                x: width / 2.,
                y: 11.,
                shift: false,
                pan: false,
                clicks: 1,
            },
        ));
        assert_eq!(contrast(&ui), 125);
        for (x, expected) in [(0., 50), (width, 200), (f64::NAN, 200)] {
            ui.draw_input("contrast-value", DrawEvent::Drag { x, y: 300. });
            assert_eq!(contrast(&ui), expected);
        }
        ui.draw_input("contrast-value", DrawEvent::Release { x: 0., y: 11. });
        ui.draw_input("contrast-value", DrawEvent::Drag { x: width, y: 11. });
        assert_eq!(contrast(&ui), 50, "a drag after release");
    }
}

pub(crate) fn check_page_title<A>(control: &Control<A>) {
    let Control::Label {
        heading: true,
        style: Some(style),
        ..
    } = control
    else {
        panic!(
            "a page title keeps its heading role and its own size: {}",
            control.name()
        )
    };
    assert_eq!((style.text.size, style.line_height), (15, Some(20.)));
}

pub(crate) fn check_tab_gap(ui: &Session<crate::Sidebar>, tab: &str, row: &str) {
    let tab = ui.node(tab).unwrap().bounds;
    let row = ui.nodes().iter().find(|n| n.key.starts_with(row)).unwrap();
    let row = row.bounds;
    assert_eq!(row.y - tab.y - tab.height, 12., "space under the tabs");
}

pub(crate) fn check_usage_title(
    title: &peel::Node<crate::Action>,
    tool: &peel::Node<crate::Action>,
) {
    let Control::Label {
        style: Some(style), ..
    } = &title.control
    else {
        panic!("Usage title style")
    };
    let (title, tool) = (title.bounds, tool.bounds);
    assert_eq!(
        (title.height, style.line_height),
        (20., Some(20.)),
        "the title draws at the top of its box"
    );
    assert_eq!(title.y * 2. + title.height, tool.y * 2. + tool.height);
}

#[test]
fn small_buttons_make_room_for_the_icon_size_they_draw() {
    use bruhs_ui::controls::{ButtonStyle, Controls};
    struct Tools;
    impl peel::App for Tools {
        type Action = ();
        fn view(&self) -> peel::View<()> {
            let controls = crate::appearance::controls();
            let icon = crate::appearance::icon(crate::icons::REFRESH, "").bytes;
            let surface = crate::appearance::theme().window;
            let outline = ButtonStyle::Outline;
            peel::row([
                controls.small_button("usual", "Refresh", Some(icon), (), outline, surface),
                controls.small_button_with_icon(
                    "large",
                    "Refresh",
                    (icon, 14),
                    (),
                    outline,
                    surface,
                ),
            ])
        }
        fn update(&mut self, (): (), _: &mut peel::Context<()>) {}
    }
    let ui = peel::Session::new(Tools, 400., 28.);
    let drawn = |key| {
        let node = ui.nodes().iter().find(|node| node.key == key).expect(key);
        let peel::Control::Button {
            style: Some(style), ..
        } = &node.control
        else {
            panic!("expected a button");
        };
        (style.svg_size, node.bounds.width)
    };
    let text = f64::from(Controls::small_width("Refresh", false));
    assert_eq!(drawn("usual"), (Some(12), text + 18.));
    assert_eq!(drawn("large"), (Some(14), text + 20.));
    assert_eq!(
        f64::from(Controls::small_width_with_icon("Refresh", 14)),
        text + 20.
    );
}

#[test]
fn a_disabled_filled_button_fades_its_ink_and_ring_over_its_own_fill() {
    use bruhs_ui::controls::{overlay, ButtonStyle};
    struct Tools;
    impl peel::App for Tools {
        type Action = ();
        fn view(&self) -> peel::View<()> {
            let surface = crate::appearance::theme().surface;
            peel::row([crate::appearance::controls().small_button_disabled(
                "new",
                "New entry",
                (),
                ButtonStyle::Primary,
                surface,
            )])
        }
        fn update(&mut self, (): (), _: &mut peel::Context<()>) {}
    }
    let palette = crate::appearance::prose().palette;
    let accent = Rgb::from_hex(palette.accent[4]);
    let fill = overlay(crate::appearance::theme().surface, accent, 60);
    let ui = Session::new(Tools, 400., 28.);
    let node = ui.nodes().iter().find(|node| node.key == "new").unwrap();
    let peel::Control::Button {
        style: Some(style), ..
    } = &node.control
    else {
        panic!("expected a button");
    };
    assert_eq!(ui.backgrounds()[0].color, fill);
    assert_eq!(style.border, Some(overlay(fill, accent, 60)));
    assert_eq!(
        style.text.foreground,
        Some(overlay(fill, Rgb::from_hex(palette.surface[0]), 90))
    );
}

#[test]
fn segmented_titles_center_in_the_line_the_desktop_gives_them() {
    struct Tabs;
    impl peel::App for Tabs {
        type Action = ();
        fn view(&self) -> peel::View<()> {
            crate::appearance::controls().segmented_fit(
                "modes",
                crate::appearance::theme().window,
                [("list", "List", (), true), ("board", "Board", (), false)],
            )
        }
        fn update(&mut self, (): (), _: &mut peel::Context<()>) {}
    }
    let ui = Session::new(Tabs, 400., 32.);
    for key in ["list", "board"] {
        let node = ui.nodes().iter().find(|node| node.key == key).expect(key);
        let peel::Control::Button {
            style: Some(style), ..
        } = &node.control
        else {
            panic!("expected a button");
        };
        assert_eq!((node.bounds.height, style.line_height), (24., Some(20.)));
    }
}
