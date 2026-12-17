use peel::{Item, Rows, SvgIcon};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};

struct Counter;
static CALLS: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Counter = Counter;

// SAFETY: Each allocation and deallocation is forwarded unchanged to System.
// Counting uses a static atomic and cannot recursively allocate or panic.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size(), Relaxed);
        // SAFETY: The caller supplied a valid nonzero layout.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: All allocations use System with the caller's layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

static BYTES: AtomicUsize = AtomicUsize::new(0);
static PROJECT: SvgIcon = SvgIcon {
    bytes: b"<svg/>",
    alt: "",
};
static PIN: SvgIcon = SvgIcon {
    bytes: b"<svg/>",
    alt: "Pinned",
};

fn make(n: u64) -> Rows {
    Rows::new((0..n).map(|i| {
        let title = if i % 2 == 0 {
            "Fix macOS clipping in grouped settings"
        } else {
            "Compare the previous screenshot"
        };
        Item::new(i, title)
            .detail("bruhs-ai")
            .detail_icons(&PROJECT, (i % 7 == 0).then_some(&PIN))
            .trailing("2m")
    }))
    .unwrap()
}

fn main() {
    println!("rows item_bytes requested_bytes allocations p50_ns p95_ns");
    for n in [100u64, 1000, 10000, 100000] {
        for _ in 0..3 {
            drop(black_box(make(n)));
        }
        let calls = CALLS.load(Relaxed);
        let bytes = BYTES.load(Relaxed);
        let rows = make(n);
        let bytes = BYTES.load(Relaxed) - bytes;
        let calls = CALLS.load(Relaxed) - calls;
        let mut ns = [0u128; 41];
        for t in &mut ns {
            let start = Instant::now();
            let probe = black_box(make(black_box(n)));
            *t = start.elapsed().as_nanos();
            assert_eq!(probe.items(), rows.items());
        }
        ns.sort_unstable();
        println!(
            "{n} {} {bytes} {calls} {} {}",
            std::mem::size_of::<Item>(),
            ns[20],
            ns[38]
        );
    }
}
