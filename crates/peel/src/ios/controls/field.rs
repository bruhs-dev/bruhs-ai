use super::{send, Event, Input, Key};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Sel},
    sel, DefinedClass, MainThreadOnly,
};
use objc2_foundation::{MainThreadMarker, NSArray};
use objc2_ui_kit::*;
use std::cell::Cell;

pub(super) struct Bindings {
    key: Key,
    navigate: Cell<bool>,
    cancel: Cell<bool>,
}

define_class!(
    // SAFETY: This main-thread UITextField subclass owns its bindings.
    #[unsafe(super=UITextField)]
    #[name="PeelInputField"]
    #[ivars=Bindings]
    pub(super) struct Field;

    impl Field {
        #[unsafe(method_id(keyCommands))]
        fn commands(&self) -> Option<Retained<NSArray<UIKeyCommand>>> {
            // SAFETY: Ask UITextField for its own key commands before adding ours.
            let inherited: Option<Retained<NSArray<UIKeyCommand>>> = unsafe { msg_send![super(self), keyCommands] };
            let mut commands = Vec::new();
            // SAFETY: UIKit owns these process-lifetime key input strings.
            let (up, down, escape) = unsafe { (UIKeyInputUpArrow, UIKeyInputDownArrow, UIKeyInputEscape) };
            for (input, action) in [(up, sel!(peelUp:)), (down, sel!(peelDown:)), (escape, sel!(peelCancel:))] {
                if self.accepts(action) == Some(true) {
                    // SAFETY: Each action below accepts a UIKeyCommand as its sender.
                    let command = unsafe {
                        UIKeyCommand::keyCommandWithInput_modifierFlags_action(
                            input, UIKeyModifierFlags::empty(), action, self.mtm()
                        )
                    };
                    command.setWantsPriorityOverSystemBehavior(true);
                    commands.push(command);
                }
            }
            if commands.is_empty() {
                inherited
            } else {
                if let Some(old) = inherited {
                    commands.extend(old.to_vec());
                }
                Some(NSArray::from_retained_slice(&commands))
            }
        }

        #[unsafe(method(canPerformAction:withSender:))]
        fn can_perform(&self, action: Sel, sender: Option<&AnyObject>) -> bool {
            self.accepts(action).unwrap_or_else(|| {
                // SAFETY: Pass unrelated selectors and their original senders to UITextField unchanged.
                unsafe { msg_send![super(self), canPerformAction: action, withSender: sender] }
            })
        }

        #[unsafe(method(peelUp:))]
        fn up(&self, _: &UIKeyCommand) {
            self.route(sel!(peelUp:), Input::Up);
        }

        #[unsafe(method(peelDown:))]
        fn down(&self, _: &UIKeyCommand) {
            self.route(sel!(peelDown:), Input::Down);
        }

        #[unsafe(method(peelCancel:))]
        fn cancel(&self, _: &UIKeyCommand) {
            self.route(sel!(peelCancel:), Input::Cancel);
        }
    }
);

impl Field {
    pub(super) fn create(mtm: MainThreadMarker, key: Key) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Bindings {
            key,
            navigate: Cell::new(false),
            cancel: Cell::new(false),
        });
        // SAFETY: This field inherits UITextField's default initializer.
        unsafe { msg_send![super(this), init] }
    }

    pub(super) fn bind(&self, navigate: bool, cancel: bool) {
        self.ivars().navigate.set(navigate);
        self.ivars().cancel.set(cancel);
    }

    fn accepts(&self, action: Sel) -> Option<bool> {
        let bound = if action == sel!(peelCancel:) {
            self.ivars().cancel.get()
        } else if action == sel!(peelUp:) || action == sel!(peelDown:) {
            self.ivars().navigate.get()
        } else {
            return None;
        };
        Some(bound && self.isEnabled() && self.markedTextRange().is_none())
    }

    fn route(&self, action: Sel, input: Input) {
        if self.isFirstResponder() && self.accepts(action) == Some(true) {
            send(Event::Input(self.ivars().key, input));
        }
    }
}
