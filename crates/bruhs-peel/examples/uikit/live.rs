use super::ios::{control, press, read_only, select_first, select_range, selected};
use bruhs_models::mobile::{MobileThreadSnapshot, MobileThreadState, MobileTurn};
use bruhs_peel::companion::{
    live::Feed,
    paired::{Catalog, Failure},
};
use objc2_foundation::{MainThreadMarker, NSRange};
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

#[path = "creation.rs"]
mod creation;
#[path = "history.rs"]
mod history;
#[path = "recovery.rs"]
mod recovery;
#[path = "sizing.rs"]
mod sizing;

const SELECTION: &str = "Café 👩🏽‍💻";
const FRAMES: [&str; 3] = [
    "The preview is ready for a final review.",
    "The compact and wide layouts both passed the navigation checks.",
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
    std::env::args().any(|arg| {
        matches!(
            arg.as_str(),
            "--live" | "--recovery" | "--sizing" | "--creation" | "--history"
        )
    })
}

pub(super) fn catalog() -> Catalog {
    if history::enabled() {
        return history::catalog();
    }
    if creation::enabled() {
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
    let mut catalog = Catalog::new(
        vec![thread.clone()],
        Default::default(),
        move |id, before| {
            assert_eq!(id, thread.id);
            assert_eq!(before, None);
            READS.fetch_add(1, Ordering::SeqCst);
            let mut page = super::catalog::history(thread.clone());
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
            Ok(page)
        },
    )
    .with_connection(read_only());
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
    sent: Option<Instant>,
    observed: Option<Instant>,
    selected: Option<(NSRange, f64)>,
    bottom: f64,
    jumped: Option<Instant>,
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    if history::enabled() {
        return history::check(root);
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
        if CLOSED.get() {
            assert_eq!(READS.load(Ordering::SeqCst), 1);
            assert!(control(root, "history").is_none());
            return Some("paired-live");
        }
        let table = control(root, "working")?
            .downcast::<UITableView>()
            .expect("working");
        select_first(&table);
        return None;
    }
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("transcript");
    PROBE.with_borrow_mut(|p| p.tick(root, &history));
    None
}

impl Probe {
    fn tick(&mut self, root: &UIView, history: &UITextView) {
        if self.page.is_none() || WAITER.with_borrow(Option::is_none) {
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
            self.jumped = None;
        } else if let Some(sent) = self.sent {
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
                self.observed = Some(Instant::now());
                return;
            }
            let done = self.frame + 1 == FRAMES.len();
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
                assert!(!jump.isHidden());
            } else {
                assert!(
                    (y - bottom).abs() <= 2.,
                    "live frame left reader at {y} of {bottom}"
                );
                if !done {
                    assert!(bottom > self.bottom, "bottom {} -> {bottom}", self.bottom);
                }
                assert!(jump.isHidden());
            }
            if root.bounds().size.width >= 720. {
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
            assert_eq!(status, "Working");
            assert!(text.contains("Working…"));
            let index = text.find(SELECTION).expect("Unicode sample");
            let range = NSRange::new(
                text[..index].encode_utf16().count(),
                SELECTION.encode_utf16().count(),
            );
            history.becomeFirstResponder();
            select_range(history, range);
            self.selected = Some((range, history.contentOffset().y));
        }
        self.bottom = bottom;
        let page = self.page.as_mut().expect("initial snapshot");
        let tail = page.messages.last_mut().expect("reply");
        tail.text.push_str("\n\n");
        tail.text.push_str(FRAMES[self.frame]);
        tail.full_bytes = tail.text.len();
        page.queued_prompts = 1;
        if self.frame + 1 == FRAMES.len() {
            page.queued_prompts = 0;
            page.thread.state = MobileThreadState::Idle;
            page.thread.last_turn = Some(MobileTurn::Finished);
            tail.streaming = false;
        }
        FRAME.set(Some(page.clone()));
        self.sent = Some(Instant::now());
        WAITER
            .with_borrow_mut(Option::take)
            .expect("active subscriber")
            .wake();
    }
}
