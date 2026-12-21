//! Path-based UIKit canvases. Tap gestures coexist with scrolling. Text and
//! images remain native controls outside this painter.
use super::{send, Event};
use crate::{DrawEvent, DrawItem, Drawing, Key};
use objc2::{define_class, msg_send, rc::Retained, sel, DefinedClass, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_foundation::{MainThreadMarker, NSString};
use objc2_ui_kit::*;
use std::cell::RefCell;

pub(super) struct State {
    key: Key,
    drawing: RefCell<Option<Drawing>>,
}

define_class!(
    // SAFETY: UIKit invokes these UIView callbacks on the main thread. The
    // gesture recognizer is owned by the view and targets that same view.
    #[unsafe(super=UIView)]
    #[name="PeelDrawing"]
    #[ivars=State]
    pub(super) struct Canvas;
    impl Canvas {
        #[unsafe(method(drawRect:))]
        fn paint(&self, _dirty:CGRect) {
            if let Some(drawing) = self.ivars().drawing.borrow().as_ref() {
                for item in drawing.items.iter() {
                    paint_path(item);
                }
            }
        }

        #[unsafe(method(peelTap:))]
        fn tap(&self, gesture:&UITapGestureRecognizer) {
            let CGPoint{x,y}=gesture.locationInView(Some(self));
            self.emit(DrawEvent::Press{x,y,shift:false,pan:false,clicks:1});
        }

        #[unsafe(method(accessibilityIncrement))]
        fn increment(&self) {
            self.adjust("right");
        }

        #[unsafe(method(accessibilityDecrement))]
        fn decrement(&self) {
            self.adjust("left");
        }
    }
);

impl Canvas {
    fn adjust(&self, key: &str) {
        if self.accessibilityValue(self.mtm()).is_some() {
            self.emit(DrawEvent::Key {
                key: key.into(),
                primary: false,
                shift: false,
            });
        }
    }

    pub(super) fn new_view(mtm: MainThreadMarker, key: Key) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State {
            key,
            drawing: RefCell::default(),
        });
        // SAFETY: Canvas inherits UIView's initializer and implements peelTap:.
        let (view, tap) = unsafe {
            let view: Retained<Self> = msg_send![super(this), init];
            let tap = UITapGestureRecognizer::initWithTarget_action(
                UITapGestureRecognizer::alloc(mtm),
                Some(&view),
                Some(sel!(peelTap:)),
            );
            (view, tap)
        };
        view.setClipsToBounds(true);
        view.addGestureRecognizer(&tap);
        view
    }

    fn emit(&self, event: DrawEvent) {
        if self.window().is_some() {
            send(Event::Drawing(self.ivars().key, event));
        }
    }

    pub(super) fn sync(&self, drawing: &Drawing, name: &str, value: Option<&str>) {
        let mtm = self.mtm();
        self.setIsAccessibilityElement(!name.is_empty(), mtm);
        let adjustable = value.is_some();
        // SAFETY: UIKit's accessibility traits are process-lifetime constants.
        let (image, adjust) =
            unsafe { (UIAccessibilityTraitImage, UIAccessibilityTraitAdjustable) };
        self.setAccessibilityTraits(if adjustable { image | adjust } else { image }, mtm);
        let value = value.map(NSString::from_str);
        self.setAccessibilityValue(value.as_deref(), mtm);
        self.setBackgroundColor(Some(&color(drawing.background)));
        let mut previous = self.ivars().drawing.borrow_mut();
        if previous
            .as_ref()
            .is_none_or(|old| !old.same_snapshot(drawing))
        {
            *previous = Some(drawing.clone());
            self.setNeedsDisplay();
        }
    }
}

fn color([r, g, b, a]: [u8; 4]) -> Retained<UIColor> {
    UIColor::colorWithRed_green_blue_alpha(
        f64::from(r) / 255.,
        f64::from(g) / 255.,
        f64::from(b) / 255.,
        f64::from(a) / 255.,
    )
}

fn paint_path(item: &DrawItem) {
    let DrawItem::Path {
        points,
        closed,
        fill,
        stroke,
    } = item
    else {
        return;
    };
    let Some((&(x, y), rest)) = points.split_first() else {
        return;
    };
    if points.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return;
    }
    let path = UIBezierPath::bezierPath();
    path.moveToPoint(CGPoint::new(x, y));
    for &(x, y) in rest {
        path.addLineToPoint(CGPoint::new(x, y));
    }
    if *closed {
        path.closePath();
    }
    if let Some(fill) = fill {
        color(*fill).setFill();
        path.fill();
    }
    if let Some((stroke, width)) = stroke.filter(|(_, w)| w.is_finite() && *w > 0.) {
        color(stroke).setStroke();
        path.setLineWidth(width);
        path.stroke();
    }
}
