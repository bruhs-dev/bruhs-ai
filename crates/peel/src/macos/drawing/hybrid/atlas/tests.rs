use super::*;

#[test]
fn atlas_layout_updates_the_entire_native_run_when_reusing_text_storage() {
    objc2::rc::autoreleasepool(|_| {
        let layout = Layout::new();
        for text in ["AV 12", "W", "AV 13"] {
            let content = label(text, 14., [10, 20, 30, 255], crate::Font::System);
            layout.storage.setAttributedString(&content);
            let range = layout.manager.glyphRangeForTextContainer(&layout.container);
            assert_eq!(range.location, 0);
            assert_eq!(range.length, text.len());
            assert_eq!(layout.manager.numberOfGlyphs(), text.len());
            let mut previous = None;
            for index in 0..range.length {
                let x = layout.manager.locationForGlyphAtIndex(index).x;
                assert!(x.is_finite() && previous.is_none_or(|last| last < x));
                previous = Some(x);
            }
        }
    });
}

#[test]
fn atlas_worker_layout_keeps_native_glyph_generation_on_the_calling_thread() {
    objc2::rc::autoreleasepool(|_| {
        let layout = Layout::new();
        assert!(
            !layout.manager.backgroundLayoutEnabled(),
            "the private atlas must not schedule layout on the main thread"
        );
    });
}

#[test]
fn atlas_and_fallback_use_the_same_face_at_fractional_sizes() {
    use crate::Font;
    use objc2_app_kit::NSAttributedStringNSStringDrawing;
    objc2::rc::autoreleasepool(|_| {
        let width = |s, f| label(s, 16.75, [0; 4], f).size().width;
        assert!(width("iii", Font::System) < width("WWW", Font::System));
        assert_eq!(width("iii", Font::Monospace), width("WWW", Font::Monospace));
        assert_eq!(drawing_font(Font::Monospace, 16.75).pointSize(), 16.75);
        let Some(mut gpu) = super::super::Compositor::new() else {
            return;
        };
        let text = crate::Drawing {
            background: [255; 4],
            items: vec![DrawItem::Text {
                bounds: crate::Rect {
                    x: 0.,
                    y: 0.,
                    width: 96.,
                    height: 28.,
                },
                rotation: 0.,
                text: "iiWW".into(),
                centered: true,
                color: [0, 0, 0, 255],
                size: 16.75,
            }]
            .into(),
        };
        let size = NSSize::new(300., 120.);
        let draw = |_: &DrawItem| panic!("expected a glyph run");
        gpu.prepare(&text, 2., size, draw).unwrap();
        let positions = gpu.placements.clone();
        gpu.set_font(Font::Monospace);
        assert!(gpu.atlas.pages.is_empty());
        gpu.prepare(&text, 2., size, draw).unwrap();
        assert_eq!(gpu.uploads, 1);
        assert_ne!(gpu.placements, positions);
        gpu.set_font(Font::Monospace);
        gpu.prepare(&text, 2., size, draw).unwrap();
        assert_eq!(gpu.uploads, 0);
        gpu.set_font(Font::System);
        gpu.prepare(&text, 2., size, draw).unwrap();
        assert_eq!(gpu.placements, positions);
    });
}
