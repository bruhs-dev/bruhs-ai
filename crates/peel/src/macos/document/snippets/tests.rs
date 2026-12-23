use super::*;

#[test]
fn reply_snippet_distinguishes_adjacent_headers() {
    let mut text = crate::TextBuffer::default();
    for _ in 0..2 {
        text.push_snippet("Code", "foo", TextStyle::default(), []);
    }
    let mut blocks = Vec::new();
    text.snapshot()
        .visit_snippets(0..usize::MAX, |_, block| blocks.push(block));
    assert!(same_header(&blocks[0], &blocks[0]));
    assert!(!same_header(&blocks[0], &blocks[1]));
}

#[test]
fn reply_snippet_reuses_controls_while_the_fence_grows_and_closes() {
    let snippet = |body, partial| {
        let mut text = crate::TextBuffer::default();
        text.push_snippet_with_status(false, partial, "Rust", body, TextStyle::default(), []);
        text.snapshot().snippet_at(0).unwrap()
    };
    let prefix = snippet("let fruit", true);
    let longer = snippet("let fruit = '🍊';", true);
    let closed = snippet("let fruit = '🍊';", false);
    assert!(same_header(&prefix, &longer), "streaming replaced Copy");
    assert!(
        same_header(&longer, &closed),
        "closing the fence replaced Copy"
    );
    assert!(!same_header(
        &closed,
        &Snippet {
            label: "Code",
            ..closed.clone()
        }
    ));
}

#[test]
fn reply_snippet_controls_fit_beside_source_without_moving_the_first_line() {
    use objc2::AllocAnyThread;
    struct Page {
        storage: Retained<objc2_app_kit::NSTextStorage>,
        layout: Retained<objc2_app_kit::NSLayoutManager>,
    }

    impl Page {
        fn new(width: f64) -> Self {
            use objc2_app_kit::{NSLayoutManager, NSTextContainer, NSTextStorage};
            let storage = NSTextStorage::new();
            let layout = NSLayoutManager::new();
            let container =
                NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(width, 0.));
            container.setLineFragmentPadding(0.);
            layout.addTextContainer(&container);
            storage.addLayoutManager(&layout);
            Self { storage, layout }
        }

        fn first_line(&self) -> NSRect {
            let glyph = self.layout.glyphIndexForCharacterAtIndex(0);
            // SAFETY: Character zero is in the storage and no effective range is requested.
            unsafe {
                self.layout
                    .lineFragmentUsedRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut())
            }
        }
    }

    fn panel(code: &str, partial: bool) -> TextSnapshot {
        use crate::{Paragraph, Rgb, TextBuffer, TextDecoration};
        let mut text = TextBuffer::default();
        text.set_paragraph(Some(Paragraph {
            inset: 17,
            end_inset: 17,
            line_height: 19,
            decoration: Some(TextDecoration::Background {
                color: Rgb(28, 25, 22),
                radius: 14,
                padding_x: 13,
                padding_y: 10,
                border: None,
            }),
            ..Paragraph::default()
        }));
        let style = TextStyle {
            size: 12,
            ..TextStyle::default()
        };
        text.push_snippet_with_status(false, partial, "Rust", code, style, []);
        text.snapshot()
    }

    fn header(width: f64, code: &str, partial: bool) -> f64 {
        let page = Page::new(width);
        apple_text::update(&page.storage, &panel(code, partial), None, None);
        assert_eq!(page.storage.string().to_string(), code);
        // SAFETY: The page contains code, so its first character has attributes.
        unsafe {
            page.storage.attribute_atIndex_effectiveRange(
                objc2_app_kit::NSParagraphStyleAttributeName,
                0,
                std::ptr::null_mut(),
            )
        }
        .and_then(|style| style.downcast::<objc2_app_kit::NSParagraphStyle>().ok())
        .expect("code paragraph")
        .paragraphSpacingBefore()
    }

    let code = "let fruit = \"🍊\";";
    let stacked = f64::from(Snippet::HEADER_HEIGHT);
    for partial in [true, false] {
        assert_eq!(header(420., code, partial), 0., "partial {partial}");
        assert_eq!(header(220., code, partial), stacked, "partial {partial}");
        assert_eq!(header(420., &code.repeat(8), partial), stacked);
        assert_eq!(header(4000., &code.repeat(16), partial), stacked);
    }
    assert_eq!(header(420., "let تفاح = 7;", false), stacked);
    assert_eq!(header(420., &format!("{code}\nlet count = 7;"), true), 0.);

    let stages = [
        ("let", true),
        ("let fruit = \"🍊\";", true),
        ("let fruit = \"🍊\";\nlet", true),
        ("let fruit = \"🍊\";\nlet count = 7;", true),
        ("let fruit = \"🍊\";\nlet count = 7;", false),
    ];
    for width in [740., 420.] {
        let whole = |code: &str, partial| {
            let page = Page::new(width);
            apple_text::update(&page.storage, &panel(code, partial), None, None);
            page.first_line().origin.y
        };
        let first = whole(stages[0].0, true);
        for (code, partial) in stages {
            let y = whole(code, partial);
            assert!(
                (y - first).abs() < 0.5,
                "first code line moved from {first} to {y} at {code:?} in {width}"
            );
        }
        let page = Page::new(width);
        let mut shown = "";
        for (code, partial) in stages {
            let start = (shown.len(), shown.encode_utf16().count());
            apple_text::update(&page.storage, &panel(code, partial), Some(start), None);
            shown = code;
            let y = page.first_line().origin.y;
            assert!(
                (y - first).abs() < 0.5,
                "streaming moved the first code line from {first} to {y} at {code:?}"
            );
        }
        assert_eq!(page.storage.string().to_string(), stages[4].0);
    }
}
