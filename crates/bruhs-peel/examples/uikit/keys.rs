use super::{control, press};
use objc2::{rc::Retained, MainThreadOnly};
use objc2_foundation::{NSRange, NSString};
use objc2_ui_kit::*;

fn shortcut(field: &UITextField, input: &NSString) -> Option<Retained<UIKeyCommand>> {
    field
        .keyCommands()
        .into_iter()
        .flat_map(|commands| commands.to_vec())
        .find(|command| {
            command.input().as_deref() == Some(input)
                && command.modifierFlags().is_empty()
                && command.wantsPriorityOverSystemBehavior()
        })
}

fn command(field: &UITextField, input: &NSString) -> Retained<UIKeyCommand> {
    shortcut(field, input).expect("missing unmodified search key command")
}

fn route(field: &UITextField, command: &UIKeyCommand, marked: bool) {
    let app = UIApplication::sharedApplication(field.mtm());
    // SAFETY: The text field supplied this command and its one-argument action.
    unsafe {
        let action = command.action().expect("key command selector");
        assert_eq!(
            field.canPerformAction_withSender(action, Some(command)),
            !marked
        );
        if marked {
            app.sendAction_to_from_forEvent(action, Some(field), Some(command), None);
        } else {
            assert!(app.sendAction_to_from_forEvent(action, None, Some(command), None));
        }
    }
}

pub(super) fn check(root: &UIView) {
    press(root, "search-inbox");
    let field = control(root, "search")
        .expect("search field")
        .downcast::<UITextField>()
        .expect("field");
    assert!(field.isFirstResponder());
    // SAFETY: UIKit owns these process-lifetime key inputs.
    let (up, down, escape) = unsafe { (UIKeyInputUpArrow, UIKeyInputDownArrow, UIKeyInputEscape) };
    let commands = [up, down, escape].map(|input| command(&field, input));
    for text in ["かな", "拼音", "main"] {
        field.setText(None);
        field.sendActionsForControlEvents(UIControlEvents::EditingChanged);
        let marked = NSString::from_str(text);
        field.setMarkedText_selectedRange(Some(&marked), NSRange::new(marked.length(), 0));
        assert!(field.markedTextRange().is_some());
        let selection = || {
            control(root, "results")
                .and_then(|view| view.downcast::<UITableView>().ok())
                .and_then(|table| table.indexPathForSelectedRow())
                .map(|path| path.row())
        };
        let before = selection();
        if text == "main" {
            assert_eq!(before, Some(1));
        }
        for (input, key) in [up, down, escape].into_iter().zip(&commands) {
            assert!(shortcut(&field, input).is_none());
            route(&field, key, true);
            assert_eq!(selection(), before);
        }
        assert!(field
            .delegate()
            .expect("search delegate")
            .textFieldShouldReturn(&field));
        assert!(field.markedTextRange().is_some());
        assert!(field.isFirstResponder());
        field.unmarkText();
    }
    field.setText(Some(&NSString::from_str("main")));
    field.sendActionsForControlEvents(UIControlEvents::EditingChanged);
    let table = control(root, "results")
        .expect("results")
        .downcast::<UITableView>()
        .expect("table");
    let selected = || {
        table
            .indexPathForSelectedRow()
            .expect("visible search selection")
            .row()
    };
    assert_eq!(selected(), 1);
    for (key, expected) in [(up, 1), (down, 3), (down, 4), (up, 3)] {
        route(&field, &command(&field, key), false);
        assert_eq!(selected(), expected);
        assert!(field.isFirstResponder());
    }
    assert!(!field
        .delegate()
        .expect("search delegate")
        .textFieldShouldReturn(&field));
    assert_eq!(
        control(root, "title")
            .expect("opened thread")
            .downcast::<UILabel>()
            .expect("title label")
            .text()
            .expect("title")
            .to_string(),
        "Prepare release"
    );
    press(root, "back");
    let field = control(root, "search")
        .expect("restored search")
        .downcast::<UITextField>()
        .expect("field");
    assert!(field.becomeFirstResponder());
    route(&field, &command(&field, escape), false);
    assert!(control(root, "search").is_none());
    assert!(control(root, "directory").is_some());
}
