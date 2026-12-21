use super::mac::{control, test_window};
use objc2_app_kit::{NSAccessibility, NSTableView};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::{Duration, Instant},
};

struct Counter;
static CALLS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counter = Counter;

// SAFETY: This counter forwards all requests to the same system allocator.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        // SAFETY: GlobalAlloc's caller provided a valid layout.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The layout and pointer are unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }
}

const THREADS: usize = 512;

pub(super) fn check_shelves(table: &NSTableView) {
    let shelves = [(256, "Snoozed ("), (385, "Settled (")];
    assert_eq!(
        usize::try_from(table.numberOfRows()).expect("nonnegative row count"),
        THREADS + shelves.len()
    );
    for (index, name) in shelves {
        let header = table
            .viewAtColumn_row_makeIfNecessary(0, index, true)
            .expect("shelf header");
        let label = header.accessibilityLabel().expect("shelf name").to_string();
        assert!(
            label.starts_with(name),
            "Expected {name} at {index}, saw {label}"
        );
    }
}

fn check() {
    let window = test_window();
    let table = control(&window, "threads")
        .downcast::<NSTableView>()
        .expect("table");
    check_shelves(&table);
    let step = |row: isize| {
        table.scrollRowToVisible(row);
        window.displayIfNeeded();
        let visible = table.rowsInRect(table.visibleRect());
        assert!(visible.length > 0 && visible.length < THREADS);
        let index = usize::try_from(row).expect("non-negative table index");
        assert!((visible.location..visible.location + visible.length).contains(&index));
    };
    for i in 0..160 {
        step(i);
    }
    step(0);
    step(31);
    let mut samples = [Duration::ZERO; 256];
    let before = CALLS.load(Relaxed);
    let mut y = table.visibleRect().origin.y;
    for (i, sample) in (32..288).zip(&mut samples) {
        let start = Instant::now();
        step(i);
        *sample = start.elapsed();
        let next = table.visibleRect().origin.y;
        assert!(next > y, "expected a real scroll at row {i}");
        y = next;
    }
    let calls = CALLS.load(Relaxed) - before;
    samples.sort_unstable();
    println!(
        "AppKit 256 scroll steps, median {:?}, p95 {:?}, {calls} Rust allocations",
        samples[128], samples[243]
    );
    if !cfg!(debug_assertions) {
        assert_eq!(calls, 0, "warm release scrolling must not allocate in Rust");
    }
}

fn check_primary_keys() {
    use peel::{App, Session, Shortcut};
    let ui = Session::new(bruhs_peel::sidebar(), 1280., 900.);
    let focus = ui.node("draft").map(peel::ShortcutFocus::from);
    assert!(focus.is_some_and(|f| f.accepts_text));
    let keys = ['b', 'n', '1', '9', '{', '}', ',', 'x'];
    let route = |ch| {
        let key = Shortcut::character(ch, matches!(ch, '{' | '}'), false);
        let action = std::hint::black_box(ui.model()).shortcut_press(key, focus, &|_| None);
        assert_eq!(action.is_some(), ch != 'x', "primary key {ch}");
    };
    keys.into_iter().for_each(route);
    let mut samples = [Duration::ZERO; 256];
    let before = CALLS.load(Relaxed);
    for (sample, ch) in samples.iter_mut().zip(keys.into_iter().cycle()) {
        let start = Instant::now();
        route(ch);
        *sample = start.elapsed();
    }
    let calls = CALLS.load(Relaxed) - before;
    samples.sort_unstable();
    println!(
        "Primary 256 key lookups, p95 {:?}, {calls} Rust allocations",
        samples[243]
    );
    assert_eq!(calls, 0, "warm primary key lookup must not allocate");
}

fn check_page_keys() {
    use peel::{App, Input, Session};
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    let route = |ch| {
        let action = std::hint::black_box(ui.model()).page_key(ch, Some("agenda-new"));
        assert_eq!(action.is_some(), ch != 'x');
    };
    let keys = ['j', 'k', 'd', 'w', 'm', 'c', 't', 'x'];
    keys.into_iter().for_each(route);
    let mut samples = [Duration::ZERO; 256];
    let before = CALLS.load(Relaxed);
    for (sample, ch) in samples.iter_mut().zip(keys.into_iter().cycle()) {
        let start = Instant::now();
        route(ch);
        *sample = start.elapsed();
    }
    let calls = CALLS.load(Relaxed) - before;
    samples.sort_unstable();
    println!(
        "Calendar 256 key lookups, p95 {:?}, {calls} Rust allocations",
        samples[243]
    );
    assert_eq!(calls, 0, "warm page key lookup must not allocate");
}

pub(crate) fn run() -> std::io::Result<()> {
    check_page_keys();
    check_primary_keys();
    dispatch2::DispatchQueue::main().exec_async(|| {
        std::process::exit(i32::from(std::panic::catch_unwind(check).is_err()));
    });
    peel::run("Peel checks", 1280, 640, bruhs_peel::sidebar())
}
