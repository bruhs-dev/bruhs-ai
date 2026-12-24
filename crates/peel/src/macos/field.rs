use super::*;
use objc2::ClassType;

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

const CELL_INSET: f64 = 2.;
const BORDER: f64 = 1.;

pub(super) fn text_frame(
    field: &NSTextField,
    size: NSSize,
    padding: u16,
    bordered: bool,
) -> NSRect {
    let border = if bordered { BORDER } else { 0. };
    let x = (f64::from(padding) + border - CELL_INSET).max(0.);
    let height = field.intrinsicContentSize().height.min(size.height);
    let y = field.font().map_or((size.height - height) / 2., |font| {
        let above = style::centered_baseline(&font, size.height, style::scale(field))
            - font.ascender().round();
        size.height - height - above
    });
    NSRect::new(
        NSPoint::new(x, y),
        NSSize::new((size.width - 2. * x).max(0.), height),
    )
}

macro_rules! text_field {
    ($name:ident, $parent:ty, $class:literal) => {
        define_class!(
            // SAFETY: The subclass has no ivars and calls each inherited method once.
            #[unsafe(super=$parent)]
            #[thread_kind=MainThreadOnly]
            #[name=$class]
            struct $name;
            impl $name {
                #[unsafe(method(becomeFirstResponder))]
                fn focus(&self) -> bool {
                    self.setUsesSingleLineMode(true);
                    // SAFETY: AppKit asks this mounted field on the main thread.
                    let accepted: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
                    single_line_only_while_editing(self);
                    accepted
                }

                #[unsafe(method(selectText:))]
                fn select(&self, sender: Option<&AnyObject>) {
                    // SAFETY: The superclass receives the unmodified sender.
                    unsafe { let _: () = msg_send![super(self), selectText: sender]; }
                    single_line_only_while_editing(self);
                }

                #[unsafe(method(textDidEndEditing:))]
                fn ended(&self, note: &NSNotification) {
                    // SAFETY: The superclass receives the unmodified notification.
                    unsafe { let _: () = msg_send![super(self), textDidEndEditing: note]; }
                    single_line_only_while_editing(self);
                }

                #[unsafe(method(abortEditing))]
                fn abort(&self) -> bool {
                    // SAFETY: The superclass ends its own editing session.
                    let aborted: bool = unsafe { msg_send![super(self), abortEditing] };
                    single_line_only_while_editing(self);
                    aborted
                }
            }
        );
    };
}

text_field!(Plain, NSTextField, "PeelTextField");
text_field!(Secure, NSSecureTextField, "PeelSecureTextField");

fn single_line_only_while_editing(field: &NSTextField) {
    let editing = field.currentEditor().is_some();
    if field.usesSingleLineMode() == editing {
        return;
    }
    field.setUsesSingleLineMode(editing);
    if let Some(cell) = field.cell() {
        cell.setWraps(false);
        cell.setScrollable(true);
    }
}

pub(super) fn make(mtm: MainThreadMarker, secure: bool) -> Retained<NSTextField> {
    let field: Retained<NSTextField> = if secure {
        // SAFETY: Secure adds no ivars to the class whose initializer runs here.
        let field: Retained<Secure> = unsafe { msg_send![Secure::alloc(mtm), init] };
        Retained::into_super(Retained::into_super(field))
    } else {
        // SAFETY: Plain adds no ivars to the class whose factory method runs here.
        let field: Retained<Plain> =
            unsafe { msg_send![Plain::class(), textFieldWithString: &*NSString::new()] };
        Retained::into_super(field)
    };
    field.setUsesSingleLineMode(true);
    single_line_only_while_editing(&field);
    field
}
