use super::*;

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
    assert!(
        glyph == crate::appearance::icon(crate::icons::SQUARE, "").bytes,
        "Interrupt should use the shared outline square"
    );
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
fn interrupt_and_stop_keep_a_solid_destructive_fill_when_the_draft_changes() {
    for (scheme, fill) in [("dark", 0xbf2a23), ("light", 0xa92e37)] {
        let (mut model, _) = test_model(None);
        model.appearance = crate::appearance::Desktop::from_saved(&serde_json::json!({
            "scheme": scheme
        }));
        let mut ui = Session::new(model, 1280., 740.);
        send(&mut ui, "first");
        for key in ["send", "stop"] {
            if key == "stop" {
                assert!(ui.input("draft", Input::Edit("follow up".into())));
            }
            let bounds = ui.node(key).unwrap().bounds;
            let background = ui
                .backgrounds()
                .iter()
                .find(|b| b.bounds == bounds)
                .unwrap();
            assert_eq!(
                background.color,
                peel::Rgb::from_hex(fill),
                "Running action lost its solid destructive fill in {scheme} mode"
            );
        }
    }
}
