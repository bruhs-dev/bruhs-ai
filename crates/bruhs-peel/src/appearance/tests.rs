use crate::chat::{desktop_with_files, DesktopServices, FileStore};
use bruhs_ui::tokens::{ThemeFamily, ThemeMode};
use peel::{App, Control, Input, Rgb, Session};
use serde_json::{json, Value};

fn snapshot(mut workspace: Value) -> Session<impl App> {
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

fn assert_palette(ui: &Session<impl App>, family: ThemeFamily, mode: ThemeMode) {
    let palette = family.palette(mode);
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
    assert_eq!(style.text.foreground, Some(Rgb::from_hex(palette.text[1])));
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
            assert!(ui.input("activity", Input::Activate));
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
    assert_palette(&ui, ThemeFamily::Grove, ThemeMode::Light);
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
                "accent-fill":"#2456ad","text-body":"#c0deff","sidebar":"#132332",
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
        assert!(dark.input("activity", Input::Activate));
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
