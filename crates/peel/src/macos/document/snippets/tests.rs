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
        assert_eq!(header(420., &code.repeat(8), partial), 0.);
        assert_eq!(header(4000., &code.repeat(16), partial), 0.);
        assert_eq!(header(220., &code.repeat(8), partial), stacked);
        assert_eq!(header(420., &format!("\t{code}"), partial), 0.);
        for reversed in ["let تفاح = 7;", "let אשכולית = 7;", "\u{202e}let"] {
            assert_eq!(header(420., reversed, partial), stacked, "{reversed}");
        }
    }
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

#[test]
fn long_first_code_line_stays_put_and_clear_of_the_controls_while_streaming() {
    use crate::{Paragraph, Rgb, TextBuffer, TextDecoration};
    use objc2_app_kit::{NSLayoutManager, NSTextStorage};
    use objc2_foundation::MainThreadMarker;

    const INSET: f64 = 17.;
    const PADDING: f64 = 5.;
    let style = TextStyle {
        size: 12,
        ..TextStyle::default()
    };
    let panel = |code: &str, wrap: bool| {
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
        text.push_snippet_with_status(wrap, true, "Rust", code, style, []);
        text.snapshot()
    };
    let word = "let orange = 7; ";
    for (width, wrap) in [(420., false), (420., true), (740., false), (740., true)] {
        // SAFETY: This test creates, uses and drops the text system on one thread and mounts no view.
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        let storage = NSTextStorage::new();
        let layout = NSLayoutManager::new();
        let container = flow::container(mtm, NSSize::new(width, 0.), &panel(word, wrap));
        container.setLineFragmentPadding(PADDING);
        layout.addTextContainer(&container);
        storage.addLayoutManager(&layout);
        let mut shown = 0;
        for words in 1..=16 {
            let code = word.repeat(words);
            let next = panel(&code, wrap);
            flow::replace(&container, &next);
            apple_text::update(&storage, &next, (shown > 0).then_some((shown, shown)), None);
            shown = code.len();
            let block = next.snippet_at(0).expect("snippet");
            let line = |at| {
                let glyph = layout.glyphIndexForCharacterAtIndex(at);
                // SAFETY: The index is inside the storage and no effective range is requested.
                unsafe {
                    layout.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(
                        glyph,
                        std::ptr::null_mut(),
                    )
                }
            };
            let first = line(0);
            assert_eq!(first.origin.y, 0., "{words} words moved the first line");
            let right = width - PADDING - INSET;
            let edge = right - reserved(&storage, &block);
            assert!(edge < right - 150., "controls have no room at {width}");
            let end = first.origin.x + first.size.width - PADDING;
            let last = line(shown - 1);
            if wrap {
                assert!(end <= edge + 0.5, "code at {end} runs under {edge}");
                assert!(last.origin.x + last.size.width - PADDING <= right + 0.5);
                if words == 1 || words == 16 {
                    assert_eq!(last.origin.y > 0., words == 16, "{words} words");
                }
            } else {
                assert_eq!(last.origin.y, 0., "unwrapped code broke");
                let reach = flow::extent(&layout, &block) - right;
                assert!(
                    (reach - (end - edge)).abs() < 0.5,
                    "scrolling {reach} leaves the end at {}",
                    end - reach
                );
            }
        }
    }
}
