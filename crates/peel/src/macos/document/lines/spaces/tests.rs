use super::*;
use crate::{DocumentId, DocumentLayout, Paragraph, TextBuffer, TextSnapshot, TextStyle};
use objc2_foundation::NSSize;

const GPUI: DocumentLayout = DocumentLayout {
    spaces_take_room: true,
    top: 0,
    bottom: 0,
};

struct Page {
    storage: Retained<NSTextStorage>,
    layout: Retained<NSLayoutManager>,
    container: Retained<NSTextContainer>,
    _lines: Retained<Lines>,
}

impl Page {
    fn new(layout: DocumentLayout, room: f64) -> Self {
        let storage = NSTextStorage::new();
        let manager = NSLayoutManager::new();
        let size = NSSize::new(room + 10., 0.);
        let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), size);
        manager.addTextContainer(&container);
        storage.addLayoutManager(&manager);
        let lines = Lines::attach(&manager);
        lines.update(0, layout);
        Self {
            storage,
            layout: manager,
            container,
            _lines: lines,
        }
    }

    fn show(&self, text: &TextSnapshot, since: Option<&TextSnapshot>) -> Vec<String> {
        let delta = since.and_then(|old| {
            text.appended_since(old)
                .map(|start| (start, old.utf16_len()))
        });
        crate::macos::apple_text::update(&self.storage, text, delta, None);
        self.lines()
    }

    fn lines(&self) -> Vec<String> {
        self.layout.ensureLayoutForTextContainer(&self.container);
        let text = self.storage.string();
        let mut at = 0;
        let mut lines = Vec::new();
        while at < self.layout.numberOfGlyphs() {
            let mut range = NSRange::new(0, 0);
            // SAFETY: The glyph is laid out and the range outlives the call.
            unsafe {
                self.layout
                    .lineFragmentRectForGlyphAtIndex_effectiveRange(at, &mut range)
            };
            // SAFETY: The range came from this manager. No glyph range is requested.
            let chars = unsafe {
                self.layout
                    .characterRangeForGlyphRange_actualGlyphRange(range, std::ptr::null_mut())
            };
            lines.push(text.substringWithRange(chars).to_string());
            at = range.location + range.length;
        }
        lines
    }
}

fn style() -> TextStyle {
    TextStyle {
        font: crate::Font::Monospace,
        size: 14,
        ..TextStyle::default()
    }
}

fn advance() -> f64 {
    let page = Page::new(DocumentLayout::default(), 400.);
    page.show(&body("aaaaaaaaaa", None).snapshot(), None);
    crate::macos::decoration::advance(&page.storage, NSRange::new(0, 10)) / 10.
}

fn body(text: &str, paragraph: Option<Paragraph>) -> TextBuffer {
    let mut body = TextBuffer::for_document(&DocumentId::with_layout(GPUI));
    body.set_paragraph(paragraph);
    body.push_styled(text, style());
    body
}

#[test]
fn a_word_moves_down_when_the_space_after_it_does_not_fit() {
    let text = "alpha beta gamma delta\nsecond paragraph here";
    let room = advance() * 16.5;
    let usual = Page::new(DocumentLayout::default(), room);
    assert_eq!(
        usual.show(&body(text, None).snapshot(), None),
        ["alpha beta gamma ", "delta\n", "second paragraph ", "here"],
        "documents that did not ask keep AppKit's lines"
    );
    let page = Page::new(GPUI, room);
    let moved = ["alpha beta ", "gamma delta\n", "second ", "paragraph here"];
    assert_eq!(page.show(&body(text, None).snapshot(), None), moved);
    assert_eq!(page.storage.string().to_string(), text);
    let wider = Page::new(GPUI, advance() * 17.1);
    assert_eq!(
        wider.show(&body(text, None).snapshot(), None)[0],
        "alpha beta gamma ",
        "a space that fits stays"
    );
}

#[test]
fn a_word_alone_on_its_line_is_not_split() {
    let page = Page::new(GPUI, advance() * 10.5);
    assert_eq!(
        page.show(&body("persimmons are ripe", None).snapshot(), None),
        ["persimmons ", "are ripe"]
    );
    assert_eq!(
        page.show(&body("    lychee nut", None).snapshot(), None),
        ["    lychee ", "nut"],
        "an indent is not a place to break"
    );
}

#[test]
fn list_items_and_indents_measure_from_their_own_edges() {
    let item = Paragraph {
        inset: 40,
        first_line_inset: Some(0),
        end_inset: 20,
        marker_gap: Some(8),
        ..Paragraph::default()
    };
    let page = Page::new(GPUI, 60. + advance() * 16.5);
    let text = "1.\talpha beta gamma delta epsilon zeta";
    let usual = Page::new(DocumentLayout::default(), 60. + advance() * 16.5);
    assert_eq!(
        usual.show(&body(text, Some(item)).snapshot(), None),
        ["1.\talpha beta gamma ", "delta epsilon ", "zeta"]
    );
    assert_eq!(
        page.show(&body(text, Some(item)).snapshot(), None),
        ["1.\talpha beta ", "gamma delta ", "epsilon zeta"]
    );
}

#[test]
fn streaming_edits_and_resizing_agree_with_a_full_layout() {
    let words = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu ";
    let room = advance() * 16.5;
    let full = |text: &str, room| Page::new(GPUI, room).show(&body(text, None).snapshot(), None);
    let live = Page::new(GPUI, room);
    let mut text = body("", None);
    let mut shown: Option<TextSnapshot> = None;
    let mut sent = String::new();
    for piece in words.repeat(4).split_inclusive(['a', ' ']) {
        text.push_styled(piece, style());
        sent.push_str(piece);
        let next = text.snapshot();
        assert_eq!(live.show(&next, shown.as_ref()), full(&sent, room));
        shown = Some(next);
    }
    let plain = NSString::from_str("persimmon");
    live.storage
        .replaceCharactersInRange_withString(NSRange::new(100, 4), &plain);
    let edited = live.storage.string().to_string();
    assert_eq!(live.lines(), full(&edited, room), "after an edit");
    for extra in [90., 30., 0.] {
        live.container
            .setContainerSize(NSSize::new(room + 10. + extra, 0.));
        assert_eq!(live.lines(), full(&edited, room + extra), "after resizing");
    }
}

fn stored(text: &str, style: TextStyle) -> Retained<NSTextStorage> {
    let mut body = TextBuffer::default();
    body.push_styled(text, style);
    let storage = NSTextStorage::new();
    crate::macos::apple_text::update(&storage, &body.snapshot(), None, None);
    storage
}

#[test]
fn counting_fixed_pitch_characters_agrees_with_typesetting_them() {
    let text = "let a = b => c != d; fn main() -> i32 { 0 } // office fluffy ";
    let all = NSRange::new(0, text.len());
    for size in [11, 12, 13, 14, 17] {
        let storage = stored(text, TextStyle { size, ..style() });
        let counted = width::counted(&storage, all, text).expect("fixed-pitch text");
        let typeset = crate::macos::decoration::advance(&storage, all);
        assert!(
            (counted - typeset).abs() < 1e-6,
            "{counted} is not {typeset}"
        );
        let part = NSRange::new(4, 20);
        let counted = width::counted(&storage, part, &text[4..24]).expect("part");
        let typeset = crate::macos::decoration::advance(&storage, part);
        assert!(
            (counted - typeset).abs() < 1e-6,
            "{counted} is not {typeset}"
        );
    }
}

#[test]
fn only_plain_fixed_pitch_text_is_measured_by_counting() {
    let words = "alpha beta ";
    let all = NSRange::new(0, words.len());
    let system = TextStyle {
        font: crate::Font::System,
        ..style()
    };
    assert_eq!(width::counted(&stored(words, system), all, words), None);
    let accented = "caf\u{e9} \u{1f34a} ";
    let units = NSRange::new(0, accented.encode_utf16().count());
    assert_eq!(
        width::counted(&stored(accented, style()), units, accented),
        None
    );
    let spaced = stored(words, style());
    // SAFETY: AppKit defines the kern attribute as a number, on a range inside the storage.
    unsafe {
        spaced.addAttribute_value_range(
            objc2_app_kit::NSKernAttributeName,
            &NSNumber::new_f64(4.),
            NSRange::new(3, 1),
        );
    }
    assert_eq!(width::counted(&spaced, all, words), None);
}
