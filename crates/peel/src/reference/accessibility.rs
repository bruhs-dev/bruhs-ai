use crate::{App, Control, Key, Session};
use objc2::{
    define_class, msg_send, rc::Retained, runtime::AnyObject, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityButtonRole, NSAccessibilityCheckBoxRole,
    NSAccessibilityElement, NSAccessibilityGroupRole, NSAccessibilityRadioButtonRole,
    NSAccessibilityToggleSubrole, NSView,
};
use objc2_foundation::{MainThreadMarker, NSArray, NSNumber, NSPoint, NSRect, NSSize, NSString};
use std::{
    cell::Cell,
    collections::HashMap,
    rc::{Rc, Weak},
};

pub(crate) struct Action {
    key: Key,
    active: Cell<bool>,
    revision: Cell<Option<u64>>,
    press: Weak<dyn Fn(Key) -> bool>,
}

define_class!(
    // SAFETY: AppKit sends press to the main-thread element. Its action
    // lives in the element and is deactivated before detaching it.
    #[unsafe(super = NSAccessibilityElement)]
    #[thread_kind = MainThreadOnly]
    #[name = "PeelDrawnButton"]
    #[ivars = Action]
    pub(crate) struct Button;

    impl Button {
        #[unsafe(method(accessibilityPerformPress))]
        fn press(&self) -> bool {
            let action = self.ivars();
            action.active.get() && action.press.upgrade().is_some_and(|f| f(action.key))
        }

        #[unsafe(method(setAccessibilityFocused:))]
        fn request_focus(&self, focused: bool) {
            if !focused || !self.ivars().active.get() {
                return;
            }
            let Some(view) = self.accessibilityParent().and_then(|p| p.downcast::<NSView>().ok()) else {
                return;
            };
            if view.isAccessibilityHidden() || !view.acceptsFirstResponder() {
                return;
            }
            if let Some(window) = view.window() {
                window.makeFirstResponder(Some(&view));
            }
        }
    }
);

impl Button {
    pub(crate) fn make(
        mtm: MainThreadMarker,
        key: Key,
        press: Weak<dyn Fn(Key) -> bool>,
    ) -> Retained<Self> {
        let allocated = Self::alloc(mtm).set_ivars(Action {
            key,
            active: Cell::new(false),
            revision: Cell::new(None),
            press,
        });
        // SAFETY: Initialize the allocated NSAccessibilityElement subclass
        // once and retain the parent until the child is detached.
        let element: Retained<Button> = unsafe { msg_send![super(allocated), init] };
        element.setAccessibilityElement(true);
        element.setAccessibilityIdentifier(Some(&NSString::from_str(key)));
        element
    }

    pub(crate) fn sync<A>(&self, node: &crate::Node<A>) {
        let Control::Button {
            title,
            radio,
            enabled,
            ..
        } = &node.control
        else {
            return;
        };
        let action = self.ivars();
        if action.revision.replace(Some(node.presentation_revision))
            != Some(node.presentation_revision)
        {
            let label = node.control.accessibility_label().unwrap_or(title);
            self.setAccessibilityLabel(Some(&NSString::from_str(label)));
            // SAFETY: AppKit owns the roles. The optional selected value
            // is a retained NSNumber, which AppKit accepts for radio buttons.
            unsafe {
                let toggled = node.control.toggled().filter(|_| radio.is_none());
                self.setAccessibilityRole(Some(match (radio, toggled) {
                    (Some(_), _) => NSAccessibilityRadioButtonRole,
                    (None, Some(_)) => NSAccessibilityCheckBoxRole,
                    (None, None) => NSAccessibilityButtonRole,
                }));
                self.setAccessibilitySubrole(
                    toggled
                        .filter(|_| !node.control.is_checkbox())
                        .map(|_| NSAccessibilityToggleSubrole),
                );
                let value = radio
                    .map(|(_, on)| on)
                    .or(toggled)
                    .map(NSNumber::numberWithBool);
                self.setAccessibilityValue(value.as_deref().map(AsRef::as_ref));
            }
            if let Some(open) = node.control.expanded() {
                self.setAccessibilityExpanded(open);
            } else if self.isAccessibilityExpanded() {
                self.setAccessibilityExpanded(false);
            }
            action.active.set(*enabled);
            self.setAccessibilityEnabled(*enabled);
        }
    }

    pub(crate) fn sync_focus(&self, focused: bool) {
        // SAFETY: Publish the actual responder state via the inherited setter without requesting focus again.
        unsafe {
            let _: () = msg_send![super(self), setAccessibilityFocused: focused];
        }
    }

    pub(crate) fn detach(&self) {
        self.ivars().active.set(false);
        self.setAccessibilityEnabled(false);
        self.sync_focus(false);
        // SAFETY: Clear the reference before the group can be released.
        unsafe { self.setAccessibilityParent(None) }
    }
}

/// AppKit accessibility subtree for drawn buttons on an unscrolled surface.
/// The host supplies the content rectangle in screen points and attaches
/// the root only when it owns presentation. Keep native controls out of
/// the same subtree to avoid duplicate actions.
pub struct ButtonGroup {
    root: Retained<NSAccessibilityElement>,
    buttons: HashMap<Key, Retained<Button>>,
    order: Vec<Key>,
    press: Rc<dyn Fn(Key) -> bool>,
    mtm: MainThreadMarker,
}

impl ButtonGroup {
    /// Dispatch activation through the live session, checking the key
    /// against the current model even when AppKit retains an old element.
    pub fn new(mtm: MainThreadMarker, press: impl Fn(Key) -> bool + 'static) -> Self {
        let root = NSAccessibilityElement::new();
        // SAFETY: The role constant belongs to AppKit for the process lifetime.
        root.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        root.setAccessibilityElement(true);
        Self {
            root,
            buttons: HashMap::new(),
            order: Vec::new(),
            press: Rc::new(press),
            mtm,
        }
    }

    pub fn root(&self) -> &NSAccessibilityElement {
        &self.root
    }

    pub fn button(&self, key: Key) -> Option<&NSAccessibilityElement> {
        self.buttons.get(key).map(|button| &***button)
    }

    /// Reuse a group within one session. Pass the focused control key and
    /// refresh the screen rectangle even when only the window moved.
    pub fn sync<M: App>(&mut self, ui: &Session<M>, screen: NSRect, focus: Option<Key>) {
        self.root.setAccessibilityFrame(screen);
        self.buttons.retain(|key, button| {
            let keep = ui.node(key).is_some_and(|node| {
                node.scroll.is_none() && matches!(node.control, Control::Button { .. })
            });
            if !keep {
                button.detach();
            }
            keep
        });
        let mut count = 0;
        let mut changed = false;
        for node in ui.nodes() {
            if node.scroll.is_some() || !matches!(node.control, Control::Button { .. }) {
                continue;
            }
            let button = self.buttons.entry(node.key).or_insert_with(|| {
                let element = Button::make(self.mtm, node.key, Rc::downgrade(&self.press));
                // SAFETY: The root is a live accessibility element in this group.
                unsafe { element.setAccessibilityParent(Some(&self.root)) }
                element
            });
            let frame = button_frame(screen, node.bounds);
            if button.accessibilityFrame() != frame {
                button.setAccessibilityFrame(frame);
            }
            if self.order.get(count) != Some(&node.key) {
                self.order.truncate(count);
                self.order.push(node.key);
                changed = true;
            }
            count += 1;
            button.sync(node);
            let focused = button.ivars().active.get() && focus == Some(node.key);
            if button.isAccessibilityFocused() != focused {
                button.sync_focus(focused);
            }
        }
        if !changed && count == self.order.len() {
            return;
        }
        self.order.truncate(count);
        let children: Vec<&AnyObject> = self
            .order
            .iter()
            .map(|key| -> &AnyObject { &self.buttons[key] })
            .collect();
        // SAFETY: All entries are live accessibility elements owned by this group.
        unsafe {
            self.root
                .setAccessibilityChildren(Some(&NSArray::from_slice(&children)))
        }
    }
}

fn button_frame(screen: NSRect, b: crate::Rect) -> NSRect {
    const FOCUS_OUTSET: f64 = 1.;
    NSRect::new(
        NSPoint::new(
            screen.origin.x + b.x - FOCUS_OUTSET,
            screen.origin.y + screen.size.height - b.y - b.height - FOCUS_OUTSET,
        ),
        NSSize::new(b.width + 2. * FOCUS_OUTSET, b.height + 2. * FOCUS_OUTSET),
    )
}

impl Drop for ButtonGroup {
    fn drop(&mut self) {
        for button in self.buttons.values() {
            button.detach();
        }
        // SAFETY: The group owns the children and has detached each one.
        unsafe { self.root.setAccessibilityChildren(None) }
    }
}
