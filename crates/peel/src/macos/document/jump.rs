use super::super::style;
use super::*;
use crate::ScrollToEnd;
use objc2::{sel, DefinedClass};
use objc2_app_kit::{
    NSCellImagePosition, NSViewBoundsDidChangeNotification, NSViewFrameDidChangeNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter};

const HEIGHT: f64 = 28.;
const OFFSET: f64 = 12.;

pub(super) struct State {
    spec: &'static ScrollToEnd,
    width: f64,
}

define_class!(
    // SAFETY: AppKit owns and calls this button on the document's main thread.
    #[unsafe(super=NSButton)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelJumpToEnd"]
    #[ivars=State]
    pub(super) struct Jump;
    impl Jump {
        #[unsafe(method(peelJumpPosition:))]
        fn changed(&self, _: &NSNotification) {
            self.position();
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            self.show_tail()
        }

        #[unsafe(method(peelJumpToEnd:))]
        fn activate(&self, _: &NSButton) {
            self.show_tail();
        }
    }
);

impl Drop for Jump {
    fn drop(&mut self) {
        // SAFETY: This button only observes its own document and clip.
        unsafe { NSNotificationCenter::defaultCenter().removeObserver(self) };
    }
}

impl Jump {
    fn show_tail(&self) -> bool {
        if self.isHiddenOrHasHiddenAncestor() || !self.isEnabled() || self.window().is_none() {
            return false;
        }
        let Some(view) = self.document() else {
            return false;
        };
        let end = NSRange::new(view.string().length(), 0);
        view.setSelectedRange(end);
        view.scrollRangeToVisible(end);
        let bottom = (view.bounds().size.height - view.visibleRect().size.height).max(0.);
        view.scrollPoint(NSPoint::new(0., bottom));
        self.position();
        true
    }

    fn document(&self) -> Option<Retained<NSTextView>> {
        // SAFETY: The immediate parent of a mounted jump button is its scroll view.
        let parent = unsafe { self.superview() }?;
        parent
            .downcast_ref::<NSScrollView>()?
            .documentView()?
            .downcast()
            .ok()
    }

    fn position(&self) {
        let Some(view) = self.document() else {
            return;
        };
        let visible = view.visibleRect();
        let size = visible.size;
        let remaining = view.bounds().size.height - visible.origin.y.max(0.) - size.height;
        let hidden = remaining <= f64::from(self.ivars().spec.distance)
            || size.width < self.ivars().width
            || size.height < HEIGHT + OFFSET;
        if self.isHidden() != hidden {
            if hidden
                && self
                    .window()
                    .is_some_and(|w| w.firstResponder().as_deref() == Some(self))
            {
                if let Some(window) = self.window() {
                    window.makeFirstResponder(Some(&view));
                }
            }
            self.setHidden(hidden);
        }
        if !hidden {
            let width = self.ivars().width;
            let y = if view.enclosingScrollView().is_some_and(|s| s.isFlipped()) {
                size.height - HEIGHT - OFFSET
            } else {
                OFFSET
            };
            let frame = NSRect::new(
                NSPoint::new(((size.width - width) * 0.5).round(), y),
                NSSize::new(width, HEIGHT),
            );
            if self.frame() != frame {
                self.setFrame(frame);
            }
        }
    }

    fn mount(
        document: &Document,
        spec: &'static ScrollToEnd,
        theme: Option<Theme>,
    ) -> Retained<Self> {
        let view = &document.view;
        let scroll = &document.scroll;
        let font = style::font(crate::TextStyle {
            size: 12,
            ..theme.map(|t| t.secondary).unwrap_or_default()
        });
        let title = NSString::from_str(spec.name);
        let object = Self::alloc(view.mtm()).set_ivars(State {
            spec,
            width: 42.
                + f64::from(u16::try_from(spec.name.chars().count()).unwrap_or(u16::MAX)) * 8.,
        });
        // SAFETY: Jump has initialized ivars, and the selector accepts its button sender.
        let button: Retained<Self> =
            unsafe { msg_send![super(object),initWithFrame:NSRect::default()] };
        button.setBordered(false);
        button.setTitle(&title);
        button.setFont(Some(&font));
        button.setImage(style::svg(spec.icon.png, true, 12, 4, 13).as_deref());
        button.setImagePosition(NSCellImagePosition::ImageLeft);
        button.setAccessibilityIdentifier(Some(&NSString::from_str("scroll-to-end")));
        button.setAccessibilityLabel(Some(&title));
        button.setWantsLayer(true);
        let ink = theme.and_then(|t| t.body.foreground).map(color);
        button.setContentTintColor(ink.as_deref());
        style::inset_button_title(&button, 0, 0, ink.as_deref());
        if let Some(layer) = button.layer() {
            let fill = theme.map_or_else(objc2_app_kit::NSColor::controlBackgroundColor, |t| {
                color(floating_fill(t))
            });
            layer.setBackgroundColor(Some(&fill.CGColor()));
            layer.setCornerRadius(HEIGHT / 2.);
            layer.setBorderColor(Some(&objc2_app_kit::NSColor::separatorColor().CGColor()));
            layer.setBorderWidth(1.);
        }
        scroll.addSubview(&button);
        // SAFETY: The mounted document's immediate parent is its scroll view's clip.
        let clip = unsafe { view.superview() }.expect("document clip");
        clip.setPostsBoundsChangedNotifications(true);
        clip.setPostsFrameChangedNotifications(true);
        view.setPostsFrameChangedNotifications(true);
        // SAFETY: The button is its own weak target. Both selectors are defined above
        // and the observer is removed on drop.
        unsafe {
            button.setTarget(Some(&button));
            button.setAction(Some(sel!(peelJumpToEnd:)));
            for (object, name) in [
                (
                    &**view as &objc2_app_kit::NSView,
                    NSViewFrameDidChangeNotification,
                ),
                (&*clip, NSViewBoundsDidChangeNotification),
                (&*clip, NSViewFrameDidChangeNotification),
            ] {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    &button,
                    sel!(peelJumpPosition:),
                    Some(name),
                    Some(object),
                );
            }
        }
        button.position();
        button
    }
}

impl Document {
    pub(super) fn sync_jump(
        &self,
        spec: Option<&'static ScrollToEnd>,
        theme: Option<Theme>,
        recolor: bool,
    ) {
        let mut mounted = self.jump.borrow_mut();
        if !recolor && mounted.as_ref().map(|button| button.ivars().spec) == spec {
            return;
        }
        if let Some(old) = mounted.take() {
            old.removeFromSuperview();
        }
        *mounted = spec.map(|spec| Jump::mount(self, spec, theme));
    }
}

fn floating_fill(theme: Theme) -> Rgb {
    let Rgb(r, g, b) = theme.surface;
    let Rgb(x, y, z) = theme.body.foreground.unwrap_or(theme.surface);
    let mix = |base: u8, ink: u8| base.saturating_sub(base / 6).saturating_add(ink / 6);
    Rgb(mix(r, x), mix(g, y), mix(b, z))
}
