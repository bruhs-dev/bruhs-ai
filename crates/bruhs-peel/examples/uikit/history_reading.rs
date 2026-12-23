use super::*;
use std::sync::atomic::AtomicBool;

const LINE: &str = "Walk from the river";
const FRAMES: [&str; 7] = [
    "selected",
    "reading",
    "far",
    "outside",
    "edge",
    "near",
    "protected",
];
static ATTEMPTS: AtomicUsize = AtomicUsize::new(0);
static RELEASE: AtomicBool = AtomicBool::new(false);

thread_local! {
    static PAGE:RefCell<Option<MobileThreadSnapshot>>=const{RefCell::new(None)};
    static STEP:Cell<usize>=const{Cell::new(0)};
    static SENT:Cell<Option<Instant>>=const{Cell::new(None)};
    static POSITIONING: Cell<bool> = const { Cell::new(false) };
    static DRIFT: Cell<f64> = const { Cell::new(0.) };
    static PREPEND:Cell<f64>=const{Cell::new(0.)};
    static MISSED:Cell<usize>=const{Cell::new(0)};
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|v| v == "--history-reading")
}

pub(super) fn earlier() -> Result<(), Failure> {
    if ATTEMPTS.fetch_add(1, Ordering::SeqCst) == 0 {
        return Err(Failure::Unavailable);
    }
    let start = Instant::now();
    while !RELEASE.load(Ordering::SeqCst) {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "blocked History probe"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

pub(super) fn watch(catalog: &mut Catalog) {
    catalog.set_thread_watch(Arc::new(|page| {
        PAGE.with_borrow_mut(|p| {
            if p.is_none() {
                *p = Some((*page).clone());
            }
        });
        Box::new(Stream)
    }));
}

fn send(i: usize) {
    PAGE.with_borrow_mut(|p| {
        let page = p.as_mut().expect("watched page");
        let mut reply = page.messages.last().expect("assistant").clone();
        reply.index += 1;
        reply.reference = format!("row-{}", reply.index);
        reply.text = format!(
            "New reply {i}\n{}End of reply {i}",
            "Walk back along the river.\n".repeat(40)
        );
        reply.full_bytes = reply.text.len();
        page.messages.push(reply);
        FRAME.set(Some(page.clone()));
    });
    SENT.set(Some(Instant::now()));
    WAITER
        .with_borrow_mut(Option::take)
        .expect("live subscriber")
        .wake();
}

fn scroll(view: &UITextView, y: f64) {
    let mut offset = view.contentOffset();
    offset.y = y;
    view.setContentOffset(offset);
    view.layoutIfNeeded();
}

fn line(view: &UITextView, text: &str, i: usize) -> (usize, f64) {
    let (index, _) = if i < 3 {
        text.rmatch_indices(LINE).nth(47).expect("repeated line")
    } else {
        let prev = text
            .split(&format!("New reply {i}"))
            .next()
            .expect("previous reply");
        prev.rmatch_indices("Walk back")
            .nth(2)
            .expect("previous line")
    };
    let at = text[..index].encode_utf16().count();
    let pos = view
        .positionFromPosition_offset(
            &view.beginningOfDocument(),
            isize::try_from(at).expect("short line"),
        )
        .expect("line");
    (at, view.caretRectForPosition(&pos).origin.y)
}

fn settle(name: &str) -> bool {
    if let Some(since) = SINCE.get() {
        since.elapsed() >= Duration::from_millis(185) && !review::hold_at(name)
    } else {
        if let Some(sent) = SENT.take() {
            println!(
                "HISTORY_FRAME {name} observed_us={}",
                sent.elapsed().as_micros()
            );
        }
        SINCE.set(Some(Instant::now()));
        false
    }
}

fn advance_step() {
    STEP.set(STEP.get() + 1);
    SINCE.set(None);
}

fn position_reader(view: &UITextView, text: &str, i: usize) {
    let next = FRAMES[i - 1];
    let (at, marker) = line(view, text, i);
    if i <= 2 {
        if i == 1 && SINCE.get().is_none() {
            view.becomeFirstResponder();
            select(view, at, LINE.len());
        }
        scroll(view, marker - 60.);
    } else {
        let gap = match next {
            "far" => 61.,
            "outside" => 25.,
            "edge" => 24.,
            _ => 20.,
        };
        if next == "protected" && SINCE.get().is_none() {
            let at = text.rfind("End of reply 6").expect("last reply");
            select(
                view,
                text[..at].encode_utf16().count(),
                "End of reply 6".len(),
            );
        }
        let height = view.bounds().size.height;
        scroll(view, view.contentSize().height - height - gap);
        let actual = view.contentSize().height - height - view.contentOffset().y;
        if (actual - gap).abs() > 0.5 {
            return;
        }
    }
    if SINCE.get().is_none() {
        SINCE.set(Some(Instant::now()));
        return;
    }
    if SINCE
        .get()
        .is_some_and(|t| t.elapsed() < Duration::from_millis(160))
    {
        return;
    }
    let y = view.contentOffset().y;
    Y.set(line(view, text, i).1 - y);
    let actual = view.contentSize().height - view.bounds().size.height - y;
    println!(
        "HISTORY_GAP {next} actual={actual} marker={} y={y}",
        Y.get()
    );
    POSITIONING.set(false);
    advance_step();
    send(i);
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    let step = STEP.get();
    if step == 0 {
        let list = control(root, "results")?
            .downcast::<UITableView>()
            .expect("directory");
        advance_step();
        select_first(&list);
        return None;
    }
    let view = control(root, "history")?
        .downcast::<UITextView>()
        .expect("history");
    view.layoutIfNeeded();
    let text = view.text().to_string();
    if step <= 2 {
        let button = control(&view, "earlier")?
            .downcast::<UIButton>()
            .expect("paging control");
        if !button.isEnabled() || WAITER.with_borrow(Option::is_none) {
            return None;
        }
        let label = button.currentTitle()?.to_string();
        let units = USER.encode_utf16().count();
        if step == 1 {
            assert_eq!(label, "Earlier messages");
            scroll(&view, 0.);
            select(&view, 0, units);
            Y.set(screen_y(&view));
        } else {
            assert_eq!(label, "Retry earlier messages");
            if !settle("retry") {
                return None;
            }
            assert_eq!(selected(&view), NSRange::new(0, units));
            assert!((screen_y(&view) - Y.get()).abs() <= 2.);
            view.setSelectedTextRange(None);
        }
        assert!(button.isAccessibilityElement(view.mtm()));
        assert_eq!(
            &*view
                .hitTest_withEvent(button.center(), None)
                .expect("paging hit"),
            button.as_ref() as &UIView
        );
        advance_step();
        press(&view, "earlier");
        return None;
    }
    if step == 3 {
        if ATTEMPTS.load(Ordering::SeqCst) != 2 {
            return None;
        }
        let (_, y) = line(&view, &text, 0);
        scroll(&view, y - 60.);
        if !settle("paging") {
            return None;
        }
        Y.set(line(&view, &text, 0).1 - view.contentOffset().y);
        println!(
            "HISTORY_PAGING y={} marker={}",
            view.contentOffset().y,
            Y.get()
        );
        assert!((Y.get() - 60.).abs() <= 2.);
        advance_step();
        SENT.set(Some(Instant::now()));
        RELEASE.store(true, Ordering::SeqCst);
        return None;
    }
    if !text.contains(PREVIOUS.trim_end()) || WAITER.with_borrow(Option::is_none) {
        return None;
    }
    assert!(control(&view, "earlier").is_none());
    assert_eq!(text.matches(LINE).count(), 110);
    let i = step - 4;
    if POSITIONING.get() {
        position_reader(&view, &text, i + 1);
        return None;
    }
    if i > 0 && !text.contains(&format!("End of reply {i}")) {
        return None;
    }
    let name = if i == 0 { "older" } else { FRAMES[i - 1] };
    if !settle(name) {
        return None;
    }
    let bottom = view.contentSize().height - view.bounds().size.height;
    let y = view.contentOffset().y;
    let (_, marker) = line(&view, &text, i);
    let jump = control(&view, "scroll-to-end").expect("jump");
    println!(
        "HISTORY_READ {name} y={y} bottom={bottom} marker={} gap={} jump={}",
        marker - y,
        bottom - y,
        !jump.isHidden()
    );
    match name {
        "older" => PREPEND.set((marker - y - Y.get()).abs()),
        "edge" | "near" => {
            if (bottom - y).abs() > 2. || !jump.isHidden() {
                MISSED.set(MISSED.get() + 1);
            }
        }
        _ => {
            DRIFT.set(DRIFT.get().max((marker - y - Y.get()).abs()));
            if jump.isHidden() {
                MISSED.set(MISSED.get() + 1);
            }
            if matches!(name, "selected" | "protected") {
                let value = view.text().substringWithRange(selected(&view)).to_string();
                assert_eq!(
                    value,
                    if name == "selected" {
                        LINE
                    } else {
                        "End of reply 6"
                    }
                );
            }
        }
    }
    view.setSelectedTextRange(None);
    if i == FRAMES.len() {
        assert_eq!(ATTEMPTS.load(Ordering::SeqCst), 2);
        assert!(
            PREPEND.get() <= 2.,
            "earlier response moved the active reader by {} pt",
            PREPEND.get()
        );
        assert_eq!(
            MISSED.get(),
            0,
            "near-tail arrival left reply below the viewport"
        );
        assert!(
            DRIFT.get() <= 2.,
            "reply moved the active reader by {} pt",
            DRIFT.get()
        );
        return Some("paired-history-reading");
    }
    POSITIONING.set(true);
    SINCE.set(None);
    None
}
