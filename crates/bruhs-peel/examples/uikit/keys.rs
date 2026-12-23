#[path = "catalog_refresh.rs"]
pub(crate) mod catalog_refresh;
#[path = "field_refresh.rs"]
pub(crate) mod field_refresh;
use super::{control, press};
use crate::live::review::{hold_at, verify_notice};
use objc2::{rc::Retained, MainThreadOnly};
use objc2_foundation::{NSRange, NSString};
use objc2_ui_kit::*;
use std::{cell::Cell, time::Instant};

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

pub(super) fn command(field: &UITextField, input: &NSString) -> Retained<UIKeyCommand> {
    shortcut(field, input).expect("missing unmodified search key command")
}

pub(super) fn route(field: &UITextField, command: &UIKeyCommand, marked: bool) {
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

pub(super) fn directory() -> bool {
    std::env::args().any(|arg| arg == "--paired-navigation")
}

pub(super) fn pin() -> bool {
    std::env::args().any(|arg| arg == "--paired-pin")
}

pub(crate) fn configure(
    entries: &mut Vec<bruhs_models::mobile::MobileThread>,
    conn: &mut bruhs_peel::companion::pages::Connection,
) {
    use bruhs_peel::companion::paired::Failure;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    if directory() {
        for i in 1..=24 {
            let mut thread = entries[1].clone();
            thread.id = format!("trail-{i}");
            thread.title = format!("Trail {i}");
            thread.updated_at_ms = thread.updated_at_ms.saturating_sub(i * 60_000);
            entries.push(thread);
        }
    }
    if pin() {
        let calls = AtomicUsize::new(0);
        conn.save_pin = Some(Arc::new(move |id, value| {
            assert_eq!(id, "phone-3");
            let i = calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(value, i < 2);
            match i {
                0 | 2 => Err(Failure::Storage),
                1 | 3 => Ok(()),
                _ => panic!("unexpected pin write"),
            }
        }));
    }
}

fn table(root: &UIView) -> Retained<UITableView> {
    control(root, "results")
        .expect("results")
        .downcast::<UITableView>()
        .expect("table")
}

fn expect_visible(list: &UITableView, expected: isize) {
    list.layoutIfNeeded();
    let path = list.indexPathForSelectedRow().expect("selection");
    assert_eq!(path.row(), expected);
    let frame = list.rectForRowAtIndexPath(&path);
    let top = frame.origin.y - list.bounds().origin.y;
    let bottom = top + frame.size.height;
    let height = list.bounds().size.height;
    println!("RESULT_SELECTED row={expected} top={top} bottom={bottom} height={height}");
    assert!(
        top >= -1. && bottom <= height + 1.,
        "selected result is outside the visible list"
    );
    let cell = super::row(list, expected);
    assert!(cell.isSelected() && cell.isAccessibilityElement(list.mtm()));
    // SAFETY: UIKit owns the process-lifetime selected trait.
    let selected = unsafe { UIAccessibilityTraitSelected };
    assert_ne!(cell.accessibilityTraits(list.mtm()) & selected, 0);
    assert_eq!(
        list.visibleCells()
            .iter()
            .filter(|row| row.accessibilityTraits(list.mtm()) & selected != 0)
            .count(),
        1,
        "only the current result should announce selection"
    );
    println!(
        "RESULT_ACCESS selected=true name={}",
        *cell.accessibilityLabel(list.mtm()).expect("result name")
    );
}

pub(super) fn navigate(root: &UIView) -> Option<&'static str> {
    thread_local! {static STEP:Cell<u8>=const{Cell::new(0)};}
    let stage = STEP.get();
    if stage == 0 {
        control(root, "filter")?;
        press(root, "filter");
        press(root, "projects");
        let list = table(root);
        super::check_state(&super::row(&list, 0), Some(true));
        crate::ios::select_first(&list);
        super::check_state(&super::row(&list, 0), Some(false));
        press(root, "search-inbox");
        STEP.set(1);
        return None;
    }
    let field = control(root, "search")
        .expect("search")
        .downcast::<UITextField>()
        .expect("field");
    let list = table(root);
    // SAFETY: UIKit owns these process-lifetime key inputs.
    let (up, down, escape) = unsafe { (UIKeyInputUpArrow, UIKeyInputDownArrow, UIKeyInputEscape) };
    let press_key = |input| route(&field, &command(&field, input), false);
    match stage {
        1 => {
            assert!(field.isFirstResponder());
            let marked = NSString::from_str("かな");
            field.setMarkedText_selectedRange(Some(&marked), NSRange::new(marked.length(), 0));
            for input in [down, up, escape] {
                assert!(shortcut(&field, input).is_none());
            }
            assert!(field
                .delegate()
                .expect("delegate")
                .textFieldShouldReturn(&field));
            assert!(field.markedTextRange().is_some());
            field.unmarkText();
            field.setText(Some(&NSString::from_str("Garden")));
            field.sendActionsForControlEvents(UIControlEvents::EditingChanged);
        }
        2 => {
            assert_eq!(list.numberOfRowsInSection(0), 27);
            let heading = super::row(&list, 0);
            super::check_state(&heading, None);
            // SAFETY: UIKit owns the process-lifetime header trait.
            let header = unsafe { UIAccessibilityTraitHeader };
            assert_ne!(heading.accessibilityTraits(root.mtm()) & header, 0);
            crate::ios::select_first(&list);
            assert_eq!(list.numberOfRowsInSection(0), 27);
            expect_visible(&list, 1);
            if std::env::args().any(|arg| arg == "--refine-search") {
                STEP.set(4);
                return None;
            }
            let start = Instant::now();
            for _ in 1..26 {
                press_key(down);
                assert!(field.isFirstResponder());
            }
            println!("RESULT_DOWN us={}", start.elapsed().as_micros());
        }
        3 => {
            if hold_at("down") {
                return None;
            }
            expect_visible(&list, 26);
            super::visible_label(&super::row(&list, 26), "Trail 24");
            press_key(down);
            expect_visible(&list, 26);
            for _ in 1..26 {
                press_key(up);
            }
            press_key(up);
        }
        4 => {
            if hold_at("up") {
                return None;
            }
            expect_visible(&list, 1);
            let mut offset = list.contentOffset();
            offset.y = list.contentSize().height - list.bounds().size.height;
            list.setContentOffset(offset);
            field.setText(Some(&NSString::from_str("Garde")));
            field.sendActionsForControlEvents(UIControlEvents::EditingChanged);
        }
        5 => {
            if hold_at("query") {
                return None;
            }
            expect_visible(&list, 1);
            press_key(down);
            assert!(!field
                .delegate()
                .expect("delegate")
                .textFieldShouldReturn(&field));
            assert_eq!(
                control(root, "title")
                    .expect("thread title")
                    .downcast::<UILabel>()
                    .expect("title label")
                    .text()
                    .expect("title value")
                    .to_string(),
                "Check the map"
            );
            press(root, "back");
        }
        _ => {
            assert_eq!(field.text().expect("restored query").to_string(), "Garde");
            expect_visible(&list, 2);
            assert!(field.becomeFirstResponder());
            press_key(escape);
            assert!(control(root, "search").is_none());
            assert_eq!(list.numberOfRowsInSection(0), 1);
            super::check_state(&super::row(&list, 0), Some(false));
            return Some("paired-navigation");
        }
    }
    STEP.set(stage + 1);
    None
}

pub(super) fn check_pin(root: &UIView) -> Option<&'static str> {
    thread_local! {static STEP:Cell<u8>=const{Cell::new(0)};}
    let stage = STEP.get();
    let expected = |label: &str| {
        let button = control(root, "pin").expect("pin");
        assert_eq!(
            button
                .accessibilityLabel(root.mtm())
                .expect("pin name")
                .to_string(),
            label
        );
        let icon = button
            .downcast_ref::<UIButton>()
            .expect("button")
            .currentImage()
            .expect("pin icon");
        // SAFETY: The image is retained on the UIKit thread.
        let edge = unsafe { icon.size().width };
        if peel::ios_text_scale() >= 2. {
            assert!(
                (32. ..=36.).contains(&edge),
                "pin glyph did not follow Dynamic Type"
            );
        } else if peel::ios_text_scale() == 1. {
            assert_eq!(edge, 16.);
        }
        let size = button.bounds().size;
        assert!(size.width >= 44. && size.height >= 44.);
    };
    match stage {
        0 => {
            control(root, "results")?;
            if hold_at("paired-directory") {
                return None;
            }
            crate::ios::select_first(&table(root));
        }
        1 => {
            control(root, "history")?;
            expected("Pin");
            press(root, "pin");
        }
        2 => {
            if hold_at("failed") {
                return None;
            }
            expected("Pin");
            let font = verify_notice(root, "pin-error", "Couldn’t update the pin.");
            println!("PIN_NOTICE font={font}");
            press(root, "pin");
            expected("Unpin");
            assert!(control(root, "pin-error").is_none());
        }
        3 => {
            if hold_at("pinned") {
                return None;
            }
            press(root, "pin");
            expected("Unpin");
            verify_notice(root, "pin-error", "Couldn’t update the pin.");
            press(root, "back");
        }
        4 => {
            let list = table(root);
            let row = super::row(&list, 0);
            assert!(row
                .accessibilityLabel(root.mtm())
                .expect("thread name")
                .to_string()
                .contains("Pinned"));
            assert!(control(root, "pin-error").is_none());
            crate::ios::select_first(&list);
        }
        _ => {
            expected("Unpin");
            assert!(control(root, "pin-error").is_none());
            press(root, "pin");
            expected("Pin");
            return Some("paired-pin");
        }
    }
    STEP.set(stage + 1);
    None
}
