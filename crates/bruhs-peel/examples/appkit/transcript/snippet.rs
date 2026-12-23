use super::*;
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;
#[cfg(feature = "test-support")]
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};

const REVIEW: &str = " // A longer fruit review";
const LINE: &str = "let fruit = \"🍊\";";

pub(super) fn initial(longer: bool) -> String {
    format!(
        "I found the **counter** in the orchard.\n\n```rust\n{LINE}{}",
        if longer { REVIEW } else { "" }
    )
}

fn action(w: &NSWindow, key: &str) -> Retained<NSButton> {
    control(w, key)
        .downcast::<NSButton>()
        .expect("snippet action")
}

pub(super) fn check(w: &NSWindow, view: &NSTextView, inline: bool) {
    let text = view.string().to_string();
    let start = text.find(LINE).expect("first code line");
    let units = text[..start].encode_utf16().count();
    // SAFETY: The attached manager owns this first glyph. No effective range is requested.
    let (glyphs, line, first) = unsafe {
        let layout = view.layoutManager().expect("transcript layout");
        let at = layout.glyphIndexForCharacterAtIndex(units);
        let first = layout.boundingRectForGlyphRange_inTextContainer(
            NSRange::new(at, 1),
            &view.textContainer().expect("text container"),
        );
        let used =
            layout.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(at, std::ptr::null_mut());
        let line = layout.lineFragmentRectForGlyphAtIndex_effectiveRange(at, std::ptr::null_mut());
        (used, line, first)
    };
    let origin = view.textContainerOrigin();
    let code_right = origin.x + glyphs.origin.x + glyphs.size.width;
    let y = origin.y + line.origin.y;
    let copy = action(w, "copy-snippet-0");
    let wrap = action(w, "wrap-snippet-0");
    println!("Snippet inline={inline} source edge {code_right}, line {y}, glyphs {glyphs:?}, Copy {:?}, Wrap {:?}",copy.frame(),wrap.frame());
    let children = view.accessibilityChildren().expect("transcript actions");
    for button in [&copy, &wrap] {
        let cell = button.cell().expect("action cell");
        assert!(cell.isAccessibilityElement() && cell.isAccessibilityEnabled());
        assert_eq!(cell.accessibilityLabel(), button.accessibilityLabel());
        assert!(cell
            .accessibilityLabel()
            .expect("spoken action name")
            .to_string()
            .contains("Rust code"));
        assert_eq!(
            children
                .iter()
                .filter(|child| std::ptr::eq(
                    &**child,
                    AsRef::<objc2::runtime::AnyObject>::as_ref(&*cell)
                ))
                .count(),
            1,
            "AX action count"
        );
        let frame = button.frame();
        assert!(!button.isHidden() && frame.size.height >= 24.);
        if inline {
            assert!(frame.origin.x >= code_right + 8., "button overlaps source");
            assert!(frame.origin.y <= y && frame.origin.y + frame.size.height > y + 10.);
            let point = button.convertPoint_toView(
                NSPoint::new(frame.size.width / 2., frame.size.height / 2.),
                None,
            );
            let hit = w
                .contentView()
                .expect("content")
                .hitTest(point)
                .expect("action hit");
            assert!(hit.isDescendantOf(button), "wrong snippet hit");
        } else {
            assert!((frame.origin.y + frame.size.height - (origin.y + first.origin.y)).abs() < 2.);
        }
    }
    if inline {
        assert!(wrap.frame().origin.x + wrap.frame().size.width <= copy.frame().origin.x);
    }
}

pub(super) fn press_wrap(w: &NSWindow) {
    let toggle = action(w, "wrap-snippet-0");
    toggle
        .cell()
        .expect("Wrap cell")
        .accessibilityPerformPress();
}

#[cfg(feature = "test-support")]
pub(super) fn copy(w: &NSWindow, view: &NSTextView) {
    let button = action(w, "copy-snippet-0");
    let board = NSPasteboard::pasteboardWithUniqueName();
    let selection = view.selectedRange();
    // SAFETY: Only the fixture build provides this selector. It routes the button to a private pasteboard.
    unsafe {
        let _: () = objc2::msg_send![&button,peelUseTestBoard:&*board];
        button.performClick(None);
        assert_eq!(
            board
                .stringForType(NSPasteboardTypeString)
                .expect("copied code on private pasteboard")
                .to_string(),
            format!("{LINE}{REVIEW}\nlet count = 7;")
        );
    }
    board.clearContents();
    assert_eq!(view.selectedRange(), selection);
    assert_eq!(
        button
            .cell()
            .expect("Copy cell")
            .accessibilityLabel()
            .expect("Copy feedback label")
            .to_string(),
        "Copied Rust code"
    );
}
