use super::{Mounted, Widget};
use crate::{Key, Node, SecretText};
use objc2::DefinedClass;
use objc2_app_kit::{NSSecureTextField, NSTextField, NSWindow};
use objc2_foundation::{NSRange, NSString};
use std::collections::HashMap;

pub(super) struct Carried {
    key: Key,
    value: SecretText,
    focused: bool,
}

pub(super) fn masked(field: &NSTextField) -> bool {
    field.downcast_ref::<NSSecureTextField>().is_some()
}

pub(super) fn carry<A>(
    key: Key,
    mounted: &Mounted,
    window: &NSWindow,
    node: Option<&Node<A>>,
) -> Option<Carried> {
    let Widget::Field(field, _, _) = &mounted.widget else {
        return None;
    };
    let clear = mounted.target.ivars().secure.get()?;
    node.filter(|node| node.control.secure_clear() == Some(clear))?;
    Some(Carried {
        key,
        value: SecretText::new(field.stringValue().to_string()),
        focused: mounted.focused(window.firstResponder().as_deref()),
    })
}

pub(super) fn restore(carried: Vec<Carried>, mounted: &HashMap<Key, Mounted>, window: &NSWindow) {
    for carried in carried {
        let Some(Widget::Field(field, _, _)) = mounted.get(carried.key).map(|m| &m.widget) else {
            continue;
        };
        let value = NSString::from_str(carried.value.expose());
        field.setStringValue(&value);
        if carried.focused && window.makeFirstResponder(Some(field)) {
            if let Some(editor) = field.currentEditor() {
                editor.setSelectedRange(NSRange::new(value.length(), 0));
                if let Some(undo) = editor.undoManager() {
                    undo.removeAllActions();
                }
            }
        }
    }
}
