use super::host::Host;
use super::Widget;
use crate::{App, Control, Key};
use objc2::{
    define_class, msg_send,
    rc::{Retained, Weak},
    runtime::AnyObject,
    DefinedClass, MainThreadOnly, Message,
};
use objc2_app_kit::{NSAccessibility, NSAccessibilityGroupRole, NSCell, NSView};
use objc2_foundation::{MainThreadMarker, NSArray, NSPoint, NSString};
use std::cell::RefCell;

const ALERT_SUBROLE: &str = "AXApplicationAlert";

define_class!(
    // SAFETY: AppKit hit tests and queries accessibility on the main thread.
    // The member list is only replaced by the host on the same thread.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelAccessibilityGroup"]
    #[ivars=RefCell<Members>]
    pub(super) struct Group;

    impl Group {
        #[unsafe(method_id(hitTest:))]
        fn hit(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray>> {
            let children = self.elements();
            self.adopt(&children);
            Some(NSArray::from_retained_slice(&children))
        }
    }
);

#[derive(Default)]
pub(super) struct Members {
    views: Vec<Retained<NSView>>,
    adopted: Vec<Weak<NSView>>,
}

impl Drop for Members {
    fn drop(&mut self) {
        for view in self.adopted.drain(..).filter_map(|view| view.load()) {
            release(&view);
        }
    }
}

fn release(view: &NSView) {
    // SAFETY: The views and window are live on the main thread.
    let mut ancestor = unsafe { view.superview() };
    while let Some(current) = ancestor.take() {
        if current.isAccessibilityElement() {
            ancestor = Some(current);
            break;
        }
        // SAFETY: As above.
        ancestor = unsafe { current.superview() };
    }
    let parent: Option<Retained<AnyObject>> = match ancestor {
        Some(view) => Some(view.into()),
        None => view.window().map(Into::into),
    };
    // SAFETY: AppKit accepts a view or window as an accessibility parent
    // and holds it weakly.
    unsafe { view.setAccessibilityParent(parent.as_deref()) };
}

impl Group {
    pub(super) fn make(mtm: MainThreadMarker, key: Key) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RefCell::default());
        // SAFETY: NSView initializes the allocated main-thread subclass and its ivars.
        let view: Retained<Self> = unsafe { msg_send![super(this), init] };
        view.setAccessibilityElement(true);
        // SAFETY: AppKit declares the group role for the process lifetime.
        view.setAccessibilityRole(Some(unsafe { NSAccessibilityGroupRole }));
        view.setAccessibilityIdentifier(Some(&NSString::from_str(key)));
        view
    }

    pub(super) fn sync(&self, group: &crate::AccessGroup) {
        self.setAccessibilityLabel(Some(&NSString::from_str(&group.name)));
        let subrole = group.alert.then(|| NSString::from_str(ALERT_SUBROLE));
        self.setAccessibilitySubrole(subrole.as_deref());
    }

    fn set_members(&self, members: Vec<Retained<NSView>>) {
        let changed = {
            let current = self.ivars().borrow();
            current.views.len() != members.len()
                || current.views.iter().zip(&members).any(|(a, b)| a != b)
        };
        if changed {
            self.ivars().borrow_mut().views = members;
            self.adopt(&self.elements());
        }
    }

    pub(super) fn detach(&self) {
        let adopted = {
            let mut members = self.ivars().borrow_mut();
            members.views.clear();
            std::mem::take(&mut members.adopted)
        };
        for view in adopted.iter().filter_map(Weak::load) {
            release(&view);
        }
    }

    fn elements(&self) -> Vec<Retained<AnyObject>> {
        self.ivars()
            .borrow()
            .views
            .iter()
            .flat_map(|member| {
                if member.isAccessibilityElement() {
                    let object: Retained<AnyObject> = member.clone().into();
                    vec![object]
                } else {
                    member
                        .accessibilityChildren()
                        .map(|children| children.to_vec())
                        .unwrap_or_default()
                }
            })
            .collect()
    }

    fn adopt(&self, elements: &[Retained<AnyObject>]) {
        let parent: &AnyObject = self.as_ref();
        let mut views: Vec<Retained<NSView>> = Vec::new();
        for element in elements {
            let view = match element.downcast_ref::<NSCell>() {
                // SAFETY: The cell belongs to a live control on the main thread.
                Some(cell) => unsafe { cell.controlView() },
                None => element.downcast_ref::<NSView>().map(Message::retain),
            };
            if let Some(view) = view.filter(|view| !views.contains(view)) {
                views.push(view);
            }
        }
        for view in &views {
            let current = NSAccessibility::accessibilityParent(&**view);
            if current.is_none_or(|current| !std::ptr::eq(&*current, parent)) {
                // SAFETY: The group is a live NSView on the main thread, and
                // AppKit holds an accessibility parent weakly.
                unsafe { view.setAccessibilityParent(Some(parent)) };
            }
        }
        let previous = std::mem::replace(
            &mut self.ivars().borrow_mut().adopted,
            views.iter().map(Weak::from_retained).collect(),
        );
        for old in previous.iter().filter_map(Weak::load) {
            if !views.contains(&old) {
                release(&old);
            }
        }
    }

    fn owns(&self, child: &AnyObject) -> bool {
        let view = child
            .downcast_ref::<NSView>()
            .map(Message::retain)
            // SAFETY: The cell belongs to a live control on the main thread.
            .or_else(|| unsafe { child.downcast_ref::<NSCell>()?.controlView() })
            .or_else(|| {
                // SAFETY: Every accessibility child answers accessibilityParent.
                let parent: Option<Retained<AnyObject>> =
                    unsafe { msg_send![child, accessibilityParent] };
                parent.and_then(|parent| parent.downcast::<NSView>().ok())
            });
        view.is_some_and(|view| {
            self.ivars()
                .borrow()
                .views
                .iter()
                .any(|member| *member == view || view.isDescendantOf(member))
        })
    }
}

pub(super) fn collapse(children: Retained<NSArray>) -> Retained<NSArray> {
    let all = children.to_vec();
    let groups: Vec<&Group> = all
        .iter()
        .filter_map(|child| child.downcast_ref::<Group>())
        .collect();
    if groups.is_empty() {
        return children;
    }
    let kept: Vec<Retained<AnyObject>> = all
        .iter()
        .filter(|child| {
            child.downcast_ref::<Group>().is_some() || !groups.iter().any(|group| group.owns(child))
        })
        .cloned()
        .collect();
    NSArray::from_retained_slice(&kept)
}

impl<M: App> Host<M> {
    pub(super) fn sync_groups(&self) {
        let nodes = self.ui.nodes();
        for node in nodes {
            let Control::Group(_) = &node.control else {
                continue;
            };
            let Some(Widget::Group(view)) = self.mounted.get(node.key).map(|m| &m.widget) else {
                continue;
            };
            let mut members: Vec<Retained<NSView>> = Vec::new();
            for member in nodes.iter().filter(|n| n.group == Some(node.key)) {
                let view = if member.scroll == node.scroll {
                    self.mounted.get(member.key).map(|m| m.view())
                } else {
                    member
                        .scroll
                        .and_then(|key| self.areas.get(key))
                        .map(super::area::Area::view)
                };
                if let Some(view) = view.filter(|view| !members.iter().any(|m| **m == **view)) {
                    members.push(Message::retain(view));
                }
            }
            view.set_members(members);
        }
    }
}
