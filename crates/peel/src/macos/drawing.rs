mod hybrid;
use super::{send, Event};
use crate::{DrawEvent, DrawItem, Drawing, Font, Key, Rect};
use objc2::{define_class, msg_send, rc::Retained, AllocAnyThread, DefinedClass, MainThreadOnly};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSAffineTransform, NSData, NSMutableAttributedString, NSPoint, NSRange,
    NSRect, NSSize, NSString,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

pub(super) struct State {
    key: Key,
    adjustable: Cell<bool>,
    font: Cell<Font>,
    current: RefCell<Option<Drawing>>,
    gpu: RefCell<Option<hybrid::Compositor>>,
    images: RefCell<HashMap<*const u8, Retained<NSImage>>>,
}

define_class!(
    // SAFETY: AppKit calls the NSView selectors on the main thread. State lives with the view.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelDrawing"]
    #[ivars=State]
    pub(super) struct Canvas;
    impl Canvas {
        #[unsafe(method(isFlipped))]
        fn flipped(&self)->bool {true}
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self)->bool {true}
        #[unsafe(method(becomeFirstResponder))]
        fn focus(&self)->bool {
            // SAFETY: Forward the inherited responder selector exactly once.
            let accepted:bool=unsafe { msg_send![super(self),becomeFirstResponder] };
            if accepted {self.show_focus(true);}
            accepted
        }
        #[unsafe(method(resignFirstResponder))]
        fn blur(&self)->bool {
            // SAFETY: Forward the inherited responder selector exactly once.
            let accepted:bool=unsafe { msg_send![super(self),resignFirstResponder] };
            if accepted {self.show_focus(false);}
            accepted
        }
        #[unsafe(method(accessibilityPerformIncrement))]
        fn increment(&self)->bool {self.step("right")}
        #[unsafe(method(accessibilityPerformDecrement))]
        fn decrement(&self)->bool {self.step("left")}
        #[unsafe(method(mouseDown:))]
        fn down(&self,event:&NSEvent){self.press(event,false);}
        #[unsafe(method(otherMouseDown:))]
        fn pan(&self,event:&NSEvent){self.press(event,true);}
        #[unsafe(method(mouseDragged:))]
        fn drag(&self,event:&NSEvent){self.track(event,false);}
        #[unsafe(method(otherMouseDragged:))]
        fn pan_drag(&self,event:&NSEvent){self.track(event,false);}
        #[unsafe(method(mouseUp:))]
        fn up(&self,event:&NSEvent){self.track(event,true);}
        #[unsafe(method(otherMouseUp:))]
        fn pan_up(&self,event:&NSEvent){self.track(event,true);}
        #[unsafe(method(scrollWheel:))]
        fn wheel(&self,event:&NSEvent){
            let point=self.point(event);
            let factor=if event.hasPreciseScrollingDeltas(){1.}else{40.};
            self.emit(DrawEvent::Scroll{x:point.x,y:point.y,dx:event.scrollingDeltaX()*factor,dy:event.scrollingDeltaY()*factor,zoom:event.modifierFlags().intersects(NSEventModifierFlags::Command|NSEventModifierFlags::Control)});
        }
        #[unsafe(method(peelResumeDrawing:))]
        fn resume_drawing(&self,_sender:Option<&objc2::runtime::AnyObject>){
            let needed=self.ivars().gpu.borrow_mut().as_mut().is_some_and(hybrid::Compositor::wake);
            if needed && self.window().is_some() {
                self.setNeedsDisplay(true);
            }
        }
        #[unsafe(method(drawRect:))]
        fn paint(&self,_dirty:NSRect){
            if let Some(data)=self.ivars().current.borrow().as_ref(){
                let mut gpu=self.ivars().gpu.borrow_mut();
                if let Some(surface)=gpu.as_mut(){
                    if surface.paint(self,data){return;}
                    gpu.take();
                }
                NSGraphicsContext::saveGraphicsState_class();
                NSBezierPath::clipRect(self.bounds());
                color(data.background).setFill();
                NSBezierPath::fillRect(self.bounds());
                for item in data.items.iter(){ self.render(item); }
                NSGraphicsContext::restoreGraphicsState_class();
            }
        }
    }
);

fn color([r, g, b, a]: [u8; 4]) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(r) / 255.,
        f64::from(g) / 255.,
        f64::from(b) / 255.,
        f64::from(a) / 255.,
    )
}
fn rotated(bounds: &Rect, angle: f64, paint: impl FnOnce(NSRect)) {
    if ![bounds.x, bounds.y, bounds.width, bounds.height, angle]
        .into_iter()
        .all(f64::is_finite)
    {
        return;
    }
    let mut origin = NSPoint::new(bounds.x, bounds.y);
    if angle != 0. {
        NSGraphicsContext::saveGraphicsState_class();
        let transform = NSAffineTransform::transform();
        let x = bounds.width / 2.;
        let y = bounds.height / 2.;
        transform.translateXBy_yBy(bounds.x + x, bounds.y + y);
        transform.rotateByRadians(angle);
        transform.concat();
        origin = NSPoint::new(-x, -y);
    }
    paint(NSRect::new(
        origin,
        NSSize::new(bounds.width, bounds.height),
    ));
    if angle != 0. {
        NSGraphicsContext::restoreGraphicsState_class();
    }
}

impl Canvas {
    pub(super) fn make(mtm: MainThreadMarker, key: Key) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State {
            key,
            adjustable: Cell::new(false),
            font: Cell::default(),
            current: RefCell::default(),
            gpu: RefCell::new(hybrid::Compositor::requested()),
            images: RefCell::default(),
        });
        // SAFETY: The allocated NSView has initialized ivars and uses the inherited initializer.
        let view: Retained<Self> = unsafe { msg_send![super(this), init] };
        view.setAccessibilityElement(true);
        view.setWantsLayer(true);
        view
    }
    fn show_focus(&self, visible: bool) {
        if self.ivars().adjustable.get() {
            if let Some(layer) = self.layer() {
                layer.setBorderColor(Some(&NSColor::keyboardFocusIndicatorColor().CGColor()));
                layer.setBorderWidth(if visible { 2. } else { 0. });
            }
        }
    }
    pub(super) fn adjustable(&self, value: Option<&str>) {
        if value.is_none() {
            self.show_focus(false);
        }
        if !self.ivars().adjustable.replace(value.is_some()) && value.is_none() {
            return;
        }
        let value = value.map(NSString::from_str);
        self.setAccessibilityValueDescription(value.as_deref());
        // SAFETY: AppKit owns the immutable slider role and retains the supplied NSString.
        unsafe {
            self.setAccessibilityRole(value.as_ref().map(|_| NSAccessibilitySliderRole));
            self.setAccessibilityValue(value.as_deref().map(|s| s.as_ref()));
        }
    }
    fn step(&self, key: &str) -> bool {
        self.ivars().adjustable.get()
            && self.emit(DrawEvent::Key {
                primary: false,
                shift: false,
                key: key.into(),
            })
    }
    pub(super) fn sync(&self, data: &Drawing, font: Font) {
        if self.ivars().font.replace(font) != font {
            if let Some(gpu) = self.ivars().gpu.borrow_mut().as_mut() {
                gpu.set_font(font);
            }
            self.setNeedsDisplay(true);
        }
        let mut state = self.ivars().current.borrow_mut();
        if state.as_ref().is_some_and(|s| s.same_snapshot(data)) {
            return;
        }
        let mut images = self.ivars().images.borrow_mut();
        if !images.is_empty() {
            let keep = data.image_keys();
            images.retain(|key, _| keep.contains(key));
        }
        *state = Some(data.clone());
        self.setNeedsDisplay(true);
    }
    fn defer_display(&self, delay: std::time::Duration) {
        use objc2_foundation::NSObjectNSDelayedPerforming;
        // SAFETY: The main run loop retains this target until its one-argument callback, which accepts nil.
        unsafe {
            self.performSelector_withObject_afterDelay(
                objc2::sel!(peelResumeDrawing:),
                None,
                delay.as_secs_f64(),
            )
        };
    }
    fn track(&self, event: &NSEvent, release: bool) {
        let NSPoint { x, y } = self.point(event);
        self.emit(if release {
            DrawEvent::Release { x, y }
        } else {
            DrawEvent::Drag { x, y }
        });
    }
    fn point(&self, event: &NSEvent) -> NSPoint {
        self.convertPoint_fromView(event.locationInWindow(), None)
    }
    fn press(&self, event: &NSEvent, pan: bool) {
        if let Some(window) = self.window() {
            window.makeFirstResponder(Some(self));
        }
        let p = self.point(event);
        self.emit(DrawEvent::Press {
            x: p.x,
            y: p.y,
            shift: event.modifierFlags().contains(NSEventModifierFlags::Shift),
            pan,
            clicks: u32::try_from(event.clickCount()).unwrap_or(1),
        });
    }
    fn emit(&self, event: DrawEvent) -> bool {
        self.window().is_some() && send(Event::Drawing(self.ivars().key, event))
    }
    pub(super) fn key(&self, event: &NSEvent) -> bool {
        let flags = event.modifierFlags();
        let primary =
            flags.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control);
        let key = match event.keyCode() {
            53 => "escape".into(),
            36 | 76 => "enter".into(),
            51 => "backspace".into(),
            117 => "delete".into(),
            48 => "tab".into(),
            115 if self.ivars().adjustable.get() => "home".into(),
            119 if self.ivars().adjustable.get() => "end".into(),
            123 => "left".into(),
            124 => "right".into(),
            125 => "down".into(),
            126 => "up".into(),
            _ => {
                let Some(value) = event.charactersIgnoringModifiers() else {
                    return false;
                };
                let value = value.to_string().to_lowercase();
                if value.chars().count() != 1 || value.chars().any(char::is_control) {
                    return false;
                }
                value
            }
        };
        self.emit(DrawEvent::Key {
            key,
            primary,
            shift: flags.contains(NSEventModifierFlags::Shift),
        })
    }
    fn render(&self, item: &DrawItem) {
        match item {
            DrawItem::Path {
                points,
                closed,
                fill,
                stroke,
            } => {
                let Some(&(x, y)) = points.first() else {
                    return;
                };
                if !points.iter().all(|(x, y)| x.is_finite() && y.is_finite()) {
                    return;
                }
                let path = NSBezierPath::bezierPath();
                path.moveToPoint(NSPoint::new(x, y));
                for &(x, y) in &points[1..] {
                    path.lineToPoint(NSPoint::new(x, y));
                }
                if *closed {
                    path.closePath();
                }
                if let Some(fill) = fill {
                    color(*fill).setFill();
                    path.fill();
                }
                if let Some((ink, width)) = stroke.filter(|(_, w)| w.is_finite() && *w > 0.) {
                    color(ink).setStroke();
                    path.setLineWidth(width);
                    path.stroke();
                }
            }
            DrawItem::Image {
                bounds,
                rotation,
                bytes,
            } => {
                let mut images = self.ivars().images.borrow_mut();
                let image = match images.entry(bytes.as_ptr()) {
                    std::collections::hash_map::Entry::Occupied(v) => v.into_mut(),
                    std::collections::hash_map::Entry::Vacant(v) => {
                        let Some(image) =
                            NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(bytes))
                        else {
                            return;
                        };
                        v.insert(image)
                    }
                };
                rotated(bounds, *rotation, |rect| {
                    // SAFETY: Drawing takes place within the active flipped NSView context.
                    unsafe {
                        image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                            rect,
                            NSRect::default(),
                            NSCompositingOperation::SourceOver,
                            1.,
                            true,
                            None,
                        );
                    }
                });
            }
            DrawItem::Text {
                bounds,
                rotation,
                text,
                color: ink,
                size,
                centered,
            } => {
                if text.is_empty() || !size.is_finite() || *size <= 0. {
                    return;
                }
                let s = label(text, *size, *ink, self.ivars().font.get());
                let extent = s.size();
                rotated(bounds, *rotation, |rect| {
                    s.drawAtPoint(NSPoint::new(
                        rect.origin.x
                            + if *centered {
                                (rect.size.width - extent.width) / 2.
                            } else {
                                0.
                            },
                        rect.origin.y + (rect.size.height - extent.height) / 2.,
                    ))
                });
            }
        }
    }
}

fn drawing_font(font: Font, size: f64) -> Retained<NSFont> {
    match font {
        Font::System => NSFont::systemFontOfSize(size),
        Font::Bold => NSFont::boldSystemFontOfSize(size),
        Font::Monospace => NSFont::monospacedSystemFontOfSize_weight(size, 0.),
        _ => {
            let face = super::style::font(crate::TextStyle {
                font,
                ..Default::default()
            });
            NSFont::fontWithDescriptor_size(&face.fontDescriptor(), size)
                .unwrap_or_else(|| NSFont::systemFontOfSize(size))
        }
    }
}
fn label(text: &str, size: f64, ink: [u8; 4], font: Font) -> Retained<NSMutableAttributedString> {
    let s = NSMutableAttributedString::initWithString(
        NSMutableAttributedString::alloc(),
        &NSString::from_str(text),
    );
    let range = NSRange::new(0, s.length());
    // SAFETY: The font and color attributes cover the full UTF-16 string.
    unsafe {
        s.addAttribute_value_range(NSFontAttributeName, &drawing_font(font, size), range);
        s.addAttribute_value_range(NSForegroundColorAttributeName, &color(ink), range);
    }
    s
}
