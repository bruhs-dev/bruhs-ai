use peel::{Heights, Input, Session};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};

#[path = "picker/model.rs"]
mod model;

struct Counter;
static CALLS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counter = Counter;

// SAFETY: Each allocation and deallocation is forwarded unchanged to System.
// Counting uses a static atomic and cannot recursively allocate or panic.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        // SAFETY: The caller supplied a valid nonzero layout.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: All allocations use System with the caller's layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn geometry(name: &str, heights: &Heights, rows: usize) {
    let mut ns = [0; 61];
    let before = CALLS.load(Relaxed);
    for t in &mut ns {
        let start = Instant::now();
        for i in 0_usize..1024 {
            let row = i.wrapping_mul(7919) % rows;
            let range = heights.visible(heights.top(row), 600);
            assert_eq!(range.start, row);
            black_box(range);
        }
        *t = start.elapsed().as_nanos();
    }
    let allocations = CALLS.load(Relaxed) - before;
    ns.sort_unstable();
    println!(
        "{name} {rows} rows p95 {} ns per seek in batches of 1024, {allocations} Rust allocations",
        ns[57] / 1024
    );
    assert_eq!(allocations, 0);
}

fn main() {
    let heights = Heights::new((0..10_000).map(|i| 28 + i % 97));
    let mut picker = Session::new(model::Picker::sample(), 540., 570.);
    let revision = picker.revision();
    let mut step = |row: usize, direction| {
        assert!(picker.input("query", direction));
        let selected = picker
            .node("results")
            .expect("list mounted")
            .selected
            .expect("list selection");
        assert_eq!(usize::try_from(selected).expect("row index"), row);
        let offset = heights.top(row);
        let range = heights.visible(black_box(offset), 600);
        assert_eq!(range.start, row);
        black_box(range);
    };
    let mut sweep = || {
        for row in 1..10_000 {
            step(row, Input::Down);
        }
        for row in (0..9_999).rev() {
            step(row, Input::Up);
        }
    };
    sweep();
    let before = CALLS.load(Relaxed);
    let start = Instant::now();
    for _ in 0..50 {
        sweep();
    }
    let elapsed = start.elapsed();
    let allocations = CALLS.load(Relaxed) - before;
    assert_eq!(picker.revision(), revision);
    println!("999900 selection and viewport steps in {elapsed:?}, {allocations} Rust allocations");
    assert_eq!(allocations, 0);

    for rows in [10_000_usize, 1_000_000, 1_000_000_000] {
        let before = CALLS.load(Relaxed);
        let mut sparse = Heights::estimated(rows, 32);
        assert_eq!(CALLS.load(Relaxed), before);
        let mut dense = (rows <= 1_000_000).then(|| Heights::new(std::iter::repeat_n(32, rows)));
        for i in 0..512 {
            let row = i * 7919 % rows;
            let height = 16 + u32::try_from(i % 64).expect("small height");
            sparse.measure(row, height, 0, 600, false);
            if let Some(index) = &mut dense {
                index.measure(row, height, 0, 600, false);
            }
        }
        if let Some(index) = &dense {
            geometry("dense", index, rows);
        }
        geometry("sparse", &sparse, rows);
    }
}
