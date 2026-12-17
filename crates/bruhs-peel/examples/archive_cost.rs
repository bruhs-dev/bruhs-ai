use peel::{Control, Input, Session};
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
fn sample<R>(work: impl FnOnce() -> R, measurements: &mut Vec<(u128, usize, usize)>) -> R {
    let c = CALLS.load(Relaxed);
    let b = BYTES.load(Relaxed);
    let now = Instant::now();
    let data = black_box(work());
    let ns = now.elapsed().as_nanos();
    let calls = CALLS.load(Relaxed) - c;
    let bytes = BYTES.load(Relaxed) - b;
    measurements.push((ns, calls, bytes));
    data
}
fn pending_details() {
    let directory = bruhs_os::temp::tempdir().expect("temporary workspace");
    let source = directory.path().join("source");
    let mut results = Vec::with_capacity(66);
    println!("threads p50_ns p95_ns median_allocs median_bytes");
    for n in [100u64, 500, 2000] {
        let threads: Vec<_> = (0..n)
            .map(|id| {
                serde_json::json!({"id":format!("thread-{id}"), "title":format!("Chat {id}"),
                "project_name":"Orchard","messages":[]})
            })
            .collect();
        let fixture =
            serde_json::to_vec(&serde_json::json!({"threads":threads,"idle_settle_days":0}))
                .expect("encode fixture");
        std::fs::write(&source, &fixture).expect("write source");
        let copy = directory.path().join(format!("copy-{n}"));
        let model = bruhs_peel::open_workspace_copy(&source, &copy).expect("private copy");
        let mut ui = Session::new(model, 1720., 920.);
        assert!(ui.input("details-toggle", Input::Activate));
        let job = ui.take_requests().pop().expect("first save");
        for id in 1..n {
            assert!(ui.input("threads", Input::Open(id)));
            assert!(ui.input("details-toggle", Input::Activate));
        }
        results.clear();
        for _ in 0..66 {
            assert!(sample(
                || ui.input("details-toggle", Input::Activate),
                &mut results
            ));
        }
        let measured = &mut results[5..];
        measured.sort_unstable();
        let (p50, p95) = (measured[30].0, measured[57].0);
        measured.sort_unstable_by_key(|r| r.1);
        let calls = measured[30].1;
        measured.sort_unstable_by_key(|r| r.2);
        println!("{n} {p50} {p95} {calls} {}", measured[30].2);
        assert!(ui.take_requests().is_empty());
        assert!(ui.complete(job.run().expect("first result")));
        let mut jobs = ui.take_requests();
        assert_eq!(jobs.len(), 1);
        assert!(ui.complete(
            jobs.pop()
                .expect("coalesced job")
                .run()
                .expect("last result")
        ));
        assert!(ui.take_requests().is_empty());
        drop(ui);
        let bytes = std::fs::read(copy).expect("read copy");
        let saved: serde_json::Value = serde_json::from_slice(&bytes).expect("valid workspace");
        let ids = saved["hidden_inline_thread_details"]
            .as_array()
            .expect("saved settings");
        assert_eq!(ids.len() as u64, n);
        assert_eq!(
            std::fs::read(&source).expect("source still available"),
            fixture
        );
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--pending-details") {
        return pending_details();
    }
    let directory = bruhs_os::temp::tempdir().expect("temporary workspace");
    let path = directory.path().join("source");
    println!("records operation p50_ns p95_ns p50_calls p50_bytes");
    for n in [100u64, 1000, 10000] {
        let total = usize::try_from(n).expect("fixture size");
        let archive: Vec<_> = (0..n)
            .map(|i| {
                serde_json::json!({
                    "thread": {
                        "id": format!("a{i}"),
                        "title": format!("History {i} café"),
                        "project_name": "Orchard",
                        "messages": [{"role": "assistant", "content": "One **answer** here."}]
                    },
                    "archived_at": 1750000000000_i64,
                    "draft": "Unsent note"
                })
            })
            .collect();
        let source = serde_json::to_vec(&serde_json::json!({
            "threads": [{"id":"active","title":"Visible","project_name":"Workshop","messages":[]}],
            "archived_threads": archive,
            "idle_settle_days": 0
        }))
        .expect("encode fixture");
        std::fs::write(&path, &source).expect("write fixture");
        let query = format!("cafe Orchard {}", n - 1);
        let mut results: [Vec<_>; 6] = std::array::from_fn(|_| Vec::with_capacity(45));
        for _ in 0..44 {
            let model = sample(
                || bruhs_peel::open_snapshot(&path).expect("load workspace"),
                &mut results[0],
            );
            let mut ui = Session::new(model, 1280., 900.);
            assert!(ui.input("settings", Input::Activate));
            assert!(sample(
                || ui.input("settings-archived", Input::Activate),
                &mut results[1]
            ));
            let rows =
                |ui: &Session<_>| match &ui.node("archive-list").expect("mounted list").control {
                    Control::List { rows, .. } => rows.items().len(),
                    _ => panic!("expected archived threads"),
                };
            assert_eq!(rows(&ui), total);
            let event = Input::Edit(query.clone());
            assert!(sample(
                || ui.input("archive-filter", event),
                &mut results[2]
            ));
            assert_eq!(rows(&ui), 1);
            let next = Input::Edit(format!("History {} Orchard cafe", n - 2));
            assert!(sample(|| ui.input("archive-filter", next), &mut results[3]));
            assert_eq!(rows(&ui), 1);
            assert!(sample(
                || ui.input("archive-filter", Input::Cancel),
                &mut results[4]
            ));
            assert_eq!(rows(&ui), total);
            assert!(sample(
                || ui.input("archive-list", Input::ContextMenu(n, "restore")),
                &mut results[5]
            ));
            assert_eq!(rows(&ui), total - 1);
        }
        for (op, m) in ["load", "open", "filter", "retarget", "clear", "restore"]
            .into_iter()
            .zip(results.iter_mut())
        {
            let m = &mut m[3..];
            m.sort_unstable();
            let (p50, c, b) = m[20];
            println!("{n} {op} {p50} {} {c} {b}", m[38].0);
        }
    }
}
