use super::*;

define_class!(
    // SAFETY: The frame owns one text field and forwards every press inside it to that field.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelFieldFrame"]
    pub(super) struct Frame;
    impl Frame {
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: NSView hit testing uses the original superview coordinate space.
            let hit: Option<Retained<NSView>> = unsafe { msg_send![super(self), hitTest: point] };
            match hit {
                Some(hit) if *hit == **self => self.subviews().firstObject(),
                other => other,
            }
        }

        #[unsafe(method(resetCursorRects))]
        fn cursors(&self) {
            self.addCursorRect_cursor(self.bounds(), &objc2_app_kit::NSCursor::IBeamCursor());
        }
    }
);

impl Frame {
    pub(super) fn make(field: &NSTextField) -> Retained<NSView> {
        let mtm = field.mtm();
        // SAFETY: Frame has no ivars and inherits NSView's designated initializer.
        let frame: Retained<Self> =
            unsafe { msg_send![Self::alloc(mtm), initWithFrame: NSRect::default()] };
        frame.setWantsLayer(true);
        field.setBezeled(false);
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::Exterior);
        frame.addSubview(field);
        Retained::into_super(frame)
    }
}

pub(super) fn text_frame(field: &NSTextField, size: NSSize, padding: u16) -> NSRect {
    let x = f64::from(padding);
    let height = field.intrinsicContentSize().height.min(size.height);
    NSRect::new(
        NSPoint::new(x, (size.height - height) / 2.),
        NSSize::new((size.width - 2. * x).max(0.), height),
    )
}
