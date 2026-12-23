use super::{paint_fills, scrollbar, Mounted, Widget};
use crate::{Background, Key, ScrollArea, ScrollbarStyle};
use objc2::{define_class, msg_send, rc::Retained, DefinedClass, MainThreadOnly};
use objc2_app_kit::{NSAccessibility, NSResponder, NSScrollView, NSView, NSWindowOrderingMode};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;

const FOCUS_RING: f64 = 4.;

define_class!(
    // SAFETY: AppKit draws and lays out this document on the main thread. The
    // fills are only replaced between draws by the host on the same thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelScrollPage"]
    #[ivars=RefCell<Vec<Background>>]
    pub(super) struct Page;

    impl Page {
        #[unsafe(method(isFlipped))]
        fn flipped(&self) -> bool { true }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            paint_fills(&self.ivars().borrow(), None);
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<objc2_foundation::NSArray>> {
            // SAFETY: NSView supplies its accessible subviews on the main thread.
            let children: Option<Retained<objc2_foundation::NSArray>> = unsafe { msg_send![super(self), accessibilityChildren] };
            children.map(super::group::collapse)
        }
    }
);

impl Page {
    pub(super) fn new_page(mtm: MainThreadMarker) -> Retained<Self> {
        let page = Self::alloc(mtm).set_ivars(RefCell::default());
        // SAFETY: NSView initializes the allocated main-thread subclass and its ivars.
        unsafe { msg_send![super(page), initWithFrame: NSRect::default()] }
    }

    pub(super) fn update_fills(&self, next: Vec<Background>) -> bool {
        if *self.ivars().borrow() == next {
            return false;
        }
        self.ivars().replace(next);
        self.setNeedsDisplay(true);
        true
    }
}

pub(super) struct Area {
    scroll: Retained<NSScrollView>,
    page: Retained<Page>,
    before_resize: Option<NSRect>,
    pub(super) horizontal: bool,
    active: Option<(Key, u64)>,
    revealed: Option<Key>,
}

impl Area {
    pub(super) fn new(
        mtm: MainThreadMarker,
        area: &ScrollArea,
        parent: &NSView,
        style: Option<ScrollbarStyle>,
    ) -> Self {
        let scroll = NSScrollView::new(mtm);
        let page = Page::new_page(mtm);
        scroll.setDrawsBackground(false);
        let horizontal = area.horizontal();
        if horizontal {
            scroll.setAutomaticallyAdjustsContentInsets(false);
        }
        scroll.setHasVerticalScroller(!horizontal);
        scroll.setHasHorizontalScroller(horizontal);
        scroll.setAutohidesScrollers(true);
        scroll.setDocumentView(Some(&page));
        scroll.setAccessibilityIdentifier(Some(&NSString::from_str(area.key)));
        if !area.label.is_empty() {
            scroll.setAccessibilityLabel(Some(&NSString::from_str(area.label)));
        }
        if let Some(style) = style {
            scrollbar::install(&scroll, style, horizontal);
            if area.quiet {
                scrollbar::quiet(&scroll);
            }
        }
        parent.addSubview_positioned_relativeTo(&scroll, NSWindowOrderingMode::Below, None);
        Self {
            scroll,
            page,
            before_resize: None,
            horizontal,
            active: None,
            revealed: None,
        }
    }

    pub(super) fn view(&self) -> &NSView {
        &self.scroll
    }

    pub(super) fn page(&self) -> &NSView {
        &self.page
    }

    pub(super) fn sync<A>(
        &mut self,
        area: &ScrollArea,
        parent_height: f64,
        nodes: &[crate::Node<A>],
    ) {
        let b = area.viewport;
        let frame = NSRect::new(
            NSPoint::new(b.x, parent_height - b.y - b.height),
            NSSize::new(b.width, b.height),
        );
        self.before_resize =
            (self.scroll.frame().size != frame.size).then(|| self.scroll.documentVisibleRect());
        if self.scroll.frame() != frame {
            self.scroll.setFrame(frame);
        }
        let size = NSSize::new(area.content_width, area.content_height);
        if self.page.frame().size != size {
            let offset = self.offset();
            self.page.setFrameSize(size);
            let offset = offset.clamp(0., area.limit());
            self.page.scrollPoint(if self.horizontal {
                NSPoint::new(offset, 0.)
            } else {
                NSPoint::new(0., offset)
            });
        }
        if self.horizontal {
            let selected = nodes
                .iter()
                .filter(|node| node.scroll == Some(area.key))
                .find_map(|node| {
                    let crate::Control::List {
                        rows,
                        active: Some(id),
                        ..
                    } = &node.control
                    else {
                        return None;
                    };
                    rows.position(*id)?;
                    Some(((node.key, *id), node.bounds))
                });
            let previous = self.active.take();
            if let Some((active, rect)) = selected {
                if previous != Some(active) {
                    self.page.scrollRectToVisible(NSRect::new(
                        NSPoint::new(rect.x, rect.y),
                        NSSize::new(rect.width, rect.height),
                    ));
                }
                self.active = Some(active);
            }
        } else if self.revealed != area.reveal {
            self.revealed = area.reveal;
            if let Some(rect) = nodes
                .iter()
                .find(|node| Some(node.key) == area.reveal && node.scroll == Some(area.key))
                .map(|node| node.bounds)
            {
                self.page.scrollRectToVisible(NSRect::new(
                    NSPoint::new(rect.x, rect.y),
                    NSSize::new(rect.width, rect.height),
                ));
            }
        }
    }

    pub(super) fn reveal_if_focused(&self, control: &Mounted, moved: bool) -> bool {
        if self.horizontal {
            return moved || self.before_resize.is_some();
        }
        if !moved {
            let Some(visible) = self.before_resize else {
                return false;
            };
            let frame = control.view().frame();
            if frame.origin.y < visible.origin.y
                || frame.origin.y + frame.size.height > visible.origin.y + visible.size.height
            {
                return false;
            }
        }
        match control.widget {
            Widget::Button(_) | Widget::Field(..) => true,
            Widget::Editor(_) => super::editor::reveal_below(control.responder()) > 0,
            _ => false,
        }
    }

    pub(super) fn offset(&self) -> f64 {
        let origin = self.page.visibleRect().origin;
        if self.horizontal {
            origin.x
        } else {
            origin.y
        }
    }

    pub(super) fn set_fills<'a>(&self, fills: impl Iterator<Item = &'a Background>) -> bool {
        self.page.update_fills(fills.copied().collect())
    }

    pub(super) fn set_covered(&self, hidden: bool) {
        if hidden {
            clear_covered_fills(&self.page, self.page.ivars());
        }
        self.scroll.setAccessibilityHidden(hidden);
    }
}

impl Drop for Area {
    fn drop(&mut self) {
        self.scroll.removeFromSuperview();
    }
}

pub(super) fn reveal(responder: &NSResponder) {
    let Some(mut view) = responder
        .downcast_ref::<NSView>()
        .map(objc2::Message::retain)
    else {
        return;
    };
    let below = f64::from(super::editor::reveal_below(&view));
    // SAFETY: Views are read on the main thread and objc2 retains each superview.
    while let Some(parent) = unsafe { view.superview() } {
        if parent.downcast_ref::<Page>().is_some() {
            let b = view.bounds();
            let height = b.size.height + 2. * FOCUS_RING;
            let extra = if below > 0. {
                below.min((parent.visibleRect().size.height - height).max(0.))
            } else {
                0.
            };
            let top = b.origin.y
                - FOCUS_RING
                - if extra > 0. && !view.isFlipped() {
                    extra
                } else {
                    0.
                };
            view.scrollRectToVisible(NSRect::new(
                NSPoint::new(b.origin.x, top),
                NSSize::new(b.size.width, height + extra),
            ));
            return;
        }
        view = parent;
    }
}

pub(super) fn clear_covered_fills(view: &NSView, fills: &RefCell<Vec<Background>>) {
    let mut changed = false;
    for fill in fills.borrow_mut().iter_mut() {
        if let Some(state) = fill.state {
            changed |= fill.color != state.rest;
            fill.color = state.rest;
        }
    }
    if changed {
        view.setNeedsDisplay(true);
    }
}

pub(super) fn columns(table: &NSView) -> Option<Retained<Page>> {
    let scroll = table.enclosingScrollView()?;
    // SAFETY: AppKit retains the enclosing scroll view's parent on the main thread.
    let page = unsafe { scroll.superview() }?.downcast::<Page>().ok()?;
    (page.bounds().size.width > page.enclosingScrollView()?.frame().size.width).then_some(page)
}

impl Page {
    pub(super) fn step(&self, table: &NSView, right: bool) -> bool {
        let Some(scroll) = table.enclosingScrollView() else {
            return false;
        };
        let current = scroll.frame().origin.x;
        let next = self
            .subviews()
            .iter()
            .filter_map(|view| {
                let dx = view.frame().origin.x - current;
                if (right && dx <= 0.) || (!right && dx >= 0.) {
                    return None;
                }
                let target = view
                    .downcast_ref::<NSScrollView>()?
                    .documentView()?
                    .downcast::<objc2_app_kit::NSTableView>()
                    .ok()?;
                Some((dx.abs(), target))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        next.is_some_and(|(_, view)| {
            self.window()
                .is_some_and(|window| window.makeFirstResponder(Some(&view)))
        })
    }

    pub(super) fn drag_to_edge(&self, event: &objc2_app_kit::NSEvent) {
        let rect = self.visibleRect();
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let offset = rect.origin.x;
        let x = point.x - offset;
        if point.y < rect.origin.y
            || point.y >= rect.origin.y + rect.size.height
            || x < 0.
            || x >= rect.size.width
        {
            return;
        }
        let delta = if x < 20. {
            -16.
        } else if x > rect.size.width - 20. {
            16.
        } else {
            return;
        };
        let limit = self.bounds().size.width - rect.size.width;
        self.scrollPoint(NSPoint::new((offset + delta).clamp(0., limit), 0.));
    }
}
