use super::*;
use peel::{Control, Input, Session, Shortcut};
use serde_json::json;

fn open() -> Session<Sidebar> {
    let themes = (0..7)
        .map(|index| {
            json!({
                "bruhs-theme":1,"name":format!("Lake {index}"),
                "managed": index==1,
                "modes":{"dark":{"canvas":"#153"},"light":{"canvas":"#ffe"}}
            })
        })
        .collect::<Vec<_>>();
    let state = json!({"threads":[{"id":"a","title":"One","project_name":"","messages":[]}],"appearance":{"scheme":"dark"},"custom_themes":{"themes":themes}});
    let model = crate::snapshot::decode(
        &serde_json::to_vec(&state).expect("theme fixture"),
        bruhs_models::EpochMs::now(),
    )
    .expect("read theme fixture");
    let mut ui = Session::new(model, 1100., 780.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    ui
}

#[test]
fn settings_theme_cards_select_only_the_intended_modes_and_preserve_focus() {
    let mut ui = open();
    assert!(ui.node("custom-edit-1").is_none());
    assert!(ui.node("custom-remove-1").is_none());
    assert!(ui.node("custom-export-1").is_some());
    assert!(ui.node("custom-copy-1").is_some());
    assert!(ui.input("custom-theme-0", Input::Activate));
    assert_eq!(ui.take_focus(), Some("custom-theme-0"));
    let selected = |ui: &Session<Sidebar>, key| {
        let Control::Button {
            title,
            style: Some(style),
            ..
        } = &ui.node(key).unwrap().control
        else {
            panic!("{key} is a styled button")
        };
        assert!(!title.contains('✓'), "{key} draws its check");
        let spoken = style.accessibility_label.as_deref().unwrap();
        assert_eq!(style.accessory.is_some(), spoken.ends_with(", selected"));
        style.accessory.is_some()
    };
    assert!(selected(&ui, "custom-light-0") && selected(&ui, "custom-dark-0"));
    assert!(ui.input("custom-light-1", Input::Activate));
    assert!(!selected(&ui, "custom-light-0"));
    assert!(selected(&ui, "custom-dark-0"));
    for key in ["custom-edit-0", "custom-copy-1", "custom-remove-0"] {
        assert!(ui.input(key, Input::Activate));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some(key));
    }
}

#[test]
fn settings_theme_cards_reject_off_page_actions_and_late_export_results() {
    let mut ui = open();
    let Control::Button { action, .. } = &ui.node("custom-export-0").unwrap().control else {
        panic!()
    };
    let stale = action.clone();
    assert!(ui.input("theme-next", Input::Activate));
    assert_eq!(ui.take_focus(), Some("custom-theme-0"));
    assert!(ui
        .node("custom-theme-0")
        .unwrap()
        .control
        .name()
        .contains("Lake 6"));
    ui.dispatch(stale);
    assert!(ui.take_file_prompt().is_none());
    assert!(ui.input("custom-export-0", Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    assert_eq!(prompt.suggested_name.as_deref(), Some("lake-6.json"));
    assert!(ui.dismiss_dialog());
    let dir = bruhs_os::temp::tempdir().unwrap();
    let target = dir.path().join("stale.json");
    assert!(ui.complete(prompt.finish(Ok(vec![target.clone()])).unwrap()));
    assert!(ui.take_requests().iter().all(|job| job.delay().is_some()));
    assert!(!target.exists());
    if ui.node("theme-export").is_some() {
        assert!(ui.dismiss_dialog());
    }
    assert!(ui.input("theme-prev", Input::Activate));
    assert!(ui.input("custom-export-1", Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    assert_eq!(prompt.suggested_name.as_deref(), Some("lake-1.json"));
    assert!(ui.complete(prompt.finish(Ok(vec![])).unwrap()));
    assert_eq!(ui.take_focus(), Some("custom-export-1"));
}

#[test]
fn settings_theme_editor_reports_utf16_cursor_and_rejects_stale_selection() {
    let mut ui = open();
    assert!(ui.input("settings-add-theme", Input::Activate));
    assert!(ui.input("theme-css-toggle", Input::Activate));
    let text = "/* a */\n🟩 green";
    assert!(ui.input("theme-css", Input::Edit(text.into())));
    let at = text.find(" green").unwrap();
    let position = |ui: &Session<Sidebar>| {
        ui.node("theme-css-position")
            .unwrap()
            .control
            .name()
            .to_owned()
    };
    assert!(
        ui.input_with_selection("theme-css", Input::EditorCursor, |_| Some((
            text.into(),
            at..text.len()
        )))
    );
    assert_eq!(position(&ui), "Ln 2, Col 3");
    assert!(
        !ui.input_with_selection("theme-css", Input::EditorCursor, |_| Some((
            text.into(),
            at - 1..at
        )))
    );
    assert!(
        !ui.input_with_selection("theme-css", Input::EditorCursor, |_| Some((
            "other".into(),
            2..2
        )))
    );
    assert!(!ui.input_with_selection("theme-css", Input::EditorCursor, |_| None));
    assert_eq!(position(&ui), "Ln 2, Col 3");
    assert!(ui.input("theme-css-clear", Input::Activate));
    assert_eq!(ui.take_focus(), Some("theme-css"));
    assert_eq!(position(&ui), "Ln 1, Col 1");
    assert!(ui.node("theme-css-clear").is_none());
}

#[test]
fn settings_theme_buttons_keep_icons_beside_their_names_and_rows_centered() {
    use peel::Control;
    let ui = open();
    for key in [
        "settings-scheme-system",
        "settings-scheme-dark",
        "settings-theme-Grove-Light",
        "settings-theme-Bruhs-Dark",
    ] {
        let Control::Button {
            style: Some(style), ..
        } = &ui.node(key).unwrap().control
        else {
            panic!("{key} is a styled button")
        };
        assert!(style.svg.is_some() && style.leading, "{key}");
    }
    for (label, control) in [
        ("theme-scheme-label", "settings-scheme-system"),
        ("contrast-label", "contrast-value"),
        ("zoom-label", "zoom-more"),
    ] {
        let middle = |key: &str| {
            let bounds = ui.node(key).unwrap().bounds;
            bounds.y + bounds.height / 2.
        };
        assert!((middle(label) - middle(control)).abs() <= 1., "{label}");
    }
    let Control::Label {
        style: Some(style), ..
    } = &ui.node("theme-scheme-label").unwrap().control
    else {
        panic!("Theme is a label")
    };
    let bright = Rgb::from_hex(appearance::prose().palette.text[0]);
    assert_eq!(style.text.foreground, Some(bright));
    assert!(style.text.font == appearance::medium());
    let family = ui.node("theme-light-family").unwrap().control.name();
    assert!(!family.contains('·'), "{family}");
}

#[test]
fn settings_theme_header_keeps_only_the_scheme_and_the_other_choices_sit_below() {
    for width in [1100., 720.] {
        let model = Sidebar::fixture();
        let mut ui = Session::new(model, width, 780.);
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        let y = |key: &str| {
            ui.node(key)
                .unwrap_or_else(|| panic!("{key} at {width}"))
                .bounds
                .y
        };
        let cards = y("settings-add-theme");
        assert!(y("settings-scheme-system") < y("theme-preview-question"));
        for key in [
            "theme-scheme",
            "theme-light-family",
            "theme-dark-family",
            "settings-theme-library",
        ] {
            assert!(y(key) > cards, "{key} at {width}");
        }
    }
}

#[test]
fn settings_theme_modes_fit_their_names_beside_the_disc_and_check() {
    for width in [1100., 720., 560.] {
        let mut ui = Session::new(Sidebar::fixture(), width, 780.);
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        for (key, letters) in [
            ("settings-theme-Bruhs-Light", 5.),
            ("settings-theme-Bruhs-Dark", 4.),
        ] {
            let node = ui.node(key).unwrap();
            let Control::Button {
                style: Some(style), ..
            } = &node.control
            else {
                panic!("{key} is a styled button")
            };
            let inset = f64::from(style.text_padding.unwrap().0);
            let room = node.bounds.width - 2. * inset;
            let used: f64 = 16. + 4. + letters * 12. * 0.62 + 4. + 12.;
            assert!(room >= used.floor(), "{key} at {width}: {room} for {used}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_add_theme_tile_has_a_dotted_outline_around_a_quiet_icon() {
    let mut ui = open();
    ui.resize(1280., 2400.);
    let tile = ui.node("settings-add-theme").unwrap();
    let Control::Button {
        style: Some(style), ..
    } = &tile.control
    else {
        panic!("the tile is a styled button")
    };
    assert!(style.preserve_svg_color && style.centered);
    let dots = ui
        .backgrounds()
        .iter()
        .filter(|fill| fill.bounds.width <= 1. && fill.bounds.height <= 1.)
        .count();
    assert!(dots > 40, "{dots} dots");
}

#[cfg(target_os = "macos")]
#[test]
fn the_theme_preview_wraps_only_the_text_that_does_not_fit() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-appearance", Input::Activate));
    let size = |ui: &Session<Sidebar>, key| {
        let bounds = ui.node(key).unwrap().bounds;
        (bounds.width.round(), bounds.height.round())
    };
    let whole = size(&ui, "theme-preview-question");
    let line = size(&ui, "theme-preview-answer").1;
    ui.resize(480., 900.);
    assert_eq!(
        size(&ui, "theme-preview-question"),
        whole,
        "a question that fits is stretched"
    );
    assert_eq!(size(&ui, "theme-preview-answer").1, 2. * line);
    for width in 380..700 {
        ui.resize(f64::from(width), 900.);
        let (room, height) = size(&ui, "theme-preview-answer");
        let lines = (36. * 8.68 / (room - 4.)).ceil();
        assert!(height >= lines * line, "the answer is cut at {width}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn the_theme_choices_stay_beside_their_title_until_rows_stack() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-appearance", Input::Activate));
    for (width, stacked) in [(1280., false), (914., false), (913., true), (700., false)] {
        ui.resize(width, 900.);
        let title = ui.node("theme-scheme-label").unwrap().bounds;
        let choice = ui.node("settings-scheme-system").unwrap().bounds;
        assert_eq!(choice.y >= title.y + title.height, stacked, "at {width}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_choices_use_the_same_rows_as_word_wrap() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-appearance", Input::Activate));
    assert!(ui.input("appearance-advanced-fonts", Input::Activate));
    for width in [1280., 1000., 920., 800., 700., 640., 480.] {
        ui.resize(width, 900.);
        let place = |key: &str| {
            let bounds = ui
                .node(key)
                .unwrap_or_else(|| panic!("{key} at {width}"))
                .bounds;
            (bounds.x, bounds.width, bounds.height)
        };
        for (title, control) in [
            ("theme-scheme-name", "theme-scheme"),
            ("theme-light-label", "theme-light-family"),
            ("theme-dark-label", "theme-dark-family"),
            ("interface-label", "settings-font-interface"),
            ("code-font-label", "settings-font-code"),
        ] {
            assert_eq!(
                place(title).0,
                place("wrap-heading").0,
                "{title} is out of line at {width}"
            );
            assert_eq!(
                place(control),
                place("settings-word-wrap"),
                "{control} is out of line at {width}"
            );
        }
        assert_eq!(place("width-heading").0, place("wrap-heading").0);
        let widths = ["width-comfortable", "width-wide", "width-full"].map(|key| {
            let bounds = ui.node(key).unwrap().bounds;
            assert!(
                bounds.width >= 80. && bounds.height >= 36.,
                "{key} at {width}"
            );
            bounds
        });
        assert!(widths[2].x + widths[2].width <= width, "at {width}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_modes_reach_the_edge_of_a_card_with_a_fractional_width() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-appearance", Input::Activate));
    for width in [1280., 1100., 1000., 800., 700., 640.] {
        ui.resize(width, 900.);
        let right = |key: &str| {
            let bounds = ui.node(key).unwrap().bounds;
            bounds.x + bounds.width
        };
        for family in ["Bruhs", "Grove", "Ember"] {
            let copy = right(&format!("settings-theme-copy-{family}"));
            let dark = right(&format!("settings-theme-{family}-Dark"));
            assert!(
                (copy - dark).abs() < 0.01,
                "{family} ends at {dark} inside {copy} at {width}"
            );
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn settings_theme_names_and_frames_use_the_theme_library_colors() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-appearance", Input::Activate));
    let palette = appearance::prose().palette;
    let bright = Some(peel::Rgb::from_hex(palette.text[0]));
    for key in [
        "settings-theme-Bruhs",
        "settings-theme-Grove-Light",
        "settings-add-theme",
        "theme-preview-question",
        "theme-preview-speaker",
    ] {
        let (Control::Button {
            style: Some(style), ..
        }
        | Control::Label {
            style: Some(style), ..
        }) = &ui.node(key).unwrap().control
        else {
            panic!("{key} is styled")
        };
        assert_eq!(style.text.foreground, bright, "{key} is dimmed");
    }
    let title = ui.node("settings-theme-Bruhs").unwrap().bounds;
    let ring = peel::Rgb::from_hex(palette.surface[2]);
    let frames = ui
        .backgrounds()
        .iter()
        .filter(|fill| fill.color == ring && fill.bounds.contains(title.x, title.y))
        .map(|fill| fill.radius)
        .collect::<Vec<_>>();
    assert_eq!(frames, [8, 6], "the library and card frames");
}

#[cfg(target_os = "macos")]
#[test]
fn settings_custom_theme_cards_line_up_with_the_bundled_ones() {
    let mut ui = open();
    ui.resize(1280., 900.);
    let top = |key: &str| ui.node(key).unwrap().bounds.y;
    assert_eq!(
        top("custom-light-0") - top("custom-theme-0"),
        top("settings-theme-Iris-Light") - top("settings-theme-Iris"),
        "the gap below a custom name"
    );
}
