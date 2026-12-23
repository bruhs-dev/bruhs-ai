use super::*;
use bruhs_models::mobile::MobileScope;
use bruhs_peel::companion::{
    outbox::{Edit, Outbox, State},
    pages::Drafts,
};

const DRAFT: &str = "Add the café stop 🍊";
const SNAPSHOT: &str = "The guide changed while away.";
const DELTA: &str = "Route checked.";

thread_local! {
    static OPENED: Cell<Option<Instant>> = const { Cell::new(None) };
    static ANCHOR: Cell<Option<NSRange>> = const { Cell::new(None) };
    static FALLBACK_TIME: Cell<Option<Duration>> = const { Cell::new(None) };
    static ACTIVE: Cell<Option<Instant>> = const { Cell::new(None) };
    static SCROLLED: Cell<bool> = const { Cell::new(false) };
    static START_MEASURED: Cell<bool> = const { Cell::new(false) };
    static DELIVERED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|arg| arg == "--offline-resume")
}

fn read_only_resume() -> bool {
    std::env::args().any(|arg| arg == "--read-only-resume")
}

pub(super) fn catalog() -> Catalog {
    let mut thread = crate::catalog::threads().remove(0);
    thread.last_turn = None;
    let mut connection = read_only();
    if !read_only_resume() {
        connection.device.scopes.insert(MobileScope::Prompt);
        connection.submit = Some(Arc::new(|_| panic!("unexpected submission")));
        connection.drafts = Some(Drafts {
            values: [(thread.id.clone(), DRAFT.into())].into(),
            save: Arc::new(|_, _| panic!("unexpected draft write")),
        });
    }
    let mut catalog = Catalog::new(
        vec![thread.clone()],
        Default::default(),
        move |id, before| {
            assert_eq!(id, thread.id);
            assert!(before.is_none());
            let n = READS.fetch_add(1, Ordering::SeqCst);
            assert!(n < 3, "unexpected snapshot after resuming");
            if n == 1 {
                return Err(Failure::Unavailable);
            }
            let mut page = crate::catalog::history(thread.clone());
            page.thread.state = MobileThreadState::Idle;
            page.thread.needs_answer = n == 0;
            let reply = &mut page.messages[1];
            reply.text = format!(
                "{}\n\n{SELECTION}\n\n{}",
                "Taking the river path.\n\n".repeat(12),
                "Continue through the garden.\n\n".repeat(48)
            );
            reply.full_bytes = reply.text.len();
            let tail = page.messages.last_mut().expect("tail");
            tail.text = if n == 0 {
                "Which path should I take?".into()
            } else {
                SNAPSHOT.into()
            };
            tail.full_bytes = tail.text.len();
            Ok(page)
        },
    )
    .with_connection(connection);
    if !read_only_resume() {
        catalog.set_outbox(
            Outbox::new(
                Arc::new(|edit| {
                    assert!(matches!(edit, Edit::Read));
                    Ok(State::default())
                }),
                Arc::new(|| panic!("unexpected outbox probe")),
                Arc::new(|_, _| panic!("unexpected outbox delivery")),
            )
            .expect("empty outbox"),
        );
    }
    catalog.set_thread_watch(Arc::new(|initial| {
        STARTED.set(STARTED.get() + 1);
        CLOSED.set(false);
        let result = match STARTED.get() {
            1 => {
                assert!(initial.thread.needs_answer);
                OPENED.set(Some(Instant::now()));
                Err(Failure::Unavailable)
            }
            2 => {
                assert!(ACTIVE.get().is_some());
                let mut page = (*initial).clone();
                assert!(!page.thread.needs_answer);
                let tail = page.messages.last_mut().expect("reply");
                assert_eq!(tail.text, SNAPSHOT);
                tail.text.push_str("\n\n");
                tail.text.push_str(DELTA);
                tail.full_bytes = tail.text.len();
                Ok(page)
            }
            _ => panic!("more than one resumed subscription"),
        };
        Box::new(Connection(Some(result)))
    }));
    catalog
}

fn verify_status(root: &UIView, expected: &str) {
    let label = control(root, "status")
        .expect("thread status")
        .downcast::<UILabel>()
        .expect("status label");
    assert_eq!(label.text().expect("visible status").to_string(), expected);
    assert_eq!(
        label
            .accessibilityLabel(root.mtm())
            .expect("spoken status")
            .to_string(),
        expected
    );
    let mut size = label.bounds().size;
    size.width = f64::MAX;
    let needed = label.sizeThatFits(size);
    assert!(needed.width <= label.bounds().size.width + 1.);
    println!(
        "PEEL_RESUME status={expected} width={} required_width={}",
        label.bounds().size.width,
        needed.width
    );
}

fn verify_anchor(history: &UITextView, anchor: NSRange) -> f64 {
    assert_eq!(selected(history), anchor);
    assert_eq!(
        history.text().substringWithRange(anchor).to_string(),
        SELECTION
    );
    let start = history.selectedTextRange().expect("selection").start();
    let y = history.caretRectForPosition(&start).origin.y - history.contentOffset().y;
    assert!((y - 60.).abs() <= 2., "reading position moved to {y}");
    y
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    let reads = READS.load(Ordering::SeqCst);
    assert!(reads <= 3);
    if control(root, "directory").is_some() {
        if ACTIVE.get().is_some() {
            assert_eq!(reads, 3);
            assert!(CLOSED.get());
            assert_eq!(STARTED.get(), 2);
            println!("PEEL_RESUME reads=3 subscriptions=2 closed=true");
            return Some(if read_only_resume() {
                "paired-read-only-resume"
            } else {
                "paired-offline-resume"
            });
        }
        select_running(root)?;
        return None;
    }
    let opened = OPENED.get()?;
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("thread");
    let text = history.text().to_string();
    let access = read_only_resume();
    let state = if access {
        assert!(control(root, "message").is_none());
        assert!(control(root, "send").is_none());
        control(root, "reply-access")?
            .accessibilityLabel(root.mtm())?
            .to_string()
    } else {
        let editor = control(root, "message")?
            .downcast::<UITextView>()
            .expect("composer");
        assert_eq!(editor.text().to_string(), DRAFT);
        control(root, "send")?
            .accessibilityLabel(root.mtm())?
            .to_string()
    };
    let ready = if access {
        "Read only. View connection details"
    } else {
        "Send"
    };
    let offline = if access {
        "Reply unavailable. View connection details"
    } else {
        "Queue reply"
    };
    let Some(anchor) = ANCHOR.get() else {
        let index = text.find(SELECTION)?;
        let range = NSRange::new(
            text[..index].encode_utf16().count(),
            SELECTION.encode_utf16().count(),
        );
        history.layoutIfNeeded();
        history.becomeFirstResponder();
        select_range(&history, range);
        ANCHOR.set(Some(range));
        return None;
    };
    if !SCROLLED.get() {
        if opened.elapsed() < Duration::from_millis(200) {
            return None;
        }
        assert_eq!(reads, 1);
        history.layoutIfNeeded();
        let start = history.selectedTextRange().expect("selection").start();
        let mut offset = history.contentOffset();
        offset.y = history.caretRectForPosition(&start).origin.y - 60.;
        history.setContentOffset(offset);
        SCROLLED.set(true);
        return None;
    }
    if let Some(active) = ACTIVE.get() {
        if !text.contains(DELTA) {
            assert!(
                active.elapsed() < Duration::from_secs(6),
                "stale conversation after foreground"
            );
            return None;
        }
        assert_eq!(reads, 3);
        assert!(!CLOSED.get());
        assert_eq!(state, ready);
        assert!(control(root, "draft-mode").is_none());
        assert_eq!(text.matches(SNAPSHOT).count(), 1);
        assert_eq!(text.matches(DELTA).count(), 1);
        let y = verify_anchor(&history, anchor);
        if !DELIVERED.replace(true) {
            verify_status(root, "Atlas");
            println!(
                "PEEL_RESUME updated_ms={} selected_y={y} draft={}",
                active.elapsed().as_millis(),
                !access
            );
        }
        if !review::hold_at("updated") {
            press(root, "back");
        }
        return None;
    }
    assert_eq!(STARTED.get(), 1);
    if state != offline {
        assert_eq!(state, ready);
        if opened.elapsed() >= Duration::from_millis(500) && !START_MEASURED.replace(true) {
            let y = verify_anchor(&history, anchor);
            println!("PEEL_RESUME initial_y={y}");
        }
        assert!(
            opened.elapsed() < Duration::from_secs(6),
            "failed feed delayed an unanswered request"
        );
        return None;
    }
    if FALLBACK_TIME.get().is_none() {
        FALLBACK_TIME.set(Some(opened.elapsed()));
        verify_status(root, "Offline");
    }
    if INACTIVE.get().is_none() && review::hold_at("offline") {
        return None;
    }
    let y = verify_anchor(&history, anchor);
    let scene = root.window()?.windowScene()?;
    let delegate = scene.delegate().expect("scene delegate");
    assert!(CLOSED.get());
    assert_eq!(reads, 2);
    if let Some(since) = INACTIVE.get() {
        if since.elapsed() >= Duration::from_millis(REFRESH_MS + 250) {
            println!(
                "PEEL_RESUME inactive_ms={} reads={reads}",
                since.elapsed().as_millis()
            );
            ACTIVE.set(Some(Instant::now()));
            delegate.sceneDidBecomeActive(&scene);
        }
    } else {
        println!(
            "PEEL_RESUME fallback_ms={} selected_y={y} draft={}",
            FALLBACK_TIME.get().expect("observed fallback").as_millis(),
            !access
        );
        if access {
            let footer = control(root, "reply-access")?
                .downcast::<UIButton>()
                .expect("reply access");
            assert!(footer.isEnabled() && footer.bounds().size.height >= 44.);
            let details = footer
                .viewWithTag(103)?
                .downcast::<UILabel>()
                .expect("connection details");
            let mut limit = details.bounds().size;
            limit.height = f64::MAX;
            let needed = details.sizeThatFits(limit);
            assert!(needed.height <= details.bounds().size.height + 1.);
            let text = details.text().expect("caption").to_string();
            if peel::ios_text_scale() >= 2. && footer.bounds().size.width < 420. {
                assert!(text.contains("Reply unavailable"));
            }
            assert!(text.ends_with("Details"));
            println!(
                "PEEL_READ_ONLY access={state} height={} required={}",
                footer.bounds().size.height,
                needed.height
            );
        } else {
            let font = review::verify_notice(
                root,
                "draft-mode",
                "Computer offline. You can queue a reply.",
            );
            println!("PEEL_NOTICE font={font}");
        }
        delegate.sceneWillResignActive(&scene);
        INACTIVE.set(Some(Instant::now()));
    }
    None
}
