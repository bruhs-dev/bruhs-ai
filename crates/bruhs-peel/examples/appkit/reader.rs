#[path = "reader_choice.rs"]
pub(super) mod choice;
use super::mac::{control, test_window};
use bruhs_models::logic::transcript::ToolCall;
use bruhs_peel::chat::{desktop, Event, Turn};
use objc2::sel;
use objc2_app_kit::{NSText, NSTextInputClient, NSTextView};
use objc2_foundation::{NSPoint, NSRange, NSSize, NSString};
use std::task::{Context, Poll, Waker};

#[path = "layout_cost.rs"]
mod cost;
#[path = "../support/long_reply.rs"]
mod fixture;
#[cfg(feature = "test-support")]
#[path = "reader_wrap.rs"]
pub mod wrap;
use fixture::{source, CODE, OUTPUT, TOKEN};

thread_local! {
    static PROVIDER: std::cell::RefCell<(Option<Event>, Option<Waker>)> = const { std::cell::RefCell::new((None, None)) };
}

struct Reply;
impl Turn for Reply {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Event> {
        PROVIDER.with_borrow_mut(|(event, waker)| {
            *waker = Some(cx.waker().clone());
            event.take().map_or(Poll::Pending, Poll::Ready)
        })
    }
}

fn send(event: Event) {
    let wake = PROVIDER.with_borrow_mut(|(slot, wake)| {
        assert!(slot.replace(event).is_none());
        wake.take().expect("waiting for provider")
    });
    wake.wake();
}

#[derive(Clone, Copy, PartialEq)]
pub enum Scene {
    Standard,
    Inline,
    Edit,
}

#[derive(Clone, Copy)]
struct Trace {
    scene: Scene,
    follow: bool,
    count: usize,
    sample: usize,
    samples: usize,
}

fn check_attributes(view: &NSTextView, value: &str) {
    use objc2_app_kit::{
        NSBackgroundColorAttributeName, NSFont, NSFontAttributeName, NSUnderlineStyleAttributeName,
    };
    // SAFETY: The native view owns the storage. Offsets are UTF-16 positions
    // in its current string, and no effective-range output is requested.
    unsafe {
        let storage = view.textStorage().expect("live reply storage");
        let attribute = |text: &str, name: &NSString| {
            let offset = value[..value.find(text).expect("fixture run")]
                .encode_utf16()
                .count();
            storage.attribute_atIndex_effectiveRange(name, offset, std::ptr::null_mut())
        };
        let face = |text| {
            attribute(text, NSFontAttributeName)
                .expect("font")
                .downcast::<NSFont>()
                .expect("font type")
                .fontName()
                .to_string()
        };
        let body = face("Paragraph 0");
        assert_eq!(body, "MonaspaceNeon-Regular");
        assert_eq!(face("bold words"), "MonaspaceNeon-SemiBold");
        assert_eq!(face(CODE), "MonaspaceNeon-Regular");
        assert_eq!(face(TOKEN), body);
        assert!(attribute(CODE, &NSString::from_str("PeelDecoration")).is_some());
        assert!(attribute("Paragraph 0", &NSString::from_str("PeelDecoration")).is_none());
        assert!(attribute(TOKEN, NSBackgroundColorAttributeName).is_none());
        assert!(attribute("link and enough", NSUnderlineStyleAttributeName).is_some());
        assert!(attribute("and enough", NSUnderlineStyleAttributeName).is_none());
        assert!(
            face("🍊").contains("Emoji"),
            "emoji fallback: {}",
            face("🍊")
        );
    }
}

fn check_edit_links(view: &NSTextView, value: &str) {
    use objc2_app_kit::NSLinkAttributeName;
    for needle in ["Open diff", "demo.rs"] {
        let start = value[..value.rfind(needle).expect("file action")]
            .encode_utf16()
            .count();
        // SAFETY: Both endpoints refer to ASCII action text in this UTF-16 storage.
        unsafe {
            let storage = view.textStorage().expect("reply storage");
            for at in [start, start + needle.len() - 1] {
                assert!(
                    storage
                        .attribute_atIndex_effectiveRange(
                            NSLinkAttributeName,
                            at,
                            std::ptr::null_mut()
                        )
                        .is_some(),
                    "missing link on {needle}"
                );
            }
        }
    }
}

fn check_copy(window: &objc2_app_kit::NSWindow, view: &NSTextView, index: usize, y: f64) {
    use objc2_app_kit::{NSAccessibility, NSButton, NSPasteboard, NSPasteboardTypeString};
    let button = control(window, "copy-snippet-0")
        .downcast::<NSButton>()
        .expect("native copy button");
    assert!(button.isDescendantOf(view));
    let frame = button.frame();
    let wrap = control(window, "wrap-snippet-0").frame();
    assert!(frame.size.width >= 68. && frame.size.height >= 24.);
    assert!(wrap.size.width >= 62. && wrap.origin.x + wrap.size.width <= frame.origin.x);
    assert!(
        frame.origin.y <= y
            && frame.origin.y + frame.size.height >= y + 10.
            && frame.origin.y >= view.visibleRect().origin.y,
        "copy control left its code at step {index} expected {y}, got {frame:?}"
    );
    if index == 1 {
        assert_eq!(
            button
                .accessibilityLabel()
                .expect("accessible snippet action")
                .to_string(),
            "Copy Rust code"
        );
    }
    let capture = |state: &str| {
        if let Some(folder) = std::env::var_os("PEEL_REPLY_CAPTURE") {
            super::mac::save_window(
                window,
                &std::path::PathBuf::from(folder).join(format!("copy-{index}-{state}.png")),
            );
        }
    };
    capture("ready");
    let board = NSPasteboard::pasteboardWithUniqueName();
    let original = view.selectedRange();
    if index == 5 {
        view.setSelectedRange(NSRange::new(original.location, 3));
    }
    let before = view.selectedRange();
    let origin = view.visibleRect().origin;
    // SAFETY: This example enables Peel test support. Its document button accepts a private
    // pasteboard, the standard click sender may be nil and AppKit supplies the string type.
    unsafe {
        let _: () = objc2::msg_send![&button, peelUseTestBoard: &*board];
        button.performClick(None);
        assert_eq!(
            board
                .stringForType(NSPasteboardTypeString)
                .expect("copied code on the private pasteboard")
                .to_string(),
            CODE
        );
    }
    board.clearContents();
    assert_eq!(
        button
            .accessibilityLabel()
            .expect("accessible snippet action")
            .to_string(),
        "Copied Rust code"
    );
    assert_eq!(view.selectedRange(), before);
    assert_eq!(view.visibleRect().origin, origin);
    assert!(window.firstResponder().as_deref() == Some(view));
    capture("copied");
    if index == 5 {
        view.setSelectedRange(original);
    }
}

fn step(index: usize, trace: Trace) {
    let Trace {
        scene,
        follow,
        count,
        sample,
        samples,
    } = trace;
    let edit = scene == Scene::Edit;
    let window = test_window();
    if index == 0 {
        let editor = control(&window, "draft")
            .downcast::<NSTextView>()
            .expect("text control");
        // SAFETY: The empty editor and standard text selector belong to this window.
        unsafe {
            editor.insertText_replacementRange(&NSString::from_str("Explain"), NSRange::new(0, 0));
            NSTextInputClient::doCommandBySelector(&*editor, sel!(insertNewline:));
        }
        let initial = source(count);
        if samples > 0 {
            let view = control(&window, "reply")
                .downcast::<NSTextView>()
                .expect("reply before first token");
            cost::install(&view);
            cost::start();
        }
        send(Event::Text(initial));
    } else {
        let view = control(&window, "reply")
            .downcast::<NSTextView>()
            .expect("text control");
        let text: &NSText = &view;
        let content = window.contentView().expect("window content");
        content.displayIfNeeded();
        cost::finish(index, count, sample, follow);
        let value = text.string().to_string();
        let start = value[..value.find(CODE).expect("code in transcript")]
            .encode_utf16()
            .count();
        let range = NSRange::new(start, CODE.encode_utf16().count());
        let line_y = || {
            // SAFETY: The attached view owns both text system objects.
            let (layout, container) = unsafe {
                (
                    view.layoutManager().expect("document layout"),
                    view.textContainer().expect("document container"),
                )
            };
            let glyph = layout.glyphIndexForCharacterAtIndex(start);
            view.textContainerOrigin().y
                + layout
                    .boundingRectForGlyphRange_inTextContainer(NSRange::new(glyph, 1), &container)
                    .origin
                    .y
        };
        if scene == Scene::Inline {
            let card = super::mac::find_control(&window, "detail-environment");
            assert_eq!(card.is_some(), index <= 4, "inline card at step {index}");
        }
        if index == 1 {
            assert!(window.makeFirstResponder(Some(&view)));
            if !follow {
                text.setSelectedRange(range);
                text.scrollRangeToVisible(range);
                let y = line_y();
                assert!(y > 60.);
                view.scrollPoint(NSPoint::new(0., y - 60.));
            }
            content.displayIfNeeded();
        }
        assert!(
            window.firstResponder().as_deref() == Some(&*view),
            "focus at {index}"
        );
        if samples == 0 && !follow && scene == Scene::Standard && matches!(index, 1 | 5 | 7) {
            check_copy(&window, &view, index, line_y());
        }
        let visible = view.visibleRect();
        if follow {
            let gap = view.bounds().size.height - visible.origin.y - visible.size.height;
            assert!(gap.abs() < 1., "tail gap {gap} at step {index}");
        } else {
            assert_eq!(text.selectedRange(), range, "selected code at step {index}");
            let offset = line_y() - visible.origin.y;
            assert!(
                (offset - 60.).abs() < 2.,
                "reading offset {offset} at step {index}"
            );
        }
        if index < if edit { 8 } else { 7 } {
            let status = control(&window, "working-status");
            assert!(
                status.isDescendantOf(&view),
                "working status pinned outside the document"
            );
            let frame = status.convertRect_toView(status.bounds(), Some(&view));
            let bottom = visible.origin.y + visible.size.height;
            if follow {
                assert!(
                    frame.origin.y >= visible.origin.y
                        && frame.origin.y + frame.size.height <= bottom + 1.,
                    "working status clipped {frame:?} at {index} in {visible:?}"
                );
            } else {
                assert!(
                    frame.origin.y >= bottom,
                    "working status {frame:?} visible while reading history at {index}, viewport {visible:?}, bounds {:?}",view.bounds()
                );
            }
        } else {
            assert!(super::mac::find_control(&window, "working-status").is_none());
        }
        if index == 3 {
            let running = if edit {
                "Editing demo.rs"
            } else {
                "Running echo"
            };
            assert!(value.contains(running) && !value.contains("(interrupted)"));
            assert!(
                value.find(TOKEN).expect("streamed text") < value.find(running).expect("live tool")
            );
            assert!(!value.contains("Open diff"));
        }
        if index >= 4 {
            let done = if edit { "Edited demo.rs" } else { "Ran echo" };
            assert!(value.contains(done));
        }
        let body = if edit && index >= 4 {
            let (body, card) = value
                .split_once("\n\n  ⌄  1 changed file")
                .expect("edit summary");
            assert!(card.contains("Open diff") && card.contains("demo.rs"));
            body
        } else {
            value.as_str()
        };
        if edit && index == 4 {
            send(Event::Text(" after edit".into()));
            schedule(index + 1, trace);
            return;
        }
        let phase = if edit && index > 4 { index - 1 } else { index };
        if index < 7 && samples > 0 {
            cost::start();
        }
        match phase {
            1 => send(Event::Text(TOKEN.into())),
            2 => send(Event::Tool(ToolCall {
                id: "local".into(),
                tool: if edit { "Edit" } else { "Bash" }.into(),
                input: if edit {
                    serde_json::json!({"file_path":"demo.rs","old_string":"old","new_string":"new"})
                } else {
                    serde_json::json!({"command":"echo fixture"})
                },
                output: None,
                is_error: false,
                text_offset: None,
            })),
            3 => send(Event::Output {
                id: "local".into(),
                text: OUTPUT.into(),
                error: false,
            }),
            4 => window.setContentSize(NSSize::new(920., 650.)),
            5 => send(Event::Result {
                answer: String::new(),
                duration_ms: 100,
                usage: None,
            }),
            6 => send(Event::Done),
            7 => {
                super::mac::check_send(&window, false);
                let plain = source(count)
                    .replace("**", "")
                    .replace("[link](https://example.invalid/)", "link")
                    .replace("```rust\n", "")
                    .replace("\n```", "");
                let tail = if edit { " after edit" } else { "" };
                let (answer, meta) = value
                    .rsplit_once("\nCite in composer  Copy")
                    .expect("completed reply actions");
                assert!(!meta.contains(TOKEN));
                let answer = if edit { body } else { answer };
                assert!(answer.ends_with(&(plain + TOKEN + tail)), "final Markdown");
                check_attributes(&view, &value);
                if edit {
                    check_edit_links(&view, &value);
                }
                if samples == 0 && count >= 100 && follow {
                    assert!(super::mac::find_control(&window, "copy-snippet-0").is_none());
                }
                super::mac::press_text(&window, "reply", " activity");
                let expanded = text.string().to_string();
                if edit {
                    assert!(expanded.contains("demo.rs\n\n--- old\nold\n\n+++ new\nnew"));
                    check_edit_links(&view, &expanded);
                } else {
                    assert!(expanded.contains(OUTPUT));
                }
                if sample < samples {
                    window.setContentSize(NSSize::new(1280., 740.));
                    super::mac::press(&window, "new");
                    schedule(
                        0,
                        Trace {
                            sample: sample + 1,
                            ..trace
                        },
                    );
                    return;
                }
                println!("AppKit live Markdown, selection, position, focus, tool and completion passed (follow={follow})");
                std::process::exit(0);
            }
            _ => unreachable!(),
        }
    }
    schedule(index + 1, trace);
}

fn schedule(index: usize, trace: Trace) {
    let check = move || {
        if std::panic::catch_unwind(|| step(index, trace)).is_err() {
            std::process::exit(1);
        }
    };
    if index == 0 && std::env::var_os("PEEL_REPLY_CAPTURE").is_some() {
        super::mac::schedule_driver(true, check);
    } else {
        dispatch2::DispatchQueue::main().exec_async(check);
    }
}

pub fn run(follow: bool, scene: Scene) -> std::io::Result<()> {
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
    let setting = |key, fallback| {
        std::env::var(key).map_or(fallback, |s| s.parse::<usize>().expect("numeric setting"))
    };
    schedule(
        0,
        Trace {
            scene,
            count: setting("BRUHS_REPLY_PARAGRAPHS", 100),
            sample: 0,
            samples: if scene == Scene::Standard {
                setting("BRUHS_REPLY_SAMPLES", 0)
            } else {
                0
            },
            follow,
        },
    );
    if scene == Scene::Edit {
        let root = bruhs_os::temp::tempdir()?;
        let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false));
        let model = desktop_with_files(
            None,
            Some(root.path()),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            super::chat::with_tools(services),
            |_| Box::new(Reply),
        )?;
        return peel::run("Peel checks", 1280, 740, model);
    }
    let model = desktop("Fixture".into(), "codex/fixture".into(), |_| {
        Box::new(Reply)
    });
    let width = if scene == Scene::Inline { 1720 } else { 1280 };
    peel::run("Peel checks", width, 740, model)
}
