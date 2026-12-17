use peel::{button, column, label, App, Context, Key, Session, View};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};

struct Counter;
static CALLS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
#[global_allocator]
static ALLOCATOR: Counter = Counter;

// SAFETY: Forward each operation unchanged. Atomic counters never allocate.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size(), Relaxed);
        // SAFETY: Forward the caller's layout.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: Forward the matching pointer and layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

struct Writer {
    eager: bool,
    edits: Vec<(String, String)>,
    prepared: usize,
    accepted: usize,
}

impl App for Writer {
    type Action = ();
    fn update(&mut self, (): (), cx: &mut Context<()>) {
        let mut prepare = || {
            self.prepared += 1;
            let snapshot = self.edits.clone();
            move || {
                black_box(snapshot);
            }
        };
        self.accepted += usize::from(if self.eager {
            cx.submit("save", prepare())
        } else {
            cx.submit_with("save", prepare)
        });
    }

    fn view(&self) -> View<()> {
        button("save", "Save", ())
    }
}

fn backpressure(eager: bool) {
    println!("case,pending_edits,p50_ns,p95_ns,allocations_per_step,bytes_per_step");
    for n in [100, 1000, 10000] {
        let mut ui = Session::new(
            Writer {
                eager,
                edits: (0..n)
                    .map(|i| (format!("id-{i}"), format!("Updated title {i}")))
                    .collect(),
                prepared: 0,
                accepted: 0,
            },
            720.,
            900.,
        );
        ui.dispatch(());
        let pending = ui.take_requests().pop().expect("initial save");
        sample(if eager { "eager" } else { "busy" }, n, || ui.dispatch(()));
        assert_eq!(ui.model().accepted, 1);
        if !eager {
            assert_eq!(ui.model().prepared, 1, "prepared a busy submission");
        }
        let done = pending.run().expect("save completed");
        ui.dispatch(());
        if !eager {
            assert_eq!(ui.model().prepared, 1);
        }
        assert!(ui.complete(done));
        assert_eq!(ui.model().accepted, 2);
        if !eager {
            assert_eq!(ui.model().prepared, 2);
        }
    }
}

struct Screen {
    keys: Vec<Key>,
    on: bool,
}
impl App for Screen {
    type Action = ();
    fn update(&mut self, (): (), _: &mut Context<()>) {
        self.on = !self.on;
    }
    fn view(&self) -> View<()> {
        column(self.keys.iter().enumerate().map(|(i, &key)| {
            if i == 0 {
                button(key, if self.on { "Pause" } else { "Start" }, ())
            } else {
                label(key, "Saved reply")
            }
        }))
    }
}

fn sample(case: &str, n: usize, mut step: impl FnMut()) {
    for _ in 0..5 {
        step();
    }
    const SAMPLES: usize = 61;
    let mut elapsed = [0; SAMPLES];
    let calls = CALLS.load(Relaxed);
    let bytes = BYTES.load(Relaxed);
    for t in &mut elapsed {
        let start = Instant::now();
        step();
        *t = start.elapsed().as_nanos();
    }
    let calls = CALLS.load(Relaxed) - calls;
    let bytes = BYTES.load(Relaxed) - bytes;
    assert!(
        match case {
            "busy" => calls == 0,
            "eager" => calls > SAMPLES,
            _ => calls <= SAMPLES,
        },
        "{case} made {calls} allocations for {SAMPLES} steps at size {n}"
    );
    elapsed.sort_unstable();
    println!(
        "{case},{n},{},{},{},{}",
        elapsed[SAMPLES / 2],
        elapsed[(SAMPLES * 95).div_ceil(100) - 1],
        calls / SAMPLES,
        bytes / SAMPLES
    );
}

#[test]
fn commit_and_busy_submission_allocation_budgets() {
    main();
    backpressure(false);
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--busy") => return backpressure(false),
        Some("--busy-eager") => return backpressure(true),
        _ => {}
    }
    println!("case,controls,p50_ns,p95_ns,allocations_per_step,bytes_per_step");
    for n in [8, 32, 128, 512, 2048] {
        let keys: Vec<Key> = (0..n).map(|i| &*format!("item-{i:04}").leak()).collect();
        let mut ui = Session::new(
            Screen {
                keys: keys.clone(),
                on: false,
            },
            720.,
            900.,
        );
        assert_eq!(ui.nodes().len(), n);
        sample("commit", n, || {
            ui.dispatch(());
            black_box(ui.nodes());
        });
        sample("retain", n, || {
            for key in &keys {
                black_box(ui.node(black_box(key)).expect("mounted"));
            }
        });
        assert_eq!(ui.nodes()[0].control.name(), "Start");
    }
}
