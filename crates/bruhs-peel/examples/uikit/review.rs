use super::*;
use bruhs_models::mobile::{MobileScope, MobileTextPage};
use bruhs_peel::companion::pages::{Data, Drafts, Request, TextSource};

const DRAFT: &str = "Keep the garden notes.";
const SELECT: &str = "Café 京都 🍊";
const FIRST:&str="diff --git a/trees.txt b/trees.txt\n--- a/trees.txt\n+++ b/trees.txt\n@@ -1 +1,2 @@\n-apple\n+cherry\n+plum\n";
const SECOND: &str = "@@ -15 +16,2 @@\n-orange\n+pear\n+peach\n";
const CURRENT: &str = "@@ -1 +1 @@\n-lemon\n+lime\n";
static READ: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static STEP:Cell<u8>=const{Cell::new(0)};
    static RETURNED:Cell<Option<Instant>>=const{Cell::new(None)};
    static POSITION:Cell<Option<f64>>=const{Cell::new(None)};
    static START:Cell<Option<Instant>>=const{Cell::new(None)};
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|arg| arg == "--review-return")
}

pub(super) fn catalog() -> Catalog {
    let mut thread = crate::catalog::threads().remove(3);
    thread.needs_answer = false;
    let mut conn = read_only();
    conn.device
        .scopes
        .extend([MobileScope::Diff, MobileScope::Prompt]);
    conn.submit = Some(Arc::new(|_| panic!("read-only fixture")));
    conn.drafts = Some(Drafts {
        values: [(thread.id.clone(), DRAFT.into())].into(),
        save: Arc::new(|_, _| panic!("unexpected draft write")),
    });
    conn.read = Arc::new(move |request| {
        if matches!(request, Request::CheckPreview) {
            return Ok(Data::PreviewAllowed);
        }
        let Request::Text {
            source: TextSource::Diff,
            thread,
            offset,
            revision,
        } = request
        else {
            panic!("unexpected request")
        };
        assert_eq!(thread, "phone-3");
        let n = READ.fetch_add(1, Ordering::SeqCst);
        let (expected, rev, text, next_offset) = match n {
            0 | 2 => (0, "a", FIRST, Some(FIRST.len())),
            1 => (FIRST.len(), "a", SECOND, None),
            3 => (FIRST.len(), "b", "STALE", None),
            4..=6 => (0, "b", CURRENT, None),
            _ => panic!("unexpected diff read"),
        };
        assert_eq!(offset, expected);
        assert_eq!(revision.as_deref(), (1..=3).contains(&n).then_some("a"));
        Ok(Data::Text(MobileTextPage {
            offset,
            revision: rev.into(),
            text: text.into(),
            next_offset,
            source_truncated: n == 1,
        }))
    });
    let mut catalog = Catalog::new(
        vec![thread.clone()],
        Default::default(),
        move |id, before| {
            assert_eq!(id, thread.id);
            assert!(before.is_none());
            let mut page = crate::catalog::history(thread.clone());
            let message = &mut page.messages[1];
            let mut body = String::from("Review the garden paths.");
            for i in 1..=96 {
                let step = if i == 32 {
                    SELECT
                } else {
                    "Walk from the river to the garden."
                };
                body.push_str(&format!("\n\nStop {i} · {step}"));
            }
            message.text = body;
            message.full_bytes = message.text.len();
            message.duration_ms = None;
            let tail = &mut page.messages[2];
            tail.text = "The last gate.".into();
            tail.full_bytes = tail.text.len();
            tail.streaming = true;
            Ok(page)
        },
    )
    .with_connection(conn);
    catalog.set_thread_watch(Arc::new(|page| {
        PROBE.with_borrow_mut(|p| p.page = Some((*page).clone()));
        Box::new(Stream)
    }));
    catalog
}

fn open(root: &UIView, key: &str, next: u8) {
    STEP.set(next);
    START.set(Some(Instant::now()));
    let button = control(root, key)
        .expect("action")
        .downcast::<UIButton>()
        .expect("button");
    assert!(
        button.isEnabled() && button.isAccessibilityElement(root.mtm()),
        "{key}"
    );
    if let Some(parent) = button.superview() {
        if let Some(pane) = parent.downcast_ref::<UIScrollView>() {
            pane.scrollRectToVisible_animated(button.frame(), false);
        }
    }
    if matches!(key, "previous" | "next" | "reload") {
        let frame = button.bounds().size;
        assert!(frame.width >= 270. && frame.height >= 44.);
        let caption = button.titleLabel().expect("page action");
        let face = caption.font().expect("button font");
        // SAFETY: UIKit owns the font and this callback runs on the main thread.
        let size = unsafe { face.pointSize() };
        println!(
            "REVIEW_BUTTON {key} font={size} width={} height={}",
            frame.width, frame.height
        );
        assert!(
            size >= if peel::ios_text_scale() >= 2. {
                27.
            } else {
                14.
            }
        );
    }
    let center = button.center();
    let hit = button
        .superview()
        .expect("mounted button")
        .convertPoint_toView(center, Some(root));
    assert_eq!(
        root.hitTest_withEvent(hit, None).as_deref(),
        Some(button.as_ref()),
        "unreachable {key}"
    );
    press(root, key);
}

fn elapsed(stage: &str) {
    if let Some(start) = START.take() {
        println!(
            "REVIEW_MARKER {stage} elapsed_us={}",
            start.elapsed().as_micros()
        );
    }
}

pub(super) fn hold_at(stage: &str) -> bool {
    thread_local! {static SHOWN:Cell<bool>=const{Cell::new(false)};}
    if !std::env::args().any(|a| a == "--capture-review") {
        return false;
    }
    if !SHOWN.replace(true) {
        println!("REVIEW_READY {stage}");
    }
    let marker = std::env::temp_dir().join(format!("review-{}-{stage}", std::process::id()));
    if marker.exists() {
        SHOWN.set(false);
        return false;
    }
    true
}

fn spoken(root: &UIView, key: &str) -> String {
    control(root, key)
        .expect("named control")
        .accessibilityLabel(root.mtm())
        .expect("accessible label")
        .to_string()
}

pub(super) fn verify_notice(root: &UIView, key: &str, expected: &str) -> f64 {
    let label = control(root, key)
        .expect("notice")
        .downcast::<UILabel>()
        .expect("label");
    assert_eq!(spoken(root, key), expected);
    let size = label.bounds().size;
    let mut limit = size;
    limit.height = 10000.;
    let needed = label.sizeThatFits(limit);
    assert!(
        needed.height <= size.height + 1.,
        "{key} clipped, needs {needed:?} in {size:?}"
    );
    let face = label.font().expect("notice font");
    // SAFETY: The label retains the font on the UIKit thread.
    let font = unsafe { face.pointSize() };
    let minimum = if peel::ios_text_scale() >= 2. {
        25.
    } else {
        13.
    };
    assert!(font >= minimum, "{key} notice too small at {font} pt");
    font
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    let stage = STEP.get();
    if matches!(stage, 0 | 14) {
        let list = control(root, "results")?
            .downcast::<UITableView>()
            .expect("directory");
        STEP.set(stage + 1);
        select_first(&list);
        return None;
    }
    if matches!(stage, 2..=6 | 9 | 11) {
        if control(root, "diff-loading").is_some() {
            return None;
        }
        let patch = control(root, "diff")?
            .downcast::<UITextView>()
            .expect("diff");
        let text = patch.text().to_string();
        assert!(!text.contains("STALE"));
        patch.layoutIfNeeded();
        let actual = patch.bounds().size.height;
        let needed = patch.contentSize().height;
        assert!(
            actual + 1. >= needed,
            "incomplete short patch {actual} needs {needed}"
        );
        assert_eq!(spoken(root, "back"), "Back");
        assert_eq!(spoken(root, "copy-diff"), "Copy diff page");
        match stage {
            2 | 4 => {
                assert!(text.contains("cherry"));
                assert!(control(root, "previous").is_none());
                assert_eq!(spoken(root, "next"), "Next page");
                assert_eq!(spoken(root, "diff-added"), "2 added");
                assert_eq!(spoken(root, "diff-removed"), "1 removed");
                if stage == 2 {
                    elapsed("first");
                    if hold_at("first") {
                        return None;
                    }
                }
                open(root, "next", stage + 1);
            }
            3 => {
                assert!(text.contains("peach"));
                assert!(control(root, "next").is_none());
                assert_eq!(spoken(root, "previous"), "Previous page");
                verify_notice(root, "truncated", "Open on your computer to see the rest.");
                elapsed("second");
                if hold_at("second") {
                    return None;
                }
                open(root, "previous", 4);
            }
            5 => {
                assert!(text.contains("cherry"));
                control(root, "diff-error")?;
                verify_notice(
                    root,
                    "diff-error",
                    "Changes unavailable. Reload the current diff.",
                );
                assert_eq!(spoken(root, "reload"), "Reload");
                elapsed("rejected");
                if hold_at("rejected") {
                    return None;
                }
                open(root, "reload", 6);
            }
            _ => {
                assert!(text.contains("lime"));
                assert!(control(root, "next").is_none());
                assert!(control(root, "previous").is_none());
                assert!(control(root, "diff-error").is_none());
                elapsed("current");
                open(root, "back", stage + 1);
            }
        }
        return None;
    }
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("history");
    let draft = control(root, "message")?
        .downcast::<UITextView>()
        .expect("draft");
    assert_eq!(draft.text().to_string(), DRAFT);
    let text = history.text().to_string();
    let range = NSRange::new(
        text[..text.find(SELECT)?].encode_utf16().count(),
        SELECT.encode_utf16().count(),
    );
    let bottom = || history.contentSize().height - history.bounds().size.height;
    let screen_y = || {
        let at = history
            .positionFromPosition_offset(
                &history.beginningOfDocument(),
                isize::try_from(range.location).expect("fixture offset"),
            )
            .expect("marker");
        history.caretRectForPosition(&at).origin.y - history.contentOffset().y
    };
    match stage {
        1 => {
            if POSITION.get().is_none() {
                select_range(&history, range);
                history.layoutIfNeeded();
                if (screen_y() - 60.).abs() > 2. {
                    return None;
                }
                POSITION.set(Some(screen_y()));
                println!(
                    "REVIEW_SELECTED y={} offset={}",
                    screen_y(),
                    history.contentOffset().y
                );
            }
            assert_eq!(selected(&history), range);
            if hold_at("before") {
                return None;
            }
            assert!(
                (screen_y() - 60.).abs() <= 2.,
                "selection not in reading position"
            );
            open(root, "view-diff", 2);
        }
        7 => {
            elapsed("return");
            let expected = POSITION.get()?;
            let actual = screen_y();
            if hold_at("returned") {
                return None;
            }
            println!(
                "REVIEW_RETURN expected={expected} actual={actual} offset={} bottom={} selection={:?}",
                history.contentOffset().y,bottom(),
                history.selectedTextRange().map(|_| selected(&history))
            );
            assert!(
                (actual - expected).abs() <= 2.,
                "diff return lost the reading position"
            );
            assert_eq!(
                selected(&history),
                range,
                "diff return lost the selected reply"
            );
            history.setSelectedTextRange(None);
            STEP.set(8);
        }
        8 => {
            assert!(history.selectedTextRange().is_none_or(|s| s.isEmpty()));
            let before = screen_y();
            assert!(
                (before - POSITION.get()?).abs() <= 2.,
                "clearing selection shifted the viewport to {before}"
            );
            println!("REVIEW_UNSELECTED before={before}");
            open(root, "view-diff", 9);
        }
        10 => {
            let actual = screen_y();
            assert!(
                (actual - POSITION.get()?).abs() <= 2.,
                "missing unselected anchor at {actual}"
            );
            assert!(history.selectedTextRange().is_none_or(|s| s.isEmpty()));
            let Some(returned) = RETURNED.get() else {
                println!("REVIEW_UNSELECTED initial={actual}");
                RETURNED.set(Some(Instant::now()));
                return None;
            };
            if returned.elapsed() < Duration::from_millis(150)
                || std::env::args().any(|a| a == "--capture-remount") && hold_at("unselected")
            {
                return None;
            }
            println!("REVIEW_UNSELECTED returned={actual}");
            let mut offset = history.contentOffset();
            offset.y = bottom();
            history.setContentOffset(offset);
            open(root, "view-diff", 11);
        }
        12 => {
            let waker = WAITER.take()?;
            let distance = history.contentOffset().y - bottom();
            println!("REVIEW_TAIL returned={distance}");
            assert!(distance.abs() <= 2.);
            let mut page = PROBE.with_borrow(|p| p.page.clone())?;
            let reply = &mut page.messages[2];
            reply.text.push_str("\n\nFinished the walk.");
            reply.full_bytes = reply.text.len();
            FRAME.set(Some(page));
            STEP.set(13);
            waker.wake();
        }
        13 => {
            if !text.contains("Finished the walk.") {
                return None;
            }
            if std::env::args().any(|a| a == "--capture-remount") && hold_at("tail") {
                return None;
            }
            let distance = history.contentOffset().y - bottom();
            println!("REVIEW_TAIL live={distance}");
            assert!(distance.abs() <= 2., "return lost follow mode");
            assert_eq!(READ.load(Ordering::SeqCst), 7);
            select_range(&history, range);
            assert_eq!(selected(&history), range);
            open(root, "back", 14);
        }
        15 => {
            assert!(history.selectedTextRange().is_none_or(|s| s.isEmpty()));
            assert!(
                (history.contentOffset().y - bottom()).abs() <= 2.,
                "reopened conversation inherited an old anchor"
            );
            println!("REVIEW_RESULT revision_rejected=true reads=7 selection=true draft=true follow=true");
            return Some("paired-review-return");
        }
        _ => unreachable!(),
    }
    None
}
