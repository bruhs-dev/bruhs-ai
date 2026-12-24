use super::mac::{control, draft, enter, find_control, press, send_key, test_window};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2_app_kit::*;
use objc2_foundation::{NSPoint, NSRange, NSString};

const NEW_BOARD_TRIES: usize = 5;

pub fn run(capture: bool) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let model = super::chat::turn_diff_with(root.path(), |services| {
        let scheme = if option("--light") { "light" } else { "dark" };
        let preferences = serde_json::json!({ "blue_orange": option("--blue-orange"), "split": option("--split") });
        let fonts = option("--no-wrap").then(|| serde_json::json!({"wrap": false}));
        services
            .with_appearance(&serde_json::json!({ "scheme": scheme, "contrast": if option("--high-contrast"){200} else {100} }))
            .with_diff_preferences(Some(&preferences))
            .with_saved_fonts(fonts.as_ref())
    })?;
    if capture {
        super::mac::schedule_driver(true, || schedule(0, 0));
    } else {
        schedule(0, 0);
    }
    peel::run("Peel checks", 1280, if capture { 900 } else { 740 }, model)
}

fn option(name: &str) -> bool {
    std::env::args_os().skip(2).any(|arg| arg == name)
}

fn check_palette(doc: &NSTextView, patch: &str, git: bool) {
    let (added, removed) = match (option("--light"), option("--blue-orange")) {
        (false, false) => (0x7fcc6e_u32, 0xf8a09c_u32),
        (false, true) => (0xa1cbff, 0xf29e58),
        (true, false) => (0x245521, 0x8f2930),
        (true, true) => (0x214d7c, 0x893904),
    };
    let source = doc.attributedString();
    for (needle, expected) in [
        (if git { "+fn changed" } else { "+historical" }, added),
        (if git { "-fn original" } else { "-old" }, removed),
    ] {
        let byte = patch.find(needle).expect("edit in patch") + 1;
        let at = patch[..byte].encode_utf16().count();
        assert!(at < source.length());
        // SAFETY: This index is within the attributed string and no range is requested.
        let color = unsafe {
            source.attribute_atIndex_effectiveRange(
                NSForegroundColorAttributeName,
                at,
                std::ptr::null_mut(),
            )
        }
        .expect("edit ink")
        .downcast::<NSColor>()
        .expect("native color");
        let [_, r, g, b] = expected.to_be_bytes();
        super::fields::check_color(&color, [r, g, b], needle);
    }
}

fn schedule(step: usize, attempts: usize) {
    let delay = DispatchTime::try_from(std::time::Duration::from_millis(30)).expect("delay");
    DispatchQueue::main()
        .after(delay, move || {
            if std::panic::catch_unwind(|| check(step, attempts)).is_err() {
                std::process::exit(1);
            }
        })
        .expect("schedule turn diff");
}

fn check_match_frame(text: &NSTextView, active: bool) {
    let rect = text.visibleRect();
    let bitmap = text
        .bitmapImageRepForCachingDisplayInRect(rect)
        .expect("diff bitmap");
    text.cacheDisplayInRect_toBitmapImageRep(rect, &bitmap);
    let h = bitmap.pixelsHigh();
    let red = if option("--light") { 0.5 } else { 0.65 };
    for x in [0, bitmap.pixelsWide() - 1] {
        let height = (0..h)
            .filter(|y| {
                bitmap.colorAtX_y(x, *y).is_some_and(|c| {
                    c.redComponent() > red && c.redComponent() - c.blueComponent() > 0.35
                })
            })
            .count();
        use bruhs_models::num::ToFloatLossy;
        let points = height.to_f64_lossy() * rect.size.height / h.to_f64_lossy();
        println!("Diff match outline at {x} covers {points:.1} pt");
        if active {
            assert!((18.0..=24.0).contains(&points), "missing line frame");
        } else {
            assert_eq!(height, 0, "match frame remained after Escape");
        }
    }
}

fn click_reply(window: &NSWindow, needle: &str) {
    let doc = control(window, "reply")
        .downcast::<NSTextView>()
        .expect("reply view");

    let value = doc.string().to_string();
    let at = value[..value.rfind(needle).expect("inline change summary")]
        .encode_utf16()
        .count();
    // SAFETY: The index is in the mounted text view's UTF-16 storage.
    unsafe {
        let storage = doc.textStorage().expect("reply storage");
        let link = storage
            .attribute_atIndex_effectiveRange(NSLinkAttributeName, at, std::ptr::null_mut())
            .expect("inline action");
        doc.clickedOnLink_atIndex(&link, at);
    }
}

fn card_button(doc: &NSTextView, name: &str, lead: f64) -> Retained<NSButton> {
    let button = doc
        .subviews()
        .iter()
        .filter_map(|view| view.downcast::<NSButton>().ok())
        .find(|button| {
            NSAccessibility::accessibilityLabel(&**button)
                .is_some_and(|label| label.to_string() == name)
        })
        .expect("card button");
    let value = doc.string().to_string();
    let at = value[..value.rfind(name).expect("card text")]
        .encode_utf16()
        .count();
    // SAFETY: The attached view owns its text system on the main thread.
    let (layout, container) = unsafe {
        (
            doc.layoutManager().expect("layout"),
            doc.textContainer().expect("container"),
        )
    };
    let glyph = layout.glyphIndexForCharacterAtIndex(at);
    let text = layout.boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container);
    let origin = doc.textContainerOrigin();
    let over = NSPoint::new(
        origin.x + text.origin.x - lead,
        origin.y + text.origin.y + text.size.height / 2.,
    );
    // SAFETY: The document is in a view hierarchy on the main thread.
    let parent = unsafe { doc.superview() }.expect("clip view");
    let hit = doc
        .hitTest(parent.convertPoint_fromView(over, Some(doc)))
        .expect("a view under the mark");
    assert!(
        std::ptr::eq::<NSView>(&*hit, &***button),
        "{name} does not take a click {lead} points before its text"
    );
    button
}

fn check_card_copy(doc: &NSTextView) {
    let card = "1 changed file +1 −1\tOpen diff\nM\tdemo.rs\t+1 −1";
    let value = doc.string().to_string();
    let start = value[..value.rfind("1 changed file").expect("card text")]
        .encode_utf16()
        .count();
    let before = NSTextInputClient::selectedRange(doc);
    let range = NSRange::new(start, card.encode_utf16().count());
    doc.setSelectedRange(range);
    let board = NSPasteboard::pasteboardWithUniqueName();
    // SAFETY: AppKit exports the type as an immutable string.
    let kind = unsafe { NSPasteboardTypeString };
    let kinds = doc.writablePasteboardTypes();
    let written =
        (0..NEW_BOARD_TRIES).any(|_| doc.writeSelectionToPasteboard_types(&board, &kinds));
    assert!(written, "the pasteboard refused the card");
    let copied = board.stringForType(kind).expect("copied card").to_string();
    assert_eq!(copied, card, "the drawn arrow and icon reach the clipboard");
    board.clearContents();
    doc.setSelectedRange(before);
    println!("AppKit card selection and copy passed");
}

fn check(step: usize, attempts: usize) {
    let window = test_window();
    let directory = std::env::args_os()
        .nth(1)
        .filter(|arg| arg == "--capture-review")
        .map(|_| std::path::PathBuf::from(std::env::args_os().nth(2).expect("review output")));
    let save = |name: &str| {
        if let Some(path) = &directory {
            assert_eq!(
                control(&window, "panel-resize").frame().origin.x,
                if option("--narrow") { 916. } else { 636. }
            );
            super::mac::save_window(&window, &path.join(name));
        }
    };
    if step == 1 {
        let doc = control(&window, "reply")
            .downcast::<NSTextView>()
            .expect("reply view");
        let text = doc.string().to_string();
        let code = super::chat::SELECTED_CODE;
        let selection = || {
            NSRange::new(
                text[..text.find(code).expect("selected code")]
                    .encode_utf16()
                    .count(),
                code.len(),
            )
        };
        if let Some(wake) = super::chat::pending_edit() {
            assert!(!text.contains("Open diff"));
            doc.setSelectedRange(selection());
            wake.wake();
        } else if text.contains("Tail Done") {
            assert_eq!(NSTextInputClient::selectedRange(&*doc), selection());
            println!("AppKit code selection survived edit output and completion");
        }
    }
    let key = [
        "draft",
        "reply",
        "panel-content",
        "panel-content",
        "panel-content",
        "panel-editor-choices",
        "panel-editor-status",
        "panel-editor-status",
        "panel-viewed",
    ][step];
    if find_control(&window, key).is_none()
        || (step == 1
            && (!control(&window, "reply")
                .downcast::<NSTextView>()
                .expect("reply view")
                .string()
                .to_string()
                .contains("Tail Done")
                || control(&window, "send")
                    .downcast::<NSButton>()
                    .expect("send button")
                    .isEnabled()))
    {
        assert!(attempts < 200, "waiting for {key} at {step}");
        return schedule(step, attempts + 1);
    }
    match step {
        0 | 1 => {
            if step == 1 {
                super::mac::check_send(&window, false);
            }
            let editor = draft(&window);
            // SAFETY: This test owns the empty composer in a synthetic window.
            unsafe {
                editor.insertText_replacementRange(
                    &NSString::from_str(if step == 0 { "Review" } else { "keep 🍊" }),
                    NSRange::new(0, 0),
                );
            }
            if step == 0 {
                press(&window, "send");
            } else {
                editor.setSelectedRange(NSRange::new(5, 2));
                if directory.is_some() {
                    press(&window, "panel-toggle");
                    if option("--diff-only") {
                        control(&window, "panel-launcher");
                    } else {
                        send_key(&window, "t", 17, NSEventModifierFlags::empty());
                        control(&window, "panel-no-tasks");
                    }
                    super::mac::drag_panel(
                        &window,
                        742.,
                        if option("--narrow") { 922. } else { 642. },
                    );
                }
                let doc = control(&window, "reply")
                    .downcast::<NSTextView>()
                    .expect("reply view");
                let click = |needle| click_reply(&window, needle);
                assert!(card_button(&doc, "1 changed file", 18.).isAccessibilityExpanded());
                click("changed file");
                assert!(!card_button(&doc, "1 changed file", 18.).isAccessibilityExpanded());
                click("changed file");
                assert!(card_button(&doc, "1 changed file", 18.).isAccessibilityExpanded());
                card_button(&doc, "Open diff", 27.);
                check_card_copy(&doc);
                click("Open diff");
            }
        }
        2..=4 => {
            let patch = control(&window, key)
                .downcast::<NSTextView>()
                .expect("diff text")
                .string()
                .to_string();
            let scope = control(&window, "panel-scope")
                .downcast::<NSButton>()
                .expect("scope button");
            let git = step == 3;
            assert_eq!(
                scope.title().to_string(),
                if git {
                    "Uncommitted, 1 file"
                } else {
                    "Turn: Review"
                }
            );
            assert_eq!(patch.contains("+historical 🍊"), !git, "{patch}");
            assert_eq!(patch.contains("+fn changed()"), git, "{patch}");
            let doc = control(&window, key)
                .downcast::<NSTextView>()
                .expect("patch view");
            if step == 2 && option("--no-wrap") {
                let wrap = control(&window, "panel-wrap");
                assert_eq!(
                    wrap.toolTip().expect("wrap action").to_string(),
                    "Enable line wrap"
                );
                let scroll = doc.enclosingScrollView().expect("diff scroll");
                let horizontal = super::scrollbars::track(&scroll, "peel-scroll-x");
                assert!(
                    doc.isHorizontallyResizable(),
                    "saved diff unexpectedly wraps"
                );
                press(&window, "panel-wrap");
                assert!(
                    horizontal.isHidden(),
                    "switching to wrap kept the scrollbar"
                );
                println!("AppKit respected saved word wrap and restored wrapped review");
            }
            check_palette(&doc, &patch, git);
            let removed = patch
                .find(if git { "-fn original()" } else { "-old" })
                .expect("removed line");
            let start = patch[..removed].encode_utf16().count();
            // SAFETY: Both TextKit objects are attached to the test's live view.
            let (layout, container) = unsafe {
                (
                    doc.layoutManager().expect("layout"),
                    doc.textContainer().expect("container"),
                )
            };
            if option("--split") {
                let position = |needle| {
                    let at = patch.find(needle).expect("split source");
                    let glyph =
                        layout.glyphIndexForCharacterAtIndex(patch[..at].encode_utf16().count());
                    layout.ensureLayoutForTextContainer(&container);
                    // SAFETY: The glyph is laid out and no range is requested.
                    let row = unsafe {
                        layout.lineFragmentRectForGlyphAtIndex_effectiveRange(
                            glyph,
                            std::ptr::null_mut(),
                        )
                    };
                    let x = row.origin.x + layout.locationForGlyphAtIndex(glyph).x;
                    objc2_foundation::NSPoint::new(x, row.origin.y)
                };
                let left = position(if git { "-fn original" } else { "-old" });
                let right = position(if git { "+fn changed" } else { "+historical" });
                save(if git {
                    "review-split-git.png"
                } else {
                    "review-split-turn.png"
                });
                let column = container.size().width / 2. - container.lineFragmentPadding();
                assert!(
                    (left.y - right.y).abs() < 2. && (right.x - left.x - column).abs() < 1.,
                    "misaligned split cells {left:?} {right:?} in {column} pt columns"
                );
                if !git {
                    press(&window, "panel-scope");
                    send_key(&window, "\u{f700}", 126, NSEventModifierFlags::Function);
                    enter(&window);
                    return schedule(3, 0);
                }
                let next = position(" fn next");
                let last = position("+    finish");
                assert!(
                    next.y > right.y + 50. && last.y > next.y,
                    "wrapped rows overlap"
                );
                println!("AppKit split turn, working tree and asymmetric wrap passed");
            }
            let glyph = layout.glyphIndexForCharacterAtIndex(start);
            let x = layout
                .boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container)
                .origin
                .x;
            if option("--split") {
                assert!(x >= 40., "missing line columns, text starts at {x}");
            } else {
                let glyph = layout.glyphIndexForCharacterAtIndex(start + 1);
                let text = layout
                    .boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container)
                    .origin
                    .x;
                assert!(
                    x >= 75. && text >= 88. && text - x >= 12.,
                    "missing line columns or sign gap, sign at {x} and text at {text}"
                );
                if git {
                    check_resize(&window, &doc);
                }
            }
            if git {
                if !option("--split") {
                    super::chat::check_git_review(&patch);
                }
                save("review-git.png");
                for (action, expected) in [
                    ("Show raw patch", super::chat::git_patch()),
                    ("Show changes", patch.clone()),
                ] {
                    let list = control(&window, "panel-review")
                        .downcast::<NSTableView>()
                        .expect("file list");
                    let event = super::mac::secondary_click(&window, &list, 0);
                    let menu = list.menuForEvent(&event).expect("file menu");
                    let index = menu.indexOfItemWithTitle(&NSString::from_str(action));
                    assert!(index >= 0, "{action}");
                    menu.performActionForItemAtIndex(index);
                    assert_eq!(doc.string().to_string(), expected);
                }
                let wrap = control(&window, "panel-wrap")
                    .downcast::<NSButton>()
                    .expect("wrap");
                let scroll = doc.enclosingScrollView().expect("diff scroll");
                let horizontal = super::scrollbars::track(&scroll, "peel-scroll-x");
                assert!(horizontal.isHidden(), "wrapped diff has a horizontal bar");
                assert!(wrap.image().is_some());
                assert_eq!(
                    wrap.toolTip().expect("wrap action").to_string(),
                    "Disable line wrap"
                );
                assert_eq!(
                    control(&window, "panel-whitespace")
                        .toolTip()
                        .expect("whitespace action")
                        .to_string(),
                    "Hide whitespace changes"
                );
                let index = |s: &str| {
                    patch[..patch.find(s).expect("long line")]
                        .encode_utf16()
                        .count()
                };
                let last = index("THE_LINE_END");
                let range = NSRange::new(last, "THE_LINE_END".len());
                doc.setSelectedRange(range);
                let pos = |at| {
                    let glyph = layout.glyphIndexForCharacterAtIndex(at);
                    layout
                        .boundingRectForGlyphRange_inTextContainer(
                            NSRange::new(glyph, 1),
                            &container,
                        )
                        .origin
                };
                let first = index("+fn changed");
                let check_gap = || {
                    let left = pos(index("12 unmodified")).x;
                    let right = pos(index("lines\n fn next")).x;
                    let center = doc.visibleRect().size.width / 2.;
                    assert!(
                        left < center && right > center,
                        "gap spans {left}..{right}, center {center}, horizontal {}, frame {:?}",
                        doc.isHorizontallyResizable(),
                        doc.frame()
                    );
                };
                check_gap();
                assert!(pos(last).y > pos(first).y);
                press(&window, "panel-wrap");
                assert_eq!(
                    wrap.toolTip().expect("wrap action").to_string(),
                    "Enable line wrap"
                );
                assert_eq!(NSTextInputClient::selectedRange(&*doc), range);
                assert_eq!(
                    pos(last).y,
                    pos(first).y,
                    "container {:?}, max {:?}, frame {:?}, resizable {}",
                    container.containerSize(),
                    doc.maxSize(),
                    doc.frame(),
                    doc.isHorizontallyResizable()
                );
                check_gap();
                assert!(pos(last).x > doc.visibleRect().size.width);
                assert!(pos(last).x < 10000., "unbounded line width {:?}", pos(last));
                assert!(!horizontal.isHidden(), "long line lost its horizontal bar");
                assert!(!scroll.hasHorizontalScroller());
                let before = doc.visibleRect().origin;
                let moved = if before.x > 0. {
                    horizontal.accessibilityPerformDecrement()
                } else {
                    horizontal.accessibilityPerformIncrement()
                };
                assert!(moved);
                assert_ne!(doc.visibleRect().origin.x, before.x);
                assert_eq!(doc.visibleRect().origin.y, before.y);
                assert_eq!(NSTextInputClient::selectedRange(&*doc), range);
                doc.scrollPoint(before);
                let divider = control(&window, "panel-resize").frame().origin.x + 5.;
                let width = doc.visibleRect().size.width;
                let resized = divider + if option("--narrow") { -80. } else { 80. };
                super::mac::drag_panel(&window, divider, resized);
                if option("--narrow") {
                    assert!(doc.visibleRect().size.width > width);
                } else {
                    assert!(doc.visibleRect().size.width < width);
                }
                check_gap();
                assert_eq!(NSTextInputClient::selectedRange(&*doc), range);
                assert_eq!(pos(last).y, pos(first).y);
                super::mac::drag_panel(&window, resized, divider);
                doc.scrollRangeToVisible(range);
                let visible = doc.visibleRect();
                assert!(
                    visible.origin.x > 0.
                        && pos(last).x >= visible.origin.x
                        && pos(last).x < visible.origin.x + visible.size.width,
                    "end {:?} visible {visible:?} frame {:?}",
                    pos(last),
                    doc.frame()
                );
                press(&window, "panel-wrap");
                assert_eq!(NSTextInputClient::selectedRange(&*doc), range);
                assert!(pos(last).y > pos(first).y);
                assert_eq!(doc.visibleRect().origin.x, 0.);
                assert!(horizontal.isHidden(), "wrapping left a horizontal bar");
                assert_eq!(doc.string().to_string(), patch);
                press(&window, "panel-wrap");
                doc.setSelectedRange(NSRange::new(0, 0));
                doc.scrollPoint(objc2_foundation::NSPoint::new(150., 0.));
                assert_eq!(doc.visibleRect().origin.x, 150.);
                super::mac::drag_panel(&window, divider, resized);
                assert_eq!(
                    doc.visibleRect().origin.x,
                    150.,
                    "lost horizontal reading position on resize"
                );
                super::mac::drag_panel(&window, resized, divider);
                press(&window, "panel-wrap");
                assert_eq!(doc.visibleRect().origin.x, 0.);
                println!("AppKit diff wrap, selection and horizontal scroll passed");
                press(&window, "panel-wrap");
                assert!(window.makeFirstResponder(Some(&doc)));
                let original = NSRange::new(first, 3);
                doc.setSelectedRange(original);
                assert!(super::mac::shortcut(&window, "f", 3, false));
                let field = control(&window, "panel-find")
                    .downcast::<NSTextField>()
                    .expect("find field");
                let editor = field
                    .currentEditor()
                    .expect("focused search field")
                    .downcast::<NSTextView>()
                    .expect("field editor");
                // SAFETY: Input goes to this fixture's own focused field editor.
                unsafe {
                    editor.insertText_replacementRange(
                        &NSString::from_str("the_line_end"),
                        NSRange::new(0, editor.string().length()),
                    );
                }
                assert_eq!(NSTextInputClient::selectedRange(&*doc), range);
                let visible = doc.visibleRect();
                assert!(
                    visible.origin.x > 0.
                        && pos(last).x >= visible.origin.x
                        && pos(last).x < visible.origin.x + visible.size.width
                );
                assert!(field.currentEditor().is_some());
                save("review-long-find.png");
                // SAFETY: Replace the query in this fixture's own editor.
                unsafe {
                    editor.insertText_replacementRange(
                        &NSString::from_str("long_value"),
                        NSRange::new(0, "the_line_end".len()),
                    );
                }
                let hit = |i| {
                    NSRange::new(
                        index("long_value") + i * "long_value ".len(),
                        "long_value".len(),
                    )
                };
                assert_eq!(NSTextInputClient::selectedRange(&*doc), hit(0));
                send_key(&window, "\r", 36, NSEventModifierFlags::Shift);
                assert_eq!(NSTextInputClient::selectedRange(&*doc), hit(25));
                enter(&window);
                assert_eq!(NSTextInputClient::selectedRange(&*doc), hit(0));
                assert!(field.currentEditor().is_some());
                send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
                assert!(find_control(&window, "panel-find").is_none());
                assert_eq!(NSTextInputClient::selectedRange(&*doc), original);
                assert!(window.firstResponder().as_deref() == Some(&*doc));
                assert!(super::mac::shortcut(&window, "f", 3, false));
                assert!(window.makeFirstResponder(Some(&doc)));
                send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
                assert!(find_control(&window, "panel-find").is_none());
                assert_eq!(NSTextInputClient::selectedRange(&*doc), original);
                press(&window, "panel-wrap");
                println!("AppKit diff find, UTF-16 selection, scrolling and focus passed");
                if option("--split") {
                    window.close();
                    return;
                }
            }
            let count = || {
                control(&window, "panel-viewed")
                    .downcast::<NSTextField>()
                    .expect("viewed count")
                    .stringValue()
                    .to_string()
            };
            assert_eq!(count(), "0 of 1 viewed");
            if step == 2 {
                let text = control(&window, "panel-content")
                    .downcast::<NSTextView>()
                    .expect("patch");
                assert_eq!(
                    text.textContainerInset(),
                    objc2_foundation::NSSize::new(4., 0.),
                    "diff text keeps the panel gutter"
                );
                let shown = text.convertRect_toView(text.visibleRect(), None);
                let right = window
                    .contentView()
                    .expect("window content")
                    .frame()
                    .size
                    .width;
                let handle = control(&window, "panel-resize").frame();
                assert!(
                    (shown.origin.x - handle.origin.x - 5.).abs() <= 1.
                        && (shown.origin.x + shown.size.width - right).abs() <= 1.,
                    "row fills cannot reach the panel edges, {shown:?} beside {handle:?}"
                );
                let center = |key| {
                    let frame = control(&window, key).frame();
                    frame.origin.y + frame.size.height / 2.
                };
                assert!(
                    (center("panel-all") - center("panel-fold")).abs() < 2.,
                    "review filters and fold should share one row"
                );
                assert!(
                    (center("panel-scope") - center("panel-refresh")).abs() < 2.,
                    "scope and refresh should share one row"
                );
                if option("--narrow") {
                    let fold = control(&window, "panel-fold");
                    assert_eq!(
                        fold.accessibilityLabel().expect("fold label").to_string(),
                        "Collapse all"
                    );
                    assert!(fold.visibleRect().size.width >= 24.);
                    assert_eq!(
                        control(&window, "panel-note")
                            .downcast::<NSTextField>()
                            .expect("additions")
                            .stringValue()
                            .to_string(),
                        "+1"
                    );
                }
                save("review-open.png");
                if directory.is_some() {
                    assert!(window.makeFirstResponder(Some(&text)));
                    assert!(super::mac::shortcut(&window, "f", 3, false));
                    let field = control(&window, "panel-find")
                        .downcast::<NSTextField>()
                        .expect("find");
                    let editor = field
                        .currentEditor()
                        .expect("focus")
                        .downcast::<NSTextView>()
                        .expect("editor");
                    let query = "historical";
                    // SAFETY: Insert into this fixture's focused, empty search field.
                    unsafe {
                        editor.insertText_replacementRange(
                            &NSString::from_str(query),
                            NSRange::new(0, 0),
                        );
                    }
                    let start = patch[..patch.find(query).expect("recorded edit")]
                        .encode_utf16()
                        .count();
                    assert_eq!(
                        NSTextInputClient::selectedRange(&*text),
                        NSRange::new(start, query.len())
                    );
                    let files = control(&window, "panel-review")
                        .downcast::<NSTableView>()
                        .expect("file list");
                    assert_eq!(files.selectedRow(), -1, "text hit selected the file");
                    save("review-find.png");
                    check_match_frame(&text, true);
                    send_key(&window, "\u{1b}", 53, NSEventModifierFlags::empty());
                    assert!(window.firstResponder().as_deref() == Some(&*text));
                    check_match_frame(&text, false);
                }
                press(&window, "panel-tests");
                assert!(find_control(&window, "panel-content").is_none());
                press(&window, "panel-code");
                super::limits::semantics::check_selected(
                    &window,
                    &["panel-all", "panel-code", "panel-tests", "panel-docs"],
                    "panel-code",
                );
                assert_eq!(count(), "0 of 1 viewed");
                press(&window, "panel-all");
                let list = control(&window, "panel-review")
                    .downcast::<NSTableView>()
                    .expect("file list");
                assert_eq!(list.numberOfRows(), 1);
                assert!(window.makeFirstResponder(Some(&list)));
                let body = || {
                    control(&window, "panel-content")
                        .downcast::<NSTextView>()
                        .expect("review document")
                        .string()
                        .to_string()
                };
                let click = |start, end| {
                    let rect = list.rectOfRow(0);
                    let point = |x| {
                        list.convertPoint_toView(
                            objc2_foundation::NSPoint::new(
                                x,
                                rect.origin.y + rect.size.height / 2.,
                            ),
                            None,
                        )
                    };
                    let mouse = |kind, x| {
                        NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                        kind, point(x), NSEventModifierFlags::empty(), 0.,
                        window.windowNumber(), None, 1, 1, 1.,
                    ).expect("file header click")
                    };
                    let up = mouse(NSEventType::LeftMouseUp, end);
                    window.postEvent_atStart(&up, true);
                    window.sendEvent(&mouse(NSEventType::LeftMouseDown, start));
                    // SAFETY: Foundation exports the default run loop mode as an immutable string.
                    let mode = unsafe { objc2_foundation::NSDefaultRunLoopMode };
                    if let Some(release) = window.nextEventMatchingMask_untilDate_inMode_dequeue(
                        NSEventMask::LeftMouseUp,
                        Some(&objc2_foundation::NSDate::distantPast()),
                        mode,
                        true,
                    ) {
                        assert_eq!(release.windowNumber(), window.windowNumber());
                        assert_eq!(release.locationInWindow(), up.locationInWindow());
                        window.sendEvent(&release);
                    }
                };
                let checkbox = || {
                    let cell = list
                        .viewAtColumn_row_makeIfNecessary(0, 0, true)
                        .expect("file cell");
                    cell.subviews()
                        .iter()
                        .find_map(|v| v.downcast::<NSButton>().ok())
                        .expect("native checkbox")
                };
                assert_eq!(checkbox().state(), NSControlStateValueOff);
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*checkbox())
                        .expect("checkbox label")
                        .to_string(),
                    "demo.rs"
                );
                click(125., 14.);
                assert_eq!(body(), patch);
                assert_eq!(count(), "0 of 1 viewed");
                click(125., 125.);
                assert_eq!(count(), "0 of 1 viewed");
                assert!(!body().contains("+historical"), "file click should fold");
                enter(&window);
                assert_eq!(body(), patch);
                click(14., 14.);
                assert_eq!(count(), "1 of 1 viewed");
                assert_eq!(checkbox().state(), NSControlStateValueOn);
                assert!(!body().contains("+historical"));
                save("review-viewed.png");
                assert!(window.makeFirstResponder(Some(&list)));
                assert!(window.firstResponder().as_deref() == Some(&*list));
                send_key(&window, "\r", 36, NSEventModifierFlags::Shift);
                assert!(body().contains("+historical"));
                assert_eq!(count(), "1 of 1 viewed");
                send_key(&window, " ", 49, NSEventModifierFlags::empty());
                assert_eq!(checkbox().state(), NSControlStateValueOff);
                assert_eq!(count(), "0 of 1 viewed");
                press(&window, "panel-fold");
                assert!(!body().contains("+historical"));
                press(&window, "panel-fold");
                press(&window, "panel-all");
                assert_eq!(patch, body());
                println!("AppKit file review filters, marks, keyboard folds and focus passed");
            }
            if step == 4 {
                let list = control(&window, "panel-review")
                    .downcast::<NSTableView>()
                    .expect("review table");
                assert!(window.makeFirstResponder(Some(&list)));
                send_key(&window, " ", 49, NSEventModifierFlags::empty());
                assert_eq!(count(), "1 of 1 viewed");
                press(&window, "panel-close");
                let editor = draft(&window);
                assert_eq!(editor.string().to_string(), "keep 🍊");
                assert_eq!(
                    NSTextInputClient::selectedRange(&*editor),
                    NSRange::new(5, 2)
                );
                assert!(window.firstResponder().as_deref() == Some(&*editor));
                println!("AppKit recorded turn, working tree, keyboard scope, draft selection and focus passed");
                click_reply(&window, "Open diff");
                return schedule(8, 0);
            }
            let open = control(&window, "panel-open-editor")
                .downcast::<NSButton>()
                .expect("Open button");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*open)
                    .expect("Open label")
                    .to_string(),
                "Open demo.rs in editor"
            );
            press(&window, "panel-open-editor");
            return schedule(if git { 7 } else { 5 }, 0);
        }
        5 => {
            let picker = control(&window, key)
                .downcast::<NSTableView>()
                .expect("editor list");
            assert_eq!(picker.numberOfRows(), 1);
            assert!(window.firstResponder().as_deref() == Some(&*picker));
            enter(&window);
        }
        6 | 7 => {
            let git = step == 7;
            let message = control(&window, key)
                .downcast::<NSTextField>()
                .expect("open result")
                .stringValue()
                .to_string();
            if message == "Opening…" {
                assert!(attempts < 200);
                return schedule(step, attempts + 1);
            }
            assert_eq!(
                message,
                if git {
                    "Opened in fixture Git"
                } else {
                    "Opened in fixture turn"
                }
            );
            if !git {
                let files = control(&window, "panel-review");
                assert!(window.firstResponder().as_deref() == Some(&*files));
            }
            println!("AppKit editor intent passed, {message}");
            press(&window, "panel-scope");
            let table = control(&window, "panel-scopes")
                .downcast::<NSTableView>()
                .expect("scope list");
            assert_eq!(table.numberOfRows(), 2);
            let visible = table.visibleRect();
            let first = table.rectOfRow(0);
            let last = table.rectOfRow(1);
            assert!(
                visible.origin.y <= first.origin.y
                    && visible.origin.y + visible.size.height >= last.origin.y + last.size.height,
                "both scope choices must fit, got {visible:?} for {first:?} through {last:?}"
            );
            assert!(window.firstResponder().as_deref() == Some(&*table));
            assert_eq!(table.selectedRow(), if git { 0 } else { 1 });
            let (key, code) = if git {
                ("\u{f701}", 125)
            } else {
                ("\u{f700}", 126)
            };
            send_key(&window, key, code, NSEventModifierFlags::Function);
            assert_eq!(table.selectedRow(), if git { 1 } else { 0 });
            enter(&window);
            return schedule(if git { 4 } else { 3 }, 0);
        }
        8 => {
            let count = control(&window, key)
                .downcast::<NSTextField>()
                .expect("reopened count");
            assert_eq!(count.stringValue().to_string(), "1 of 1 viewed");
            save("review-reopened.png");
            println!("AppKit reopened the same turn with its viewed mark");
            window.close();
            return;
        }
        _ => unreachable!(),
    }
    schedule(step + 1, 0);
}

fn check_resize(window: &NSWindow, doc: &NSTextView) {
    let handle = control(window, "panel-resize");
    let edge = handle.frame().origin.x;
    let grab = edge + handle.frame().size.width - 1.;
    let inside = doc.convertRect_toView(doc.visibleRect(), None).origin.x;
    assert!(
        inside < grab,
        "the diff at {inside} no longer reaches under the handle at {grab}"
    );
    super::mac::drag_panel(window, grab, grab - 20.);
    assert_eq!(
        handle.frame().origin.x,
        edge - 20.,
        "the diff blocks resizing"
    );
    super::mac::drag_panel(window, grab - 20., grab);
    assert_eq!(handle.frame().origin.x, edge);
    println!("AppKit panel resizes from inside the diff edge");
}
