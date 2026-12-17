use objc2::{define_class, msg_send, rc::Retained, runtime::ProtocolObject, MainThreadOnly};
use objc2_app_kit::{NSLayoutManager, NSLayoutManagerDelegate, NSTextContainer, NSTextView};
use objc2_foundation::{NSObject, NSObjectProtocol, NSRange, NSRect};
use std::{
    cell::{Cell, RefCell},
    ptr::NonNull,
    time::Instant,
};

thread_local! {
    static PROBE: RefCell<Option<Retained<Probe>>> = const {RefCell::new(None)};
    static START: Cell<Option<Instant>> = const {Cell::new(None)};
    static LINES: Cell<usize> = const {Cell::new(0)};
}

define_class!(
    // SAFETY: This window's text system runs only on the main thread.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name = "PeelLineProbe"]
    struct Probe;

    // SAFETY: Probe inherits NSObject's methods.
    unsafe impl NSObjectProtocol for Probe {}
    // SAFETY: Match the delegate's ABI. Leave all proposed values untouched.
    unsafe impl NSLayoutManagerDelegate for Probe {
        #[unsafe(method(layoutManager:shouldSetLineFragmentRect:lineFragmentUsedRect:baselineOffset:inTextContainer:forGlyphRange:))]
        unsafe fn line(
            &self,
            _manager: &NSLayoutManager,
            _rect: NonNull<NSRect>,
            _used: NonNull<NSRect>,
            _baseline: NonNull<f64>,
            _container: &NSTextContainer,
            _glyphs: NSRange,
        ) -> bool {
            LINES.set(LINES.get() + 1);
            false
        }
    }
);

pub fn install(view: &NSTextView) {
    // SAFETY: The mounted text view owns this manager on the main thread.
    let manager = unsafe { view.layoutManager().expect("document layout") };
    PROBE.with_borrow_mut(|slot| {
        let probe = slot.get_or_insert_with(|| {
            // SAFETY: Probe inherits NSObject's designated initializer.
            unsafe { msg_send![Probe::alloc(view.mtm()), init] }
        });
        if manager.delegate().is_none() {
            manager.setDelegate(Some(ProtocolObject::from_ref(&**probe)));
        }
    });
}

pub fn start() {
    LINES.set(0);
    START.set(Some(Instant::now()));
}

pub fn finish(index: usize, count: usize, sample: usize, follow: bool) {
    let Some(start) = START.take() else { return };
    let us = start.elapsed().as_secs_f64() * 1e6;
    let phase = [
        "initial", "token", "tool", "output", "resize", "result", "done",
    ][index - 1];
    println!(
        "REPLY {}",
        serde_json::json!({
            "renderer":if follow {"appkit-follow"}else{"appkit-reader"},"us":us,
            "count":count,"sample":sample,"phase":phase,"lines":LINES.get()
        })
    );
}
