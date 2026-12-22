use crate::HoverReveal;
use objc2::{define_class, msg_send, rc::Retained, DefinedClass, MainThreadOnly};
use objc2_foundation::{MainThreadMarker, NSArray};
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIAccessibilityIdentification, UIButton, UITextInput, UITextView,
};
use std::{cell::RefCell, rc::Rc};

define_class!(
    // SAFETY: UIKit constructs the base text system on the main thread, and
    // the ivar holds only plain Rust ranges read on that thread.
    #[unsafe(super=UITextView)]
    #[name="PeelDocumentTextView"]
    #[ivars=RefCell<Rc<[HoverReveal]>>]
    pub(super) struct DocumentView;

    impl DocumentView {
        #[unsafe(method_id(accessibilityElements))]
        fn elements(&self) -> Option<Retained<NSArray>> {
            if self.isAccessibilityElement(self.mtm()) {
                // SAFETY: UITextView supplies its native paragraph elements for plain text.
                return unsafe { msg_send![super(self), accessibilityElements] };
            }
            Some(self.ordered_children())
        }

        #[unsafe(method(copy:))]
        fn copy(&self, sender: Option<&objc2::runtime::AnyObject>) {
            if let Some(text) = self.copied() {
                crate::copy_text(&text);
                return;
            }
            // SAFETY: Forward the copy to the superclass exactly once.
            unsafe { let _: () = msg_send![super(self), copy: sender]; }
        }
    }
);

impl DocumentView {
    pub(super) fn create(mtm: MainThreadMarker) -> Retained<UITextView> {
        let this = Self::alloc(mtm).set_ivars(RefCell::default());
        // SAFETY: The subclass inherits UITextView's default initializer.
        let view: Retained<Self> = unsafe { msg_send![super(this), init] };
        view.into_super()
    }

    fn ordered_children(&self) -> Retained<NSArray> {
        let mut children = self.subviews().to_vec();
        children.retain(|child| {
            !child.isHidden()
                && (child.isAccessibilityElement(self.mtm())
                    || child.downcast_ref::<UIButton>().is_some())
        });
        children.sort_by_cached_key(|child| {
            let jump = child
                .accessibilityIdentifier()
                .is_some_and(|id| id.to_string() == "scroll-to-end");
            let point = child.frame().origin;
            (jump, point.y.max(0.).to_bits(), point.x.max(0.).to_bits())
        });
        let objects: Vec<&objc2::runtime::AnyObject> = children
            .iter()
            .map(|child| -> &objc2::runtime::AnyObject { child })
            .collect();
        NSArray::from_slice(&objects)
    }

    fn copied(&self) -> Option<String> {
        let reveals = self.ivars().borrow().clone();
        if reveals.is_empty() {
            return None;
        }
        let selection = self.selectedTextRange()?;
        let start = self.beginningOfDocument();
        let location =
            usize::try_from(self.offsetFromPosition_toPosition(&start, &selection.start())).ok()?;
        let length = usize::try_from(
            self.offsetFromPosition_toPosition(&selection.start(), &selection.end()),
        )
        .ok()?;
        let text = self.text().to_string();
        crate::copied_without_reveals(&text, location..location + length, &reveals)
    }
}

pub(super) fn set_reveals(view: &UITextView, reveals: &Rc<[HoverReveal]>) {
    if let Some(view) = view.downcast_ref::<DocumentView>() {
        if !Rc::ptr_eq(&view.ivars().borrow(), reveals) {
            view.ivars().replace(reveals.clone());
        }
    }
}
