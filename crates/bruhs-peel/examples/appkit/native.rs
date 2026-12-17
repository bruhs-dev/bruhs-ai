use super::mac::{control, test_window};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{define_class, msg_send, rc::Retained, sel, MainThreadOnly};
use objc2_app_kit::{
    NSControlTextDidChangeNotification, NSControlTextEditingDelegate, NSTableView, NSTextField,
    NSWindow,
};
use objc2_foundation::{NSNotification, NSObject, NSRunLoop, NSRunLoopCommonModes, NSString};
use objc2_quartz_core::CADisplayLink;
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    path::Path,
    time::{Duration, Instant},
};

#[path = "../../../../bench/peel/clock.rs"]
mod clock;
use clock::CpuClock;

const ACTIONS: [(&str, &str); 3] = [
    ("search-hit", "quartz"),
    ("search-miss", "no-native-title-matches-this-query"),
    ("clear-search", ""),
];

struct Probe {
    window: Retained<NSWindow>,
    table: Retained<NSTableView>,
    field: Retained<NSTextField>,
    rows: isize,
    samples: usize,
    warmups: usize,
    step: usize,
    frames: u8,
    start: Option<(Instant, CpuClock, f64, u128)>,
    results: Vec<Value>,
}

pub(super) fn search(field: &NSTextField, query: &str) {
    field.setStringValue(&NSString::from_str(query));
    let delegate = field.delegate().expect("mounted filter");
    // SAFETY: This fixture owns the field and its delegate implements
    // controlTextDidChange:. The notification's source is that field.
    let note = unsafe {
        NSNotification::notificationWithName_object(NSControlTextDidChangeNotification, Some(field))
    };
    delegate.controlTextDidChange(&note);
}

impl Probe {
    fn action(&self) -> (&'static str, &'static str) {
        ACTIONS[self.step / (self.warmups + self.samples)]
    }

    fn prepare(&mut self) {
        search(&self.field, "");
        assert_eq!(self.table.numberOfRows(), self.rows);
        assert_eq!(self.table.selectedRow(), 0);
        if self.action().1.is_empty() {
            search(&self.field, "quartz");
            assert_eq!(self.table.numberOfRows(), 1);
        }
        self.frames = 2;
    }

    fn begin(&mut self) {
        assert!(self.window.isKeyWindow(), "Peel fixture lost focus");
        let query = self.action().1;
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("epoch")
            .as_nanos();
        let start = Instant::now();
        let cpu = CpuClock::read();
        search(&self.field, query);
        let dispatch = start.elapsed().as_secs_f64() * 1000.;
        self.start = Some((start, cpu, dispatch, epoch));
        self.frames = 2;
    }

    fn frame(&mut self, link: &CADisplayLink) {
        if self.frames == 0 {
            return;
        }
        self.frames -= 1;
        if self.frames != 0 {
            return;
        }
        let Some((start, cpu, dispatch, epoch)) = self.start.take() else {
            let delay = DispatchTime::try_from(Duration::from_millis(2)).expect("timer");
            DispatchQueue::main()
                .after(delay, || with_probe(Probe::begin))
                .expect("schedule input");
            return;
        };
        let wall = start.elapsed().as_secs_f64() * 1000.;
        let end = CpuClock::read();
        let (action, query) = self.action();
        assert!(self.window.isKeyWindow(), "Peel fixture lost focus");
        assert_eq!(self.field.stringValue().to_string(), query);
        let rows = self.table.numberOfRows();
        assert_eq!(
            rows,
            match query {
                "" => self.rows,
                "quartz" => 1,
                _ => 0,
            }
        );
        if rows == 0 {
            let hint = control(&self.window, "no-matches")
                .downcast::<NSTextField>()
                .expect("empty state");
            assert_eq!(hint.stringValue().to_string(), "No threads match.");
        } else {
            assert_eq!(
                self.table.selectedRow(),
                if query.is_empty() { 0 } else { -1 }
            );
        }
        let i = self.step % (self.samples + self.warmups);
        let size = self.window.contentView().expect("content").bounds().size;
        self.results.push(
            json!({"action":action,"iteration":i,"warmup":i<self.warmups,
            "unix_start_ns":epoch,"dispatch_ms":dispatch,"handler_to_following_callback_ms":wall,"cpu":end.since(&cpu),
            "rows":rows,"viewport_width":size.width,"viewport_height":size.height,
            "scale_factor":self.window.backingScaleFactor()}),
        );
        self.step += 1;
        if self.step == ACTIONS.len() * (self.samples + self.warmups) {
            link.invalidate();
            println!(
                "PEEL_NATIVE_RESULT {}",
                json!({"threads":self.rows,"rows":self.results})
            );
            std::process::exit(0);
        }
        self.prepare();
    }
}

thread_local! {
    static RUN: RefCell<Option<Probe>> = const { RefCell::new(None) };
}
fn with_probe(f: impl FnOnce(&mut Probe)) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        RUN.with_borrow_mut(|p| f(p.as_mut().expect("active probe")));
    }))
    .is_err()
    {
        std::process::exit(1);
    }
}

define_class!(
    // SAFETY: The display link targets this object on the main run loop.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelBenchmarkFrame"]
    struct Driver;
    impl Driver {
        #[unsafe(method(tick:))]
        fn tick(&self, link:&CADisplayLink) {
            with_probe(|p| p.frame(link));
        }
    }
);

pub(super) fn run(path: &Path, samples: usize, warmups: usize) -> std::io::Result<()> {
    assert!((1..=100).contains(&samples) && warmups <= 10);
    let model = bruhs_peel::open_snapshot(path)?;
    DispatchQueue::main().exec_async(move || {
        let window = test_window();
        let table = control(&window, "threads")
            .downcast::<NSTableView>()
            .expect("table");
        let field = control(&window, "filter")
            .downcast::<NSTextField>()
            .expect("filter");
        let rows = table.numberOfRows();
        // SAFETY: NSObject's inherited init constructs the empty driver.
        let driver: Retained<Driver> = unsafe { msg_send![Driver::alloc(window.mtm()), init] };
        // SAFETY: The link retains a driver with the tick: signature above.
        // It is scheduled on the main thread and invalidated after the run.
        unsafe {
            let link = window.displayLinkWithTarget_selector(&driver, sel!(tick:));
            link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes);
        }
        RUN.with_borrow_mut(|p| {
            *p = Some(Probe {
                window,
                table,
                field,
                rows,
                samples,
                warmups,
                step: 0,
                frames: 0,
                start: None,
                results: Vec::with_capacity(ACTIONS.len() * (samples + warmups)),
            })
        });
        with_probe(Probe::prepare);
    });
    peel::run("Peel checks", 1280, 900, model)
}
