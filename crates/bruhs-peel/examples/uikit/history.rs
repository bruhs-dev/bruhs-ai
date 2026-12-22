use super::*;
use bruhs_models::mobile::MobileScope;
use bruhs_peel::companion::{media::Device, pages::Drafts};
use objc2_foundation::NSString;

#[path = "history_reading.rs"]
mod reading;

const USER: &str = "Share the café guide for 東京 🍊";
const CODE: &str = "let city = \"京都\";\n";
const PREVIOUS: &str = "let city = \"東京\";\n";
const DRAFT: &str = "First café 🍊";
const FILE: &str = "places.txt\nKyoto";
const SPOKEN: &str = "駅";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Directory,
    Before,
    After,
    File,
    Listen,
    Media,
    Reopen,
    Bottom,
    Retained,
}

thread_local! {
    static STAGE: Cell<Stage> = const {Cell::new(Stage::Directory)};
    static SINCE: Cell<Option<Instant>> = const {Cell::new(None)};
    static Y: Cell<f64> = const {Cell::new(0.)};
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|v| v == "--history")
}

fn advance(stage: Stage) {
    STAGE.set(stage);
    SINCE.set(None);
}

pub(super) fn catalog() -> Catalog {
    let mut conn = read_only();
    conn.device.scopes.insert(MobileScope::Prompt);
    conn.drafts = Some(Drafts {
        values: Default::default(),
        save: Arc::new(|_, _| Ok(())),
    });
    conn.submit = Some(Arc::new(|_| panic!("history probe never submits")));
    conn.device_inputs = Some(Device {
        document: || Box::pin(async { Ok(Some(FILE.into())) }),
        permission: || Box::pin(async { Ok(()) }),
        record: || Ok(Box::new(|| Box::pin(async { Ok(SPOKEN.into()) }))),
    });
    let mut thread = crate::catalog::threads().remove(3);
    thread.needs_answer = false;
    let mut catalog = Catalog::new(
        vec![thread.clone()],
        Default::default(),
        move |id, before| {
            assert_eq!(id, thread.id);
            let mut page = crate::catalog::history(thread.clone());
            let (first, code) = if let Some(index) = before {
                assert_eq!(index, 3);
                if reading::enabled() {
                    reading::earlier()?;
                }
                (0, PREVIOUS)
            } else {
                page.next_before = Some(3);
                (3, CODE)
            };
            let reply = format!("Here’s a route for the weekend.\n\n```rust\n{code}\n```");
            let mut notes = String::new();
            for i in 1..=55 {
                notes.push_str(&format!("{i}. Walk from the river to the gardens.\n"));
            }
            for (i, (message, text)) in page
                .messages
                .iter_mut()
                .zip([USER, &reply, &notes])
                .enumerate()
            {
                message.index = first + i;
                message.reference = format!("row-{}", message.index);
                message.text = text.into();
                message.full_bytes = text.len();
                message.duration_ms = None;
            }
            Ok(page)
        },
    )
    .with_connection(conn);
    if reading::enabled() {
        reading::watch(&mut catalog);
    }
    catalog
}

pub(super) fn copy(view: &UITextView, key: &str, expected: &str) {
    let button = control(view, key)
        .expect("snippet")
        .downcast::<UIButton>()
        .expect("button");
    let label = || {
        button
            .accessibilityLabel(MainThreadMarker::new().expect("UIKit"))
            .expect("action label")
            .to_string()
    };
    assert_eq!(
        label(),
        "Copy Rust code",
        "copy feedback followed a different snippet"
    );
    let text = view.text().to_string();
    let at = text[..text.find(expected.trim_end()).expect("snippet text")]
        .encode_utf16()
        .count();
    let pos = view
        .positionFromPosition_offset(
            &view.beginningOfDocument(),
            isize::try_from(at).expect("source position"),
        )
        .expect("code start");
    let frame = button.frame();
    let code_y = view.caretRectForPosition(&pos).origin.y;
    let gap = code_y - frame.origin.y - frame.size.height;
    println!("HISTORY_COPY {key} gap={gap}");
    assert!(
        gap.abs() <= 1.,
        "code header overlaps the transcript by {gap} points"
    );
    let board = UIPasteboard::pasteboardWithUniqueName();
    let before = view.selectedTextRange().map(|_| selected(view));
    let offset = view.contentOffset();
    // SAFETY: This synthetic button accepts a private test pasteboard on the UIKit main thread.
    unsafe {
        let _: () = objc2::msg_send![&button,peelUseTestBoard:&*board];
        button.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
        let text = board.string().expect("copied code").to_string();
        UIPasteboard::removePasteboardWithName(&board.name());
        assert_eq!(text, expected);
    }
    assert_eq!(label(), "Copied Rust code");
    assert_eq!(view.selectedTextRange().map(|_| selected(view)), before);
    assert_eq!(view.contentOffset(), offset);
}

pub(super) fn select(view: &UITextView, at: usize, length: usize) {
    let start = view
        .positionFromPosition_offset(
            &view.beginningOfDocument(),
            isize::try_from(at).expect("fixture offset"),
        )
        .expect("selection start");
    let end = view
        .positionFromPosition_offset(&start, isize::try_from(length).expect("fixture length"))
        .expect("selection end");
    let range = view
        .textRangeFromPosition_toPosition(&start, &end)
        .expect("range");
    view.setSelectedTextRange(Some(&range));
}

fn screen_y(view: &UITextView) -> f64 {
    let start = view.selectedTextRange().expect("selection").start();
    view.caretRectForPosition(&start).origin.y - view.contentOffset().y
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    if reading::enabled() {
        return reading::check(root);
    }
    let stage = STAGE.get();
    if matches!(stage, Stage::Directory | Stage::Reopen) {
        let list = control(root, "results")?
            .downcast::<UITableView>()
            .expect("directory");
        advance(if stage == Stage::Directory {
            Stage::Before
        } else {
            Stage::Bottom
        });
        select_first(&list);
        return None;
    }
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("history");
    let editor = control(root, "message")?
        .downcast::<UITextView>()
        .expect("editor");
    let text = history.text().to_string();
    if matches!(stage, Stage::After | Stage::Retained) && !text.contains(PREVIOUS.trim_end()) {
        return None;
    }
    if SINCE.get().is_none() {
        if stage == Stage::Before {
            history.setContentOffset(Default::default());
        }
        println!("HISTORY_READY {stage:?}");
        SINCE.set(Some(Instant::now()));
        return None;
    }
    let capture = matches!(stage, Stage::Before | Stage::After | Stage::Media)
        && std::env::args().any(|s| s == "--capture-history");
    if SINCE.get()?.elapsed() < Duration::from_millis(if capture { 1800 } else { 180 }) {
        return None;
    }
    let units = USER.encode_utf16().count();
    match stage {
        Stage::Before => {
            let model = control(root, "thread-model")?
                .downcast::<UIButton>()
                .expect("model");
            model.layoutIfNeeded();
            let preferred = model.intrinsicContentSize().width;
            let actual = model.bounds().size.width;
            println!("MODEL_LABEL required={preferred} actual={actual}");
            assert!(
                actual >= preferred,
                "fallback provider mark clipped the model name"
            );
            assert!(text.starts_with(USER));
            select(&history, 0, units);
            history.setContentOffset(Default::default());
            Y.set(screen_y(&history));
            copy(&history, "copy-snippet-0", CODE);
            advance(Stage::After);
            press(&history, "earlier");
        }
        Stage::After => {
            let start = text[..text.rfind(USER).expect("retained user")]
                .encode_utf16()
                .count();
            println!(
                "HISTORY_SELECTION actual={:?} expected={start} y={} -> {}",
                selected(&history),
                Y.get(),
                screen_y(&history)
            );
            assert_eq!(
                selected(&history),
                NSRange::new(start, units),
                "pagination lost the selected reply"
            );
            assert!(
                (screen_y(&history) - Y.get()).abs() <= 2.,
                "pagination moved the reader"
            );
            copy(&history, "copy-snippet-0", PREVIOUS);
            copy(&history, "copy-snippet-1", CODE);
            assert!(editor.becomeFirstResponder());
            editor.insertText(&NSString::from_str(DRAFT));
            select(&editor, 0, 5);
            advance(Stage::File);
            press(root, "add-text");
        }
        Stage::File => {
            assert_eq!(editor.text().to_string(), format!("{DRAFT}\n\n{FILE}"));
            assert_eq!(
                selected(&editor),
                NSRange::new(editor.text().length(), 0),
                "file left a stale draft selection"
            );
            select(&editor, 0, 5);
            advance(Stage::Listen);
            press(root, "dictation");
        }
        Stage::Listen => {
            let send = control(root, "send")?.downcast::<UIButton>().expect("send");
            assert!(!send.isEnabled());
            advance(Stage::Media);
            press(root, "dictation");
        }
        Stage::Media => {
            assert_eq!(
                editor.text().to_string(),
                format!("{DRAFT}\n\n{FILE} {SPOKEN}")
            );
            assert_eq!(
                selected(&editor),
                NSRange::new(editor.text().length(), 0),
                "dictation left a stale draft selection"
            );
            advance(Stage::Reopen);
            press(root, "back");
        }
        Stage::Bottom => {
            assert!(control(&history, "earlier").is_some());
            let at = text[..text.rfind("gardens.").expect("last note")]
                .encode_utf16()
                .count();
            select(&history, at, 8);
            history.layoutIfNeeded();
            let mut offset = history.contentOffset();
            offset.y = history.contentSize().height - history.bounds().size.height;
            history.setContentOffset(offset);
            Y.set(screen_y(&history));
            assert!(
                (0.0..history.bounds().size.height).contains(&Y.get()),
                "selected last line not visible: {}",
                Y.get()
            );
            advance(Stage::Retained);
            press(&history, "earlier");
        }
        Stage::Retained => {
            let at = text[..text.rfind("gardens.").expect("last note")]
                .encode_utf16()
                .count();
            assert!(control(&history, "earlier").is_none());
            println!(
                "HISTORY_BOTTOM actual={:?} expected={at} y={} -> {}",
                selected(&history),
                Y.get(),
                screen_y(&history)
            );
            assert_eq!(
                selected(&history),
                NSRange::new(at, 8),
                "lost the selected last line"
            );
            assert!(
                (screen_y(&history) - Y.get()).abs() <= 2.,
                "pagination moved the selected last line"
            );
            return Some("paired-history");
        }
        Stage::Directory | Stage::Reopen => unreachable!(),
    }
    None
}
