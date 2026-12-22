use super::*;
use bruhs_models::mobile::REFRESH_MS;

#[path = "resume.rs"]
mod resume;

const FALLBACK: &str = "Recovered with a snapshot.";
const RESUMED: &str = "Following the thread after resume.";

thread_local! {
    static STARTED: Cell<usize> = const { Cell::new(0) };
    static INACTIVE: Cell<Option<Instant>> = const { Cell::new(None) };
    static RESUMING: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn enabled() -> bool {
    resume::enabled() || std::env::args().any(|arg| arg == "--recovery")
}

fn update(page: &mut MobileThreadSnapshot, text: &str) {
    let tail = page.messages.last_mut().expect("reply");
    tail.streaming = true;
    tail.text = text.into();
    tail.full_bytes = text.len();
}

pub(super) fn catalog() -> Catalog {
    if resume::enabled() {
        return resume::catalog();
    }
    let mut thread = crate::catalog::threads().remove(0);
    thread.last_turn = None;
    let mut catalog = Catalog::new(
        vec![thread.clone()],
        Default::default(),
        move |id, before| {
            assert_eq!(id, thread.id);
            assert_eq!(before, None);
            let n = READS.fetch_add(1, Ordering::SeqCst);
            let mut page = crate::catalog::history(thread.clone());
            update(
                &mut page,
                if n == 0 {
                    "Building preview…"
                } else {
                    FALLBACK
                },
            );
            Ok(page)
        },
    )
    .with_connection(read_only());
    catalog.set_thread_watch(Arc::new(|initial| {
        let first = STARTED.get() == 0;
        STARTED.set(STARTED.get() + 1);
        CLOSED.set(false);
        Box::new(Connection(Some(if first {
            Err(Failure::Unavailable)
        } else {
            let mut page = (*initial).clone();
            assert_eq!(page.messages.last().expect("reply").text, FALLBACK);
            update(&mut page, RESUMED);
            Ok(page)
        })))
    }));
    catalog
}

struct Connection(Option<Result<MobileThreadSnapshot, Failure>>);

impl Feed for Connection {
    fn poll_frame(&mut self, _: &mut Context<'_>) -> Poll<Result<MobileThreadSnapshot, Failure>> {
        self.0.take().map_or(Poll::Pending, Poll::Ready)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        CLOSED.set(true);
    }
}

pub(super) fn select_running(root: &UIView) -> Option<()> {
    let table = control(root, "working")
        .or_else(|| control(root, "results"))?
        .downcast::<UITableView>()
        .expect("working threads");
    let count = table.numberOfRowsInSection(0);
    assert!((1..=2).contains(&count));
    let row = objc2_foundation::NSIndexPath::indexPathForRow_inSection(count - 1, 0);
    table
        .delegate()?
        .tableView_didSelectRowAtIndexPath(&table, &row);
    Some(())
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    if resume::enabled() {
        return resume::check(root);
    }
    let reads = READS.load(Ordering::SeqCst);
    assert!(reads <= 2, "unexpected poll after resume");
    if control(root, "directory").is_some() {
        if RESUMING.get() {
            assert!(CLOSED.get());
            assert_eq!(reads, 2);
            assert_eq!(STARTED.get(), 2);
            println!("PEEL_RECOVERY reads={reads} subscriptions=2 closed=true");
            return Some("paired-recovery");
        }
        select_running(root)?;
        return None;
    }
    let history = control(root, "history")?
        .downcast::<UITextView>()
        .expect("history");
    let text = history.text().to_string();
    if RESUMING.get() {
        if text.contains(RESUMED) {
            assert!(!CLOSED.get());
            assert!(text.contains("Working…"));
            press(root, "back");
        }
        return None;
    }
    if !text.contains(FALLBACK) {
        return None;
    }
    let scene = root.window()?.windowScene()?;
    let delegate = scene.delegate().expect("scene delegate");
    assert!(CLOSED.get());
    assert_eq!(STARTED.get(), 1);
    if let Some(since) = INACTIVE.get() {
        if since.elapsed() >= Duration::from_millis(REFRESH_MS + 250) {
            println!(
                "PEEL_RECOVERY inactive_ms={} reads={reads}",
                since.elapsed().as_millis()
            );
            RESUMING.set(true);
            delegate.sceneDidBecomeActive(&scene);
        }
    } else {
        delegate.sceneWillResignActive(&scene);
        INACTIVE.set(Some(Instant::now()));
    }
    None
}
