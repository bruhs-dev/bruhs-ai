use super::*;
use crate::reference::{accessibility::Button, Renderer, Tile};
use objc2::{runtime::AnyObject, AllocAnyThread};
use objc2_foundation::NSArray;
use std::{cell::Cell, ptr::NonNull};

pub(super) struct Buttons {
    renderer: Renderer,
    press: Rc<dyn Fn(Key) -> bool>,
}

pub(super) struct State {
    element: Retained<Button>,
    images: RefCell<Images>,
    tab_stop: Cell<bool>,
    focused: Cell<bool>,
    tracking: Cell<bool>,
    pressed: Cell<bool>,
}

struct Images {
    normal: Retained<NSBitmapImageRep>,
    focus: Retained<NSBitmapImageRep>,
    scale: f64,
}

fn bitmap(tile: Tile<'_>) -> Option<Retained<NSBitmapImageRep>> {
    let stride = isize::try_from(tile.width).ok()?.checked_mul(4)?;
    // SAFETY: AppKit allocates one interleaved premultiplied RGBA plane of the requested size.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(),
            isize::try_from(tile.width).ok()?, isize::try_from(tile.height).ok()?,
            8, 4, true, false, NSDeviceRGBColorSpace, stride, 32,
        )
    }?;
    if rep.bytesPerRow() != stride
        || tile.pixels.len() != usize::try_from(rep.bytesPerPlane()).ok()?
    {
        return None;
    }
    let dest = NonNull::new(rep.bitmapData())?;
    // SAFETY: The fresh plane has the same length and stride as the non-overlapping tile.
    unsafe {
        dest.as_ptr()
            .copy_from_nonoverlapping(tile.pixels.as_ptr(), tile.pixels.len())
    }
    rep.bitmapImageRepByRetaggingWithColorSpace(&NSColorSpace::sRGBColorSpace())
}

define_class!(
    // SAFETY: AppKit calls the NSView overrides on the main thread. The
    // immutable bitmaps and accessibility child live in the view's ivars.
    #[unsafe(super = NSView)]
    #[thread_kind = MainThreadOnly]
    #[name = "PeelButtonSurface"]
    #[ivars = State]
    pub(super) struct Surface;

    impl Surface {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let state = self.ivars();
            let images = state.images.borrow();
            let image = if state.focused.get() || state.pressed.get() {
                &images.focus
            } else {
                &images.normal
            };
            // SAFETY: AppKit provided the graphics context. No untyped hints are supplied.
            unsafe {
                image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                    self.bounds(),
                    NSRect::new(NSPoint::default(), image.size()),
                    NSCompositingOperation::SourceOver,
                    1.,
                    false,
                    None,
                );
            }
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts(&self) -> bool {
            self.ivars().tab_stop.get()
        }

        #[unsafe(method(becomeFirstResponder))]
        fn focus(&self) -> bool {
            if !self.ivars().tab_stop.get() { return false.into(); }
            self.set_focused(true);
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn blur(&self) -> bool {
            self.set_focused(false);
            true
        }

        #[unsafe(method(mouseDown:))]
        fn down(&self, event: &NSEvent) {
            let press = self.enabled() && self.inside(event);
            self.ivars().tracking.set(press);
            self.highlight(press);
        }

        #[unsafe(method(mouseDragged:))]
        fn drag(&self, event: &NSEvent) {
            self.highlight(self.ivars().tracking.get() && self.inside(event));
        }

        #[unsafe(method(mouseUp:))]
        fn up(&self, event: &NSEvent) {
            let activate = self.ivars().tracking.take() && self.inside(event);
            self.highlight(false);
            if activate && self.enabled() {
                self.ivars().element.accessibilityPerformPress();
            }
        }

        #[unsafe(method(keyDown:))]
        fn key(&self, event: &NSEvent) {
            let modifiers = NSEventModifierFlags::Command | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option | NSEventModifierFlags::Shift;
            if matches!(event.keyCode(), 36 | 49 | 76) && !event.modifierFlags().intersects(modifiers) {
                if !event.isARepeat() && self.enabled() {
                    self.ivars().element.accessibilityPerformPress();
                }
                return;
            }
            // SAFETY: The inherited responder receives the unmodified event from AppKit.
            unsafe { let _: () = msg_send![super(self), keyDown: event]; }
        }

        #[unsafe(method_id(accessibilityFocusedUIElement))]
        fn focused_element(&self) -> Option<Retained<Button>> {
            self.ivars().focused.get().then(|| self.ivars().element.clone())
        }

        #[unsafe(method_id(accessibilityHitTest:))]
        fn hit(&self, point: NSPoint) -> Option<Retained<Button>> {
            let button = &self.ivars().element;
            contains(button.accessibilityFrame(), point).then(|| button.clone())
        }
    }
);

fn contains(bounds: NSRect, p: NSPoint) -> bool {
    crate::Rect {
        x: bounds.origin.x,
        y: bounds.origin.y,
        width: bounds.size.width,
        height: bounds.size.height,
    }
    .contains(p.x, p.y)
}

impl Surface {
    pub(super) fn enabled(&self) -> bool {
        self.ivars().element.isAccessibilityEnabled()
    }

    fn inside(&self, event: &NSEvent) -> bool {
        contains(
            self.bounds(),
            self.convertPoint_fromView(event.locationInWindow(), None),
        )
    }

    fn highlight(&self, pressed: bool) {
        if self.ivars().pressed.replace(pressed) != pressed {
            self.setNeedsDisplay(true);
        }
    }

    pub(super) fn cancel(&self) {
        self.ivars().tracking.set(false);
        self.highlight(false);
    }

    fn set_focused(&self, focused: bool) {
        self.ivars().focused.set(focused);
        self.ivars().element.sync_focus(focused);
        self.setNeedsDisplay(true);
    }

    pub(super) fn detach(&self) {
        self.cancel();
        self.ivars().element.detach();
        // SAFETY: This surface owns its one child, which was just disconnected.
        unsafe { self.setAccessibilityChildren(None) }
    }

    fn update<A>(&self, node: &Node<A>, frame: NSRect) {
        let Control::Button { enabled, radio, .. } = node.control else {
            unreachable!()
        };
        self.ivars()
            .tab_stop
            .set(enabled && !matches!(radio, Some((_, false))));
        self.ivars().element.sync(node);
        if !enabled {
            self.cancel();
        }
        if self.frame() != frame {
            self.setFrame(frame);
        }
        self.ivars()
            .element
            .setAccessibilityFrameInParentSpace(NSRect::new(
                NSPoint::new(-1., -1.),
                NSSize::new(frame.size.width + 2., frame.size.height + 2.),
            ));
    }
}

impl Buttons {
    pub(super) fn requested() -> Option<Self> {
        (std::env::var_os("PEEL_RENDERER").as_deref() == Some("reference".as_ref())).then(|| Self {
            renderer: Renderer::default(),
            press: Rc::new(|key| send(Event::DrawnPress(key))),
        })
    }

    fn images<A>(&mut self, node: &Node<A>, theme: &Theme, scale: f64) -> Option<Images> {
        let normal = bitmap(self.renderer.button(node, theme, scale, false).ok()?)?;
        let focus = bitmap(self.renderer.button(node, theme, scale, true).ok()?)?;
        Some(Images {
            normal,
            focus,
            scale,
        })
    }

    pub(super) fn sync<A>(
        &mut self,
        node: &Node<A>,
        theme: Theme,
        parent: &NSView,
        placed: NSRect,
        mounted: &mut HashMap<Key, Mounted>,
    ) -> bool {
        if !crate::reference::button_candidate(node) {
            return false;
        }
        let Some(window) = parent.window() else {
            return false;
        };
        let scale = window.backingScaleFactor();
        let Ok(b) = crate::reference::snap(node.bounds, scale) else {
            return false;
        };
        let frame = if parent.isFlipped() {
            NSRect::new(
                NSPoint::new(
                    placed.origin.x + b.x - node.bounds.x,
                    placed.origin.y + b.y - node.bounds.y,
                ),
                NSSize::new(b.width, b.height),
            )
        } else {
            NSRect::new(
                NSPoint::new(b.x, parent.bounds().size.height - b.y - b.height),
                NSSize::new(b.width, b.height),
            )
        };
        if let Some(Mounted {
            widget: Widget::Drawn(view),
            presentation,
            ..
        }) = mounted.get_mut(node.key)
        {
            if *presentation != Some(node.presentation_revision)
                || view.frame().size != frame.size
                || view.ivars().images.borrow().scale != scale
            {
                let Some(images) = self.images(node, &theme, scale) else {
                    return false;
                };
                view.ivars().images.replace(images);
                *presentation = Some(node.presentation_revision);
                view.setNeedsDisplay(true);
            }
            view.update(node, frame);
            // SAFETY: The surface is read on the main thread and objc2 retains the superview.
            if unsafe { view.superview() }.as_deref() != Some(parent) {
                parent.addSubview(view);
            }
            return true;
        }
        let Some(images) = self.images(node, &theme, scale) else {
            return false;
        };
        let mtm = parent.mtm();
        let element = Button::make(mtm, node.key, Rc::downgrade(&self.press));
        let alloc = Surface::alloc(mtm).set_ivars(State {
            element: element.clone(),
            images: RefCell::new(images),
            tab_stop: Cell::new(false),
            focused: Cell::new(false),
            pressed: Cell::new(false),
            tracking: Cell::new(false),
        });
        // SAFETY: Initialize the allocated NSView subclass once after setting its Rust ivars.
        let view: Retained<Surface> = unsafe { msg_send![super(alloc), initWithFrame: frame] };
        view.setAccessibilityIdentifier(Some(&NSString::from_str(node.key)));
        view.setAccessibilityElement(false);
        let child: &AnyObject = &element;
        // SAFETY: The surface owns one accessibility element and detaches it before unmount.
        unsafe {
            element.setAccessibilityParent(Some(&view));
            view.setAccessibilityChildren(Some(&NSArray::from_slice(&[child])));
        }
        view.update(node, frame);
        let restore = mounted
            .remove(node.key)
            .is_some_and(|old| old.replace_button(&window));
        parent.addSubview(&view);
        if restore {
            window.makeFirstResponder(Some(&view));
        }
        mounted.insert(
            node.key,
            Mounted {
                presentation: Some(node.presentation_revision),
                scale,
                hover_area: None,
                accessory: None,
                caption: None,
                binding: None,
                role: Role::Button,
                target: Target::make(mtm, node.key, Some(theme)),
                widget: Widget::Drawn(view),
            },
        );
        true
    }
}
