use super::*;

#[test]
fn atlas_layout_updates_the_entire_native_run_when_reusing_text_storage() {
    objc2::rc::autoreleasepool(|_| {
        let layout = Layout::new();
        for text in ["AV 12", "W", "AV 13"] {
            let content = label(text, 14., [10, 20, 30, 255]);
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
