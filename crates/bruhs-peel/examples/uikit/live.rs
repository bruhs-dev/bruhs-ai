use super::ios::{control, press, read_only, select_first, select_range, selected};
use bruhs_models::mobile::{MobileThreadSnapshot, MobileThreadState, MobileTurn};
use bruhs_peel::companion::{
    live::Feed,
    paired::{Catalog, Failure},
};
use objc2::{rc::Retained, sel, MainThreadOnly};
use objc2_foundation::{MainThreadMarker, NSObjectProtocol, NSRange};
use objc2_ui_kit::*;
use std::{
    cell::{Cell, RefCell},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

#[path = "arrivals.rs"]
pub(crate) mod arrivals;
#[path = "creation.rs"]
mod creation;
#[path = "details.rs"]
pub(crate) mod details;
#[path = "drafts.rs"]
mod drafts;
#[path = "history.rs"]
mod history;
#[path = "live_controls.rs"]
mod live_controls;
#[path = "message_options.rs"]
mod message_options;
#[path = "recovery.rs"]
mod recovery;
#[path = "rendering.rs"]
mod rendering;
#[path = "review.rs"]
pub(crate) mod review;
#[path = "sizing.rs"]
mod sizing;

const SELECTION: &str = "Café 👩🏽‍💻";
const PRELOADED: &str = "let start = \"東京\";";
const NEW_CODE: &str = "let end = \"京都\";";
const FRAMES: [&str; 3] = [
    "The preview is ready for a final review.",
    "```rust\nlet end = \"京都\";\n```",
    "All checks passed. The build is ready to share.",
];

static READS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static PROBE: RefCell<Probe> = RefCell::default();
    static WAITER: RefCell<Option<Waker>> = const { RefCell::new(None) };
    static FRAME: Cell<Option<MobileThreadSnapshot>> = const { Cell::new(None) };
    static CLOSED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn expect_revoked() -> bool {
    creation::expect_revoked()
}

pub(super) fn enabled() -> bool {
    details::enabled()
        || message_options::enabled()
        || std::env::args().any(|arg| {
            matches!(
                arg.as_str(),
                "--live"
                    | "--poll"
                    | "--recovery"
                    | "--offline-resume"
                    | "--sizing"
                    | "--creation"
                    | "--history"
                    | "--review-return"
                    | "--switch-drafts"
                    | "--rendering"
                    | "--grouped-directory"
            )
        })
}

pub(super) fn catalog() -> Catalog {
    if message_options::enabled() {
        return message_options::catalog();
    }
    if rendering::enabled() {
        return rendering::catalog();
    }
    if drafts::enabled() {
        return drafts::catalog();
    }
    if review::enabled() {
        return review::catalog();
    }
    if history::enabled() {
        return history::catalog();
    }
    if creation::enabled() || super::projects::paired() {
        return creation::catalog();
    }
    if sizing::enabled() {
        return sizing::catalog();
    }
    if recovery::enabled() {
        return recovery::catalog();
    }
    let mut thread = super::catalog::threads().remove(0);
    thread.last_turn = None;
    let mut connection = read_only();
    if details::enabled() {
        connection.device.expires_at_ms = bruhs_models::EpochMs::now().as_millis() + 86_399_000;
    }
    let mut catalog = Catalog::new(
        vec![thread.clone()],
        Default::default(),
        move |id, before| {
            assert_eq!(id, thread.id);
            assert_eq!(before, None);
            let read = READS.fetch_add(1, Ordering::SeqCst);
            if read > 0 && details::offline() {
                return Err(Failure::Unavailable);
            }
            let mut page = super::catalog::history(thread.clone());
            let previous = &mut page.messages[1];
            previous.text = format!("```rust\n{PRELOADED}\n```");
            previous.full_bytes = previous.text.len();
            let reply = page.messages.last_mut().expect("reply");
            reply.streaming = true;
            reply.duration_ms = None;
            reply.text = "Preview checks\n".into();
            for i in 1..=72 {
                let check = match i {
                    12 => SELECTION,
                    _ => [
                        "Sidebar alignment",
                        "Keyboard navigation",
                        "Search results",
                        "Project disclosure",
                        "Thread selection",
                    ][i % 5],
                };
                reply.text.push_str(&format!("\nRun {i} · {check} passed"));
            }
            reply.full_bytes = reply.text.len();
            live_controls::extend(&mut page);
            if arrivals::polling() {
                arrivals::poll(&mut page, read);
            }
            Ok(page)
        },
    )
    .with_connection(connection);
    catalog.set_pin_writer(Arc::new(|_, _| panic!("unexpected pin write")));
    if arrivals::polling() {
        return catalog;
    }
    catalog.set_thread_watch(Arc::new(|page| {
        PROBE.with_borrow_mut(|p| assert!(p.page.replace((*page).clone()).is_none()));
        Box::new(Stream)
    }));
    catalog
}

struct Stream;

impl Feed for Stream {
    fn poll_frame(&mut self, cx: &mut Context<'_>) -> Poll<Result<MobileThreadSnapshot, Failure>> {
        if let Some(page) = FRAME.take() {
            Poll::Ready(Ok(page))
        } else {
            WAITER.with_borrow_mut(|w| *w = Some(cx.waker().clone()));
            Poll::Pending
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        CLOSED.set(true);
    }
}

#[derive(Default)]
struct Probe {
    page: Option<MobileThreadSnapshot>,
    frame: usize,
    previous_action: Option<Retained<UIButton>>,
    controls: live_controls::Controls,
    sent: Option<Instant>,
    observed: Option<Instant>,
    selected: Option<(NSRange, f64)>,
    preview_y: f64,
    jumped: Option<Instant>,
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    if message_options::enabled() {
        return message_options::check(root);
    }
    if details::enabled() {
        return details::check(root);
    }
    if rendering::enabled() {
        return rendering::check(root);
    }
    if drafts::enabled() {
        return drafts::check(root);
    }
    if review::enabled() {
        return review::check(root);
    }
    if history::enabled() {
        return history::check(root);
    }
    if super::projects::paired() {
        return super::projects::check_paired(root);
    }
    if creation::enabled() {
        return creation::check(root);
    }
    if sizing::enabled() {
        return sizing::check(root);
    }
    if recovery::enabled() {
        return recovery::check(root);
    }
    if control(root, "directory").is_some() {
        if CLOSED.get() || (arrivals::polling() && PROBE.with_borrow(|p| p.frame == FRAMES.len())) {
            assert!(control(root, "history").is_none());
            return Some(arrivals::complete());
        }
        recovery::select_running(root)?;
        return None;
    }
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("transcript");
    PROBE.with_borrow_mut(|p| p.tick(root, &history));
    None
}

fn check_transcript_button(button: &UIView) {
    let mtm = button.mtm();
    assert!(button.isAccessibilityElement(mtm));
    // SAFETY: UIKit's button trait lives for the process.
    let role = unsafe { UIAccessibilityTraitButton };
    assert_ne!(button.accessibilityTraits(mtm) & role, 0);
    assert!(button
        .accessibilityLabel(mtm)
        .is_some_and(|name| name.length() > 0));
}

fn reply_action(history: &UITextView, expanded: bool) -> Retained<UIButton> {
    message_action(history, "Preview checks", expanded)
}

fn message_action(history: &UITextView, name: &str, expanded: bool) -> Retained<UIButton> {
    let mtm = history.mtm();
    let button = history
        .subviews()
        .to_vec()
        .into_iter()
        .find(|v| {
            v.accessibilityLabel(mtm)
                .is_some_and(|s| s.to_string().contains(name))
        })
        .expect("reply action")
        .downcast::<UIButton>()
        .expect("button");
    check_transcript_button(&button);
    if button.respondsToSelector(sel!(accessibilityExpandedStatus)) {
        assert_eq!(
            button.accessibilityExpandedStatus(mtm),
            if expanded {
                UIAccessibilityExpandedStatus::Expanded
            } else {
                UIAccessibilityExpandedStatus::Collapsed
            },
            "wrong message expansion"
        );
    } else {
        assert_eq!(
            button
                .accessibilityValue(mtm)
                .expect("expansion")
                .to_string(),
            if expanded { "Expanded" } else { "Collapsed" }
        );
    }
    button
}

impl Probe {
    fn tick(&mut self, root: &UIView, history: &UITextView) {
        if !arrivals::polling() && (self.page.is_none() || WAITER.with_borrow(Option::is_none)) {
            return;
        }
        if let Some(observed) = self.observed {
            let hold = if std::env::args().any(|arg| arg == "--capture-live") {
                3200
            } else {
                125
            };
            if observed.elapsed() < Duration::from_millis(hold) {
                return;
            }
        }
        history.layoutIfNeeded();
        let bottom = history.contentSize().height - history.bounds().size.height;
        if bottom < 200. {
            return;
        }
        let text = history.text().to_string();
        let y = history.contentOffset().y;
        let preview_y = || {
            let start = text.find(FRAMES[0]).expect("first frame");
            let index = text[..start + FRAMES[0].len()].encode_utf16().count();
            let at = history
                .positionFromPosition_offset(
                    &history.beginningOfDocument(),
                    isize::try_from(index).expect("short preview"),
                )
                .expect("preview end");
            history.caretRectForPosition(&at).origin.y - y
        };
        let status = control(root, "status")
            .expect("header")
            .downcast::<UILabel>()
            .expect("label")
            .text()
            .expect("status")
            .to_string();
        if let Some(jumped) = self.jumped {
            if jumped.elapsed() < Duration::from_millis(200) {
                return;
            }
            println!("PEEL_LIVE jumped offset={y} bottom={bottom}");
            assert!((y - bottom).abs() <= 2., "jump stopped at {y} of {bottom}");
            self.preview_y = preview_y();
            self.jumped = None;
        } else if let Some(sent) = self.sent {
            let done = self.frame + 1 == FRAMES.len();
            if !text.contains(FRAMES[self.frame]) {
                return;
            }
            if self.observed.is_none() {
                println!(
                    "PEEL_LIVE frame={} observed_us={} reads={}",
                    self.frame,
                    sent.elapsed().as_micros(),
                    READS.load(Ordering::SeqCst)
                );
                self.controls.observe(history, self.frame);
                let old = self.previous_action.take().expect("earlier action");
                assert!(old.superview().is_none());
                old.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
                self.previous_action = Some(reply_action(history, true));
                assert_eq!(control(history, "copy-snippet-1").is_some(), done);
                let label = control(history, "copy-snippet-0")
                    .expect("preloaded code")
                    .accessibilityLabel(history.mtm())
                    .expect("copy action")
                    .to_string();
                if self.frame == 0 && sent.elapsed() < Duration::from_secs(1) {
                    assert_eq!(label, "Copied Rust code");
                }
                assert_eq!(
                    control(root, "copy-message").is_some(),
                    !done,
                    "lost streaming menu"
                );
                if !done {
                    let button = control(root, "copy-message")
                        .expect("streaming control")
                        .downcast::<UIButton>()
                        .expect("button");
                    assert_eq!(
                        button
                            .accessibilityLabel(history.mtm())
                            .expect("copy name")
                            .to_string(),
                        "Copy message"
                    );
                    arrivals::glyph(&button, "copy-message");
                    assert_eq!(button.bounds().size.width, 44.);
                }
                println!("PEEL_LIVE preloaded={label} final_code={done}");
                self.observed = Some(Instant::now());
                return;
            }
            if review::hold_at(["selected", "streaming", "finished"][self.frame]) {
                return;
            }
            assert_eq!(status, if done { "Atlas" } else { "Working" });
            assert_eq!(text.contains("Working…"), !done);
            assert_eq!(text.contains("Queued on computer (1)"), !done);
            let jump = control(history, "scroll-to-end").expect("jump to latest");
            if let Some((range, offset)) = self.selected {
                assert_eq!(selected(history), range);
                assert_eq!(
                    history.text().substringWithRange(range).to_string(),
                    SELECTION
                );
                assert!(
                    (y - offset).abs() <= 2.,
                    "selection moved from {offset} to {y}"
                );
                let line = history
                    .caretRectForPosition(&history.selectedTextRange().expect("selection").start())
                    .origin
                    .y
                    - y;
                println!("PEEL_LIVE selected_y={line}");
                assert!((line - 60.).abs() <= 2., "selected line moved to {line}");
                assert!(!jump.isHidden());
                check_transcript_button(&jump);
            } else {
                assert!(
                    (y - bottom).abs() <= 2.,
                    "live frame left reader at {y} of {bottom}"
                );
                if !done {
                    let new_y = preview_y();
                    assert!(
                        new_y < self.preview_y,
                        "preview did not move up from {} to {new_y}",
                        self.preview_y
                    );
                }
                let end = history
                    .caretRectForPosition(&history.endOfDocument())
                    .origin
                    .y
                    - y;
                assert!(
                    (0.0..history.bounds().size.height).contains(&end),
                    "tail outside viewport at {end}"
                );
                assert!(jump.isHidden());
            }
            if root.bounds().size.width >= 720. * peel::ios_text_scale().max(1.) {
                let table = control(root, "thread-sidebar")
                    .expect("wide thread list")
                    .downcast::<UITableView>()
                    .expect("table");
                let path = table.indexPathForSelectedRow().expect("selected thread");
                assert_eq!(path.row(), 0);
                let name = table
                    .cellForRowAtIndexPath(&path)
                    .expect("visible row")
                    .accessibilityLabel(MainThreadMarker::new().expect("main thread"))
                    .expect("row name")
                    .to_string();
                assert!(
                    name.contains(if done { "Done" } else { "Working" }),
                    "{name}"
                );
            }
            println!(
                "PEEL_LIVE verified={} status={status} selected={:?} offset={y} bottom={bottom}",
                self.frame, self.selected
            );
            if done {
                assert!(!text.contains("```rust"));
                history::copy(history, "copy-snippet-1", NEW_CODE);
                arrivals::caption(history, "copy-snippet-1");
                self.previous_action
                    .take()
                    .expect("completed reply")
                    .sendActionsForControlEvents(UIControlEvents::TouchUpInside);
                reply_action(history, false);
                println!(
                    "PEEL_LIVE actions=expanded,stale_ignored,collapsed copied=preloaded,final"
                );
                self.controls.finish();
                self.frame += 1;
                press(root, "back");
                return;
            }
            if self.selected.take().is_some() {
                history.setSelectedTextRange(None);
                history.resignFirstResponder();
                press(history, "scroll-to-end");
                self.jumped = Some(Instant::now());
            }
            self.observed = None;
            self.frame += 1;
            if self.jumped.is_some() {
                return;
            }
        } else {
            if arrivals::preloaded(root, history) {
                return;
            }
            assert_eq!(status, "Working");
            assert!(text.contains("Working…"));
            reply_action(history, false)
                .sendActionsForControlEvents(UIControlEvents::TouchUpInside);
            assert!(control(root, "copy-message").is_some());
            self.previous_action = Some(reply_action(history, true));
            let index = text.find(SELECTION).expect("Unicode sample");
            let range = NSRange::new(
                text[..index].encode_utf16().count(),
                SELECTION.encode_utf16().count(),
            );
            history.becomeFirstResponder();
            select_range(history, range);
            history.layoutIfNeeded();
            let start = history.selectedTextRange().expect("selection").start();
            let mut offset = history.contentOffset();
            offset.y = history.caretRectForPosition(&start).origin.y - 60.;
            history.setContentOffset(offset);
            self.selected = Some((range, history.contentOffset().y));
            history::copy(history, "copy-snippet-0", PRELOADED);
            arrivals::caption(history, "copy-snippet-0");
        }
        self.controls.capture(history);
        self.sent = Some(Instant::now());
        if arrivals::polling() {
            arrivals::release(self.frame);
            return;
        }
        let page = self.page.as_mut().expect("initial snapshot");
        append(page, self.frame);
        FRAME.set(Some(page.clone()));
        WAITER
            .with_borrow_mut(Option::take)
            .expect("active subscriber")
            .wake();
    }
}

fn append(page: &mut MobileThreadSnapshot, frame: usize) {
    let tail = page.messages.last_mut().expect("reply");
    tail.text.push_str("\n\n");
    tail.text.push_str(FRAMES[frame]);
    tail.full_bytes = tail.text.len();
    tail.reference = format!("reply-{}", frame);
    page.queued_prompts = 1;
    if frame + 1 == FRAMES.len() {
        page.queued_prompts = 0;
        page.thread.state = MobileThreadState::Idle;
        page.thread.last_turn = Some(MobileTurn::Finished);
        tail.streaming = false;
    }
}
