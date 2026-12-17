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
        let expected = family.palette(ThemeMode::Light);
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
