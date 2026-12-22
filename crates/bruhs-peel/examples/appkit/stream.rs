use super::mac::{control, test_window};
use objc2_app_kit::{NSButton, NSText, NSTextView};
use objc2_foundation::NSRange;
use peel::{button, column, document, App, Context, Font, TextBuffer, TextStyle, View};

const ROWS: usize = 10_000;
const LINE: &str =
    "Café 👩🏽‍💻 — 日本語 · A synthetic conversation with punctuation and a link to an offline page.\n";

struct Transcript(TextBuffer, bool);

#[derive(Clone)]
enum Action {
    Append,
    Earlier,
}

impl Transcript {
    fn append(&mut self) {
        self.0.push_styled(
            LINE,
            TextStyle {
                font: Font::Monospace,
                ..Default::default()
            },
        );
    }
}

impl App for Transcript {
    type Action = Action;
    fn scrollbar_style(&self) -> Option<peel::ScrollbarStyle> {
        bruhs_peel::sidebar().scrollbar_style()
    }
    fn view(&self) -> View<Action> {
        column([
            document(
                "log",
                "Conversation",
                self.0.snapshot().start_at_top(self.1),
            ),
            button("more", "Append", Action::Append),
            button("earlier", "Earlier messages", Action::Earlier),
        ])
    }
    fn update(&mut self, action: Action, _: &mut Context<Action>) {
        match action {
            Action::Append => self.append(),
            Action::Earlier => {
                let mut history = TextBuffer::default();
                history.push("Earlier question\n");
                history.push(&self.0.snapshot().text());
                *self = Transcript(history, true);
            }
        }
    }
}

fn check() {
    let window = test_window();
    let content = window.contentView().expect("window content");
    let view = control(&window, "log")
        .downcast::<NSTextView>()
        .expect("transcript");
    let text: &NSText = &view;
    let button = control(&window, "more")
        .downcast::<NSButton>()
        .expect("append button");
    let append = || {
        // SAFETY: The target and selector are this live button's own action pair.
        unsafe { assert!(button.sendAction_to(button.action(), button.target().as_deref())) };
        content.displayIfNeeded();
    };
    let units = LINE.encode_utf16().count();
    assert_eq!(text.string().length(), units * ROWS);
    let selection = NSRange::new(
        (ROWS / 2) * units + "Café ".encode_utf16().count(),
        "👩🏽‍💻".encode_utf16().count(),
    );
    text.scrollRangeToVisible(selection);
    text.setSelectedRange(selection);
    content.displayIfNeeded();
    let start = view.visibleRect().origin.y;
    assert!(start > 0.);
    for i in 1..=32 {
        append();
        assert_eq!(text.selectedRange(), selection);
        assert_eq!(text.string().length(), units * (ROWS + i));
        assert!((view.visibleRect().origin.y - start).abs() < 1.);
    }
    let scroll = view.enclosingScrollView().expect("document scroll");
    let bar = super::scrollbars::track(&scroll, "peel-scroll-y");
    assert!(!bar.isHidden());
    let size = scroll.frame().size;
    let widths = [size.width - 15., size.width];
    let resize = |width| {
        scroll.setFrameSize(objc2_foundation::NSSize::new(width, size.height));
        content.displayIfNeeded();
    };
    let offset = || {
        // SAFETY: Both objects belong to the live, attached text view.
        let (layout, container) = unsafe {
            (
                view.layoutManager().expect("layout"),
                view.textContainer().expect("text container"),
            )
        };
        let glyph = layout.glyphIndexForCharacterAtIndex(selection.location);
        view.textContainerOrigin().y
            + layout
                .boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container)
                .origin
                .y
            - view.visibleRect().origin.y
    };
    let initial = offset();
    for width in widths {
        resize(width);
        assert_eq!(text.selectedRange(), selection);
        assert!(
            (offset() - initial).abs() < 2.,
            "reading position {initial} -> {}",
            offset()
        );
    }
    let end = NSRange::new(text.string().length(), 0);
    text.setSelectedRange(end);
    text.scrollRangeToVisible(end);
    append();
    assert_eq!(text.string().length(), units * (ROWS + 33));
    let visible = view.visibleRect();
    let remaining = view.bounds().size.height - visible.origin.y - visible.size.height;
    assert!(remaining.abs() < 1., "distance to end {remaining}");
    for width in widths {
        resize(width);
        let visible = view.visibleRect();
        let remaining = view.bounds().size.height - visible.origin.y - visible.size.height;
        assert!(
            remaining.abs() < 1.,
            "tail after scroller change {remaining}"
        );
    }
    super::mac::press(&window, "earlier");
    content.displayIfNeeded();
    assert!(text.string().to_string().starts_with("Earlier question"));
    assert!(
        view.visibleRect().origin.y < 1.,
        "top after prepend {:?}",
        view.visibleRect()
    );
    for width in widths {
        resize(width);
        assert!(
            view.visibleRect().origin.y < 1.,
            "top after scroller width change {:?}",
            view.visibleRect()
        );
    }
    println!(
        "AppKit preserved selection and scroll position and followed the tail over {ROWS} rows"
    );
}

pub(crate) fn run() -> std::io::Result<()> {
    if super::mac::background() {
        peel::assume_key_window(true);
    }
    let mut transcript = Transcript(TextBuffer::default(), false);
    for _ in 0..ROWS {
        transcript.append();
    }
    dispatch2::DispatchQueue::main().exec_async(|| {
        std::process::exit(i32::from(std::panic::catch_unwind(check).is_err()));
    });
    peel::run("Peel checks", 800, 600, transcript)
}
