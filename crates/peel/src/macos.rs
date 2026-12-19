#[path = "apple_text.rs"]
mod apple_text;
mod area;
mod cells;
mod chrome;
mod decoration;
mod disclosure;
mod divider;
mod document;
mod drawing;
#[cfg(feature = "reference-appkit")]
mod drawn;
mod editor;
mod gutter;
mod metal;
mod rows;
mod scrollbar;
mod style;
#[cfg(feature = "webview")]
pub(super) mod web;
use crate::{App, Completion, Control, Input, Key, Node, Role, Rows, Session};
use crate::{Shortcut, ShortcutKey, ShortcutRelease, Theme};

use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSArray, NSIndexSet, NSNotification, NSObject, NSObjectProtocol, NSPoint,
    NSRect, NSSize, NSString,
};
use std::{any::Any, cell::RefCell, collections::HashMap, io, rc::Rc};

enum Event {
    Row(crate::RowPointer),
    Range(Retained<NSEvent>),
    CancelRange,
    ScrollbarHover(Key, bool),
    Wheel(Retained<NSEvent>),
    DocumentKey(Retained<NSEvent>),
    Shortcut(Shortcut, u16, bool),
    Release(ShortcutRelease),
    Character(char),
    DialogButton(DialogKey),
    Input(Key, Input),
    RowAction(Key, u64, Key, NSRect),
    #[cfg(feature = "reference-appkit")]
    DrawnPress(Key),
    Drawing(Key, crate::DrawEvent),
    Resize,
    Active(bool),
    Local,
    Dismiss,
    Alert(String),
    Ready(Box<dyn Any>),
}
enum DialogKey {
    Move(Input),
    Tab { reverse: bool },
    Activate,
    Cancel,
}

fn dialog_key(event: &NSEvent) -> Option<DialogKey> {
    let flags = event.modifierFlags();
    if event.r#type() != NSEventType::KeyDown
        || flags.intersects(
            NSEventModifierFlags::Command
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option,
        )
    {
        return None;
    }
    let reverse = flags.contains(NSEventModifierFlags::Shift);
    match event.keyCode() {
        48 => Some(DialogKey::Tab { reverse }),
        123 if !reverse => Some(DialogKey::Move(Input::Left)),
        124 if !reverse => Some(DialogKey::Move(Input::Right)),
        126 if !reverse => Some(DialogKey::Move(Input::Up)),
        125 if !reverse => Some(DialogKey::Move(Input::Down)),
        115 if !reverse => Some(DialogKey::Move(Input::Home)),
        119 if !reverse => Some(DialogKey::Move(Input::End)),
        36 | 76 if !reverse && !event.isARepeat() => Some(DialogKey::Activate),
        53 if !reverse && !event.isARepeat() => Some(DialogKey::Cancel),
        _ => None,
    }
}
type Handler = Rc<dyn Fn(Event) -> bool>;
thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const {RefCell::new(None)};
}

fn send(event: Event) -> bool {
    let handler = HANDLER.with_borrow(Clone::clone);
    handler.is_some_and(|handle| handle(event))
}

fn named_key(code: u16) -> Option<ShortcutKey> {
    Some(match code {
        36 | 76 => ShortcutKey::Enter,
        48 => ShortcutKey::Tab,
        53 => ShortcutKey::Escape,
        51 => ShortcutKey::Backspace,
        115 => ShortcutKey::Home,
        119 => ShortcutKey::End,
        114 => ShortcutKey::Insert,
        117 => ShortcutKey::Delete,
        126 => ShortcutKey::Up,
        125 => ShortcutKey::Down,
        123 => ShortcutKey::Left,
        124 => ShortcutKey::Right,
        116 => ShortcutKey::PageUp,
        121 => ShortcutKey::PageDown,
        122 => ShortcutKey::Function(1),
        120 => ShortcutKey::Function(2),
        99 => ShortcutKey::Function(3),
        118 => ShortcutKey::Function(4),
        96 => ShortcutKey::Function(5),
        97 => ShortcutKey::Function(6),
        98 => ShortcutKey::Function(7),
        100 => ShortcutKey::Function(8),
        101 => ShortcutKey::Function(9),
        109 => ShortcutKey::Function(10),
        103 => ShortcutKey::Function(11),
        111 => ShortcutKey::Function(12),
        105 => ShortcutKey::Function(13),
        107 => ShortcutKey::Function(14),
        113 => ShortcutKey::Function(15),
        106 => ShortcutKey::Function(16),
        64 => ShortcutKey::Function(17),
        79 => ShortcutKey::Function(18),
        80 => ShortcutKey::Function(19),
        90 => ShortcutKey::Function(20),
        _ => return None,
    })
}

fn shortcut(event: &NSEvent) -> Option<Shortcut> {
    let flags = event.modifierFlags();
    if event.r#type() != NSEventType::KeyDown
        || !flags.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Option)
        || flags.contains(NSEventModifierFlags::Control)
    {
        return None;
    }
    let primary = flags.contains(NSEventModifierFlags::Command);
    let shift = flags.contains(NSEventModifierFlags::Shift);
    let alt = flags.contains(NSEventModifierFlags::Option);
    let key = if let Some(key) = named_key(event.keyCode()) {
        key
    } else {
        let chars = event.charactersIgnoringModifiers()?.to_string();
        let mut chars = chars.chars();
        let ch = chars.next()?;
        if chars.next().is_some() || ch.is_control() {
            return None;
        }
        match ch {
            '\u{f704}'..='\u{f71b}' => {
                ShortcutKey::Function(u8::try_from(u32::from(ch) - 0xf704).ok()? + 1)
            }
            '\u{f700}'..='\u{f8ff}' => return None,
            _ => {
                return Some(Shortcut {
                    primary,
                    ..Shortcut::character(ch, shift, alt)
                })
            }
        }
    };
    Some(Shortcut {
        primary,
        key,
        shift,
        alt,
    })
}

fn release(event: &NSEvent) {
    match event.r#type() {
        NSEventType::KeyUp => {
            send(Event::Release(ShortcutRelease::Key(event.keyCode())));
        }
        NSEventType::FlagsChanged => {
            let flags = event.modifierFlags();
            for (flag, release) in [
                (NSEventModifierFlags::Command, ShortcutRelease::Primary),
                (NSEventModifierFlags::Option, ShortcutRelease::Alt),
                (NSEventModifierFlags::Shift, ShortcutRelease::Shift),
            ] {
                if !flags.contains(flag) {
                    send(Event::Release(release));
                }
            }
        }
        _ => {}
    }
}

#[derive(Default)]
struct Surface {
    bar: Option<crate::TitleBar>,
    fills: RefCell<Vec<crate::Background>>,
    dialog: std::cell::Cell<Option<crate::Rect>>,
    backdrop: std::cell::Cell<Option<(crate::Rgb, u8)>>,
    reading: RefCell<Reading>,
}

#[derive(Default)]
struct Reading {
    order: Vec<Key>,
    areas: Vec<Key>,
}

define_class!(
    // SAFETY: AppKit dispatches events on the main thread. Modifiers belong to
    // this dispatch only, including during nested tracking or input methods.
    #[unsafe(super=NSWindow)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelWindow"]
    #[ivars=std::cell::Cell<bool>]
    struct PeelWindow;

    impl PeelWindow {
        #[cfg(feature = "test-support")]
        #[unsafe(method(isKeyWindow))]
        fn is_key(&self) -> bool {
            // SAFETY: NSWindow implements isKeyWindow with no arguments.
            ASSUME_KEY.load(std::sync::atomic::Ordering::Relaxed) || unsafe { msg_send![super(self), isKeyWindow] }
        }

        #[cfg(feature = "test-support")]
        #[unsafe(method(isMainWindow))]
        fn is_main(&self) -> bool {
            // SAFETY: NSWindow implements isMainWindow with no arguments.
            ASSUME_KEY.load(std::sync::atomic::Ordering::Relaxed) || unsafe { msg_send![super(self), isMainWindow] }
        }

        #[unsafe(method(makeFirstResponder:))]
        fn make_first_responder(&self, responder: Option<&NSResponder>) -> bool {
            // SAFETY: Forward the same optional responder to NSWindow's implementation.
            let made: bool = unsafe { msg_send![super(self), makeFirstResponder: responder] };
            if let Some(responder) = responder.filter(|_| made) {
                area::reveal(responder);
            }
            made
        }

        #[unsafe(method(sendEvent:))]
        fn deliver(&self, event:&NSEvent) {
            release(event);
            if event.r#type()==NSEventType::KeyDown && self.firstResponder().as_deref().and_then(|v| v.downcast_ref::<drawing::Canvas>()).is_some_and(|view| view.key(event)) { return; }
            if matches!(event.r#type(),NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged | NSEventType::LeftMouseUp)
                && send(Event::Range(objc2::Message::retain(event))) {return;}
            if event.r#type()==NSEventType::KeyDown && event.keyCode()==53 && send(Event::CancelRange) {return;}
            if event.r#type()==NSEventType::ScrollWheel && send(Event::Wheel(objc2::Message::retain(event))) {return;}
            if event.r#type()==NSEventType::KeyDown &&
                self.firstResponder().as_deref().is_some_and(document::is_document) &&
                send(Event::DocumentKey(objc2::Message::retain(event))) {return;}
            if !event.modifierFlags().contains(NSEventModifierFlags::Command)
                && event.modifierFlags().contains(NSEventModifierFlags::Option)
                && shortcut(event).is_some_and(|key|send(Event::Shortcut(key,event.keyCode(),event.isARepeat()))) {return;}
            if dialog_key(event).is_some_and(|key| send(Event::DialogButton(key))) {
                return;
            }
            let modifiers = NSEventModifierFlags::Command | NSEventModifierFlags::Shift
                | NSEventModifierFlags::Control | NSEventModifierFlags::Option;
            if event.r#type() == NSEventType::KeyDown && !event.isARepeat()
                && !event.modifierFlags().intersects(modifiers)
                && event.characters().is_some_and(|s| {
                    if s.length() != 1 { return false; }
                    let c = char::from_u32(u32::from(s.characterAtIndex(0)));
                    c.is_some_and(|c| c.is_ascii_graphic() && send(Event::Character(c)))
                }) { return; }
            let previous=self.ivars().replace(event.modifierFlags().contains(NSEventModifierFlags::Shift));
            // SAFETY: Forward AppKit's original event without retaining it.
            unsafe {let _: ()=msg_send![super(self), sendEvent:event];}
            self.ivars().set(previous);
        }
    }
);

#[cfg(feature = "test-support")]
pub(crate) static ASSUME_KEY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "test-support")]
fn assumed_key() -> bool {
    ASSUME_KEY.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(not(feature = "test-support"))]
fn assumed_key() -> bool {
    false
}

fn shifted(view: &NSView) -> bool {
    view.window()
        .and_then(|window| window.downcast::<PeelWindow>().ok())
        .is_some_and(|window| window.ivars().get())
}

define_class!(
    // SAFETY: AppKit invokes drawRect: on the main thread inside a graphics context.
    #[unsafe(super=NSView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelContentView"]
    #[ivars=Surface]
    struct Content;

    impl Content {
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_shortcut(&self, event: &NSEvent) -> bool {
            event.modifierFlags().contains(NSEventModifierFlags::Command) && shortcut(event).is_some_and(|key| send(Event::Shortcut(key, event.keyCode(), event.isARepeat())))
                // SAFETY: Forward the same event to the inherited NSView method.
                || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }

        #[unsafe(method(mouseDown:))]
        fn click(&self,event:&NSEvent) {
            if let Some(b)=self.ivars().dialog.get() {
                let p=self.convertPoint_fromView(event.locationInWindow(),None);
                let y=self.bounds().size.height-p.y;
                if p.x<b.x || p.x>=b.x+b.width || y<b.y || y>=b.y+b.height {
                    send(Event::Dismiss);
                }
                return;
            }
            if let (Some(bar), Some(window)) = (self.ivars().bar, self.window()) {
                let point = self.convertPoint_fromView(event.locationInWindow(),None);
                let y = self.bounds().size.height - point.y;
                let height = window.standardWindowButton(NSWindowButton::CloseButton)
                    .map_or(0., |button| button.frame().size.height);
                if (0.0..2. * f64::from(bar.buttons.1) + height).contains(&y)
                    && !window.styleMask().contains(NSWindowStyleMask::FullScreen)
                {
                    window.performWindowDragWithEvent(event);
                    return;
                }
            }
            // SAFETY: The event was supplied to this view by AppKit.
            unsafe {let _: ()=msg_send![super(self),mouseDown:event];}
        }
        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray>> {
            // SAFETY: NSView supplies its accessible subviews on the main thread.
            let children: Option<Retained<NSArray>> = unsafe { msg_send![super(self), accessibilityChildren] };
            in_reading_order(&self.ivars().reading.borrow(), children)
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, dirty: NSRect) {
            if let Some((color, alpha)) = self.ivars().backdrop.get() {
                style::color(color).colorWithAlphaComponent(f64::from(alpha) / 255.).setFill();
                NSRectFillUsingOperation(dirty, NSCompositingOperation::SourceOver);
            } else if let Some(window) = self.window() {
                window.backgroundColor().setFill();
                NSRectFill(dirty);
            }
            paint_fills(&self.ivars().fills.borrow(),Some(self.bounds().size.height));
        }
    }
);

fn in_reading_order(
    reading: &Reading,
    children: Option<Retained<NSArray>>,
) -> Option<Retained<NSArray>> {
    let children = children?;
    if reading.areas.is_empty() {
        return Some(children);
    }
    let id = |child: &objc2::runtime::AnyObject| {
        let view = child.downcast_ref::<NSView>()?;
        NSAccessibility::accessibilityIdentifier(view).map(|id| id.to_string())
    };
    let rank = |child: &objc2::runtime::AnyObject| {
        let id = id(child)?;
        reading.order.iter().position(|key| *key == id)
    };
    let (areas, mut ordered): (Vec<_>, Vec<_>) = children.to_vec().into_iter().partition(|child| {
        child.downcast_ref::<NSScrollView>().is_some()
            && id(child).is_some_and(|id| reading.areas.iter().any(|key| *key == id))
    });
    for area in areas {
        let Some(place) = rank(&area) else {
            ordered.push(area);
            continue;
        };
        let at = ordered
            .iter()
            .position(|child| rank(child).is_some_and(|rank| rank > place))
            .unwrap_or(ordered.len());
        ordered.insert(at, area);
    }
    Some(NSArray::from_retained_slice(&ordered))
}

define_class!(
    // SAFETY: The key is immutable and AppKit delivers keyDown: on the main thread.
    #[unsafe(super=NSTableView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelListView"]
    #[ivars=Retained<Target>]
    struct ListView;

    impl ListView {
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            // SAFETY: AppKit calls this on the main thread and objc2 retains the superview.
            let parent = unsafe { self.superview() };
            let local = self.convertPoint_fromView(point, parent.as_deref());
            let header = self.subviews().to_vec().into_iter().rev().find_map(|view| {
                (view.downcast_ref::<NSTableRowView>().is_none() && !view.isHidden())
                    .then(|| view.hitTest(local))
                    .flatten()
            });
            // SAFETY: Other points keep NSTableView's own hit testing.
            header.or_else(|| unsafe { msg_send![super(self), hitTest: point] })
        }

        #[unsafe(method(drawBackgroundInClipRect:))]
        fn draw_background(&self, clip: NSRect) {
            // SAFETY: Forwards the same clip rect to NSTableView's own drawBackgroundInClipRect: on the main thread.
            unsafe { let _: () = msg_send![super(self), drawBackgroundInClipRect: clip]; }
            paint_fills(&self.ivars().ivars().header_fills.borrow(), None);
        }

        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray>> {
            // SAFETY: NSTableView supplies its rows, columns and header view.
            let rows: Option<Retained<NSArray>> = unsafe { msg_send![super(self), accessibilityChildren] };
            self.header_controls_then(rows)
        }

        #[unsafe(method_id(accessibilityChildrenInNavigationOrder))]
        fn accessibility_navigation(&self) -> Option<Retained<NSArray>> {
            // SAFETY: NSTableView supplies its rows in navigation order.
            let rows: Option<Retained<NSArray>> =
                unsafe { msg_send![super(self), accessibilityChildrenInNavigationOrder] };
            self.header_controls_then(rows)
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let modifiers = NSEventModifierFlags::Command | NSEventModifierFlags::Option
                | NSEventModifierFlags::Control | NSEventModifierFlags::Shift;
            let press = &self.ivars().ivars().press;
            press.take();
            if let Some((index, at)) = self.menu_mark_hit(event) {
                if let Some(menu) = self.ivars().menu_at(index) {
                    menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(self));
                    return;
                }
            }
            if !event.modifierFlags().intersects(modifiers) {
                if let Some(input) = self.row_hit(event) {
                    if let Some(window) = self.window() {
                        window.makeFirstResponder(Some(self));
                    }
                    if let Some(id) = self.draggable(&input) {
                        if let Some((x,y)) = self.pointer(event) {
                            send(Event::Row(crate::RowPointer::Press(self.ivars().ivars().key,id,x,y)));
                        }
                    }
                    press.replace(Some(input));
                    return;
                }
            }
            if event.clickCount() == 2 && !event.modifierFlags().intersects(modifiers) {
                let point = self.convertPoint_fromView(event.locationInWindow(), None);
                if let Some(id) = self.ivars().id_at(self.rowAtPoint(point)) {
                    if send(Event::Input(self.ivars().ivars().key, Input::DoubleClick(id))) {
                        return;
                    }
                }
            }
            // SAFETY: Pass unhandled native clicks to the NSTableView implementation.
            unsafe { let _: () = msg_send![super(self), mouseDown: event]; }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let press = &self.ivars().ivars().press;
            if let Some(input) = press.take() {
                let title = self.draggable(&input).is_some();
                press.set(Some(input));
                if title {
                    if let Some((x,y)) = self.pointer(event) {
                        send(Event::Row(crate::RowPointer::Move(x,y)));
                    }
                }
                return;
            }
            // SAFETY: Standard native rows keep NSTableView tracking.
            unsafe { let _: () = msg_send![super(self), mouseDragged: event]; }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let target = self.ivars().ivars();
            if let Some(input) = target.press.take() {
                if self.draggable(&input).is_some() && self.pointer(event).is_some_and(|(x,y)|
                    send(Event::Row(crate::RowPointer::Release(x,y)))) {return;}
                if self.row_hit(event).as_ref() == Some(&input) {
                    send(Event::Input(target.key, input));
                }
                return;
            }
            // SAFETY: Forward native tracking for standard rows.
            unsafe { let _: () = msg_send![super(self), mouseUp: event]; }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            self.ivars().track_hover(self, Some(event.locationInWindow()));
            // SAFETY: Forward the same event to NSTableView's own handling.
            unsafe { let _: () = msg_send![super(self), mouseMoved: event]; }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, event: &NSEvent) {
            self.ivars().track_hover(self, None);
            // SAFETY: Forward the same event to NSTableView's own handling.
            unsafe { let _: () = msg_send![super(self), mouseExited: event]; }
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            // SAFETY: Forward the same event so the enclosing scroll view scrolls.
            unsafe { let _: () = msg_send![super(self), scrollWheel: event]; }
            if self.ivars().ivars().hover.get().is_some() {
                self.ivars().track_hover(self, Some(event.locationInWindow()));
            }
        }

        #[unsafe(method(willOpenMenu:withEvent:))]
        fn will_open_menu(&self, menu: &NSMenu, event: &NSEvent) {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            if let Some(id) = self.ivars().id_at(self.rowAtPoint(point)) {
                self.ivars().set_menu_open(self, Some(id));
            }
            // SAFETY: Forward to NSTableView, which outlines the clicked row.
            unsafe { let _: () = msg_send![super(self), willOpenMenu: menu, withEvent: event]; }
        }

        #[unsafe(method(didCloseMenu:withEvent:))]
        fn did_close_menu(&self, menu: &NSMenu, event: Option<&NSEvent>) {
            self.ivars().set_menu_open(self, None);
            // SAFETY: Forward to NSTableView, which clears its clicked-row outline.
            unsafe { let _: () = msg_send![super(self), didCloseMenu: menu, withEvent: event]; }
        }

        #[unsafe(method_id(menuForEvent:))]
        fn row_menu(&self, event: &NSEvent) -> Option<Retained<NSMenu>> {
            let point = self.convertPoint_fromView(event.locationInWindow(), None);
            self.ivars().menu_at(self.rowAtPoint(point))
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if event.keyCode() == 53 && send(Event::Row(crate::RowPointer::Cancel)) { return; }
            let modifiers = NSEventModifierFlags::Command | NSEventModifierFlags::Option
                | NSEventModifierFlags::Control;
            if self.ivars().ivars().wrap.get()
                && matches!(event.keyCode(), 125 | 126)
                && !event.modifierFlags().intersects(modifiers | NSEventModifierFlags::Shift)
                && send(Event::Input(self.ivars().ivars().key, if event.keyCode()==125 {Input::Down} else {Input::Up})) {
                return;
            }
            if event.keyCode() == 49
                && !event.modifierFlags().intersects(modifiers | NSEventModifierFlags::Shift)
                && send(Event::Input(self.ivars().ivars().key, Input::ToggleCheck)) {
                return;
            }
            if event.keyCode() == 120
                && !event.modifierFlags().intersects(modifiers | NSEventModifierFlags::Shift)
                && send(Event::Input(self.ivars().ivars().key, Input::EditRow)) {
                return;
            }
            if event.keyCode() == 109 && event.modifierFlags().contains(NSEventModifierFlags::Shift)
                && !event.modifierFlags().intersects(modifiers) {
                let row = self.selectedRow();
                if let Some(menu) = self.ivars().menu_at(row) {
                    let rect = self.rectOfRow(row);
                    let id = self.ivars().id_at(row);
                    self.ivars().set_menu_open(self, id);
                    menu.popUpMenuPositioningItem_atLocation_inView(None, NSPoint::new(12., rect.origin.y + rect.size.height), Some(self));
                    self.ivars().set_menu_open(self, None);
                    return;
                }
            }
            if event.keyCode()==53 && send(Event::Input(self.ivars().ivars().key,Input::Cancel)) {return;}
            let enter=if event.modifierFlags().contains(NSEventModifierFlags::Shift) {Input::Extend} else {Input::Activate};
            if matches!(event.keyCode(), 36 | 76)
                && !event.modifierFlags().intersects(modifiers)
                && send(Event::Input(self.ivars().ivars().key, enter)) {
                return;
            }
            // SAFETY: Unhandled events retain NSTableView keyboard behavior.
            unsafe { let _: () = msg_send![super(self), keyDown: event]; }
        }
    }
);

impl ListView {
    fn pointer(&self, event: &NSEvent) -> Option<(f64, f64)> {
        let root = self.window()?.contentView()?;
        let p = root.convertPoint_fromView(event.locationInWindow(), None);
        Some((p.x, root.bounds().size.height - p.y))
    }

    fn header_controls_then(&self, rows: Option<Retained<NSArray>>) -> Option<Retained<NSArray>> {
        let mut header = self
            .subviews()
            .to_vec()
            .into_iter()
            .filter(|view| view.downcast_ref::<NSTableRowView>().is_none() && !view.isHidden())
            .collect::<Vec<_>>();
        if header.is_empty() {
            return rows;
        }
        header.sort_by(|a, b| {
            let (a, b) = (a.frame().origin, b.frame().origin);
            a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
        });
        let mut children = Vec::new();
        for view in header {
            if view.isAccessibilityElement() {
                let object: Retained<objc2::runtime::AnyObject> =
                    Retained::into_super(Retained::into_super(Retained::into_super(view)));
                children.push(object);
            } else if let Some(inner) = view.accessibilityChildren() {
                children.extend(inner.to_vec());
            }
        }
        children.extend(rows.iter().flat_map(|rows| rows.to_vec()));
        Some(NSArray::from_retained_slice(&children))
    }

    fn menu_mark_hit(&self, event: &NSEvent) -> Option<(isize, NSPoint)> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let index = self.rowAtPoint(point);
        let rows = self.ivars().ivars().rows.borrow();
        let (trailing, width) = rows.menu_mark()?;
        let position = usize::try_from(index).ok()?;
        rows.items().get(position)?.commands.as_ref()?;
        let rect = self.rectOfRow(index);
        let column = self.tableColumns().objectAtIndex(0).width();
        let (left, span) = rows
            .card_style()
            .map_or((0., column - rows::SCROLLER_INSET), |card| {
                card.span(column)
            });
        let end = left + span - f64::from(trailing);
        let start = end - f64::from(width);
        let top = rect.origin.y + f64::from(rows.header_height_at(position));
        let bottom = rect.origin.y + rect.size.height;
        (point.x >= start && point.x < end && point.y >= top && point.y < bottom)
            .then_some((index, NSPoint::new(start, bottom)))
    }

    fn draggable(&self, input: &Input) -> Option<u64> {
        let Input::Open(id) = *input else {
            return None;
        };
        let rows = self.ivars().ivars().rows.borrow();
        let header = rows.position(id).and_then(|i| rows.disclosure_at(i));
        header.is_none().then_some(id)
    }

    fn row_hit(&self, event: &NSEvent) -> Option<Input> {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let index = self.rowAtPoint(point);
        let rows = self.ivars().ivars().rows.borrow();
        let item = rows.items().get(usize::try_from(index).ok()?)?;

        let rect = self.rectOfRow(index);
        if !self.mouse_inRect(point, rect) {
            return None;
        }
        if item.is_disclosure() {
            return Some(Input::Open(item.id));
        }
        match item.checked {
            Some(checked)
                if self.mouse_inRect(
                    point,
                    rows::check_rect(rect, item, rows.check_style.is_some()),
                ) =>
            {
                Some(Input::Check(item.id, !checked))
            }
            Some(_) => Some(Input::Open(item.id)),
            None => self
                .ivars()
                .ivars()
                .transfer
                .get()
                .then_some(Input::Open(item.id)),
        }
    }
}

fn paint_fills(fills: &[crate::Background], unflipped_height: Option<f64>) {
    for fill in fills
        .iter()
        .filter(|fill| fill.header_of.is_none())
        .flat_map(crate::Background::layers)
    {
        let b = fill.bounds;
        style::color(fill.color).setFill();
        let rect = NSRect::new(
            NSPoint::new(
                b.x,
                unflipped_height.map_or(b.y, |height| height - b.y - b.height),
            ),
            NSSize::new(b.width, b.height),
        );
        if fill.radius == 0 {
            NSRectFill(rect);
        } else {
            let radius = f64::from(fill.radius).min(b.width / 2.).min(b.height / 2.);
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        }
    }
}

struct TargetState {
    field_caret: std::cell::Cell<Option<crate::Rgb>>,
    field_selection: std::cell::Cell<Option<crate::Rgb>>,
    hover: std::cell::Cell<Option<(u64, Option<usize>)>>,
    menu_open: std::cell::Cell<Option<u64>>,
    reopen: std::cell::Cell<Option<u64>>,
    covered: std::cell::Cell<Option<bool>>,
    held: std::cell::Cell<Option<rows::Held>>,
    transfer: std::cell::Cell<bool>,
    press: std::cell::Cell<Option<Input>>,
    theme: Option<Theme>,
    key: Key,
    rows: RefCell<Rows>,
    column_width: std::cell::Cell<f64>,
    wrap: std::cell::Cell<bool>,
    header_fills: RefCell<Vec<crate::Background>>,
}

define_class!(
    // SAFETY: Plain NSObject subclass with main-thread-only UI state.
    #[unsafe(super=NSObject)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelControlTarget"]
    #[ivars=TargetState]
    struct Target;

    // SAFETY: NSObject implements its base protocol.
    unsafe impl NSObjectProtocol for Target {}
    // SAFETY: All callbacks use AppKit's declared signatures on its main thread.
    unsafe impl NSApplicationDelegate for Target {
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn last_window(&self,_:&NSApplication)->bool {true}

        #[unsafe(method(applicationWillTerminate:))]
        fn terminating(&self, _: &NSNotification) {
            HANDLER.take();
        }
    }
    // SAFETY: The window delegate has no extra invariants.
    unsafe impl NSWindowDelegate for Target {
        #[unsafe(method(windowDidBecomeKey:))]
        fn become_key(&self,_:&NSNotification) {send(Event::Active(true));}

        #[unsafe(method(windowDidResignKey:))]
        fn resign_key(&self,_:&NSNotification) {
            send(Event::Active(false));
            send(Event::CancelRange);
            send(Event::Row(crate::RowPointer::Cancel));
            send(Event::Release(ShortcutRelease::Deactivated));
        }

        #[unsafe(method(windowDidResize:))]
        fn resize(&self,_:&NSNotification) {send(Event::Resize);}

        #[unsafe(method(windowDidEnterFullScreen:))]
        fn entered_full_screen(&self,_:&NSNotification) {send(Event::Resize);}

        #[unsafe(method(windowDidExitFullScreen:))]
        fn exited_full_screen(&self,_:&NSNotification) {send(Event::Resize);}

        #[unsafe(method(windowDidChangeBackingProperties:))]
        fn scale_changed(&self,_:&NSNotification) {send(Event::Resize);}
    }
    // SAFETY: Each control retains a matching target through its Mounted value.
    unsafe impl NSControlTextEditingDelegate for Target {
        #[unsafe(method(controlTextDidBeginEditing:))]
        fn begin(&self, note: &NSNotification) {
            if let Some(field) = note.object().and_then(|o| o.downcast::<NSTextField>().ok()) {
                self.sync_caret(&field);
            }
        }
        #[unsafe(method(controlTextDidEndEditing:))]
        fn blur(&self, _: &NSNotification) {
            send(Event::Input(self.ivars().key, Input::Blur));
        }

        #[unsafe(method(controlTextDidChange:))]
        fn edit(&self, note:&NSNotification) {
            let Some(object)=note.object() else {return};
            if let Ok(field)=object.downcast::<NSTextField>() {
                send(Event::Input(self.ivars().key,Input::Edit(field.stringValue().to_string())));
            }
        }

        #[unsafe(method(control:textView:doCommandBySelector:))]
        unsafe fn command(&self,_:&NSControl,editor:&NSTextView,command:Sel)->bool{
            self.forward(editor,command)
        }
    }
    // SAFETY: The document is read-only. AppKit delivers its link callbacks
    // on the main thread and Mounted retains the target for its lifetime.
    unsafe impl NSTextDelegate for Target {}
    unsafe impl NSTextViewDelegate for Target {
        #[unsafe(method(textView:clickedOnLink:atIndex:))]
        unsafe fn clicked(&self, _: &NSTextView, link: &objc2::runtime::AnyObject, _: usize) -> bool {
            if let Some(id) = link.downcast_ref::<NSString>()
                .and_then(|value| value.to_string().strip_prefix("peel:")?.parse().ok()) {
                send(Event::Input(self.ivars().key, Input::Open(id)));
            }
            true
        }
    }
    // SAFETY: Editing callbacks are provided by NSControlTextEditingDelegate.
    unsafe impl NSTextFieldDelegate for Target {}
    // SAFETY: This data source reads from the snapshot installed before reload.
    unsafe impl NSTableViewDataSource for Target {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn count(&self,_:&NSTableView)->isize {
            isize::try_from(self.ivars().rows.borrow().items().len()).expect("row count")
        }
    }
    // SAFETY: The sender is checked before accessing table state.
    unsafe impl NSTableViewDelegate for Target {
        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, table:&NSTableView, index:isize)->Option<Retained<NSTableRowView>> {
            let rows = self.ivars().rows.borrow();
            let outlined = rows.check_style.is_some() && !rows.fills_check_selection();
            let position = usize::try_from(index).ok();
            let header = position.map_or(0, |i| rows.header_height_at(i));
            let card = position.and_then(|i| rows.card_at(i));
            let flat = rows.selection_style();
            let hover = position.and_then(|i| self.hover_fill(&rows, i));
            let disclosure = position
                .and_then(|i| rows.disclosure_at(i))
                .and(rows.disclosure_style());
            self.ivars().theme.map(|theme| {
                let row = rows::row(table, theme.selection, outlined, header, card, flat, disclosure);
                rows::set_hover_fill(&row, hover);
                row
            })
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn row_height(&self, table:&NSTableView, index:isize)->f64 {
            let rows = self.ivars().rows.borrow();
            if let (Some(style), Some(_)) = (rows.disclosure_style(), self.ivars().theme) {
                if usize::try_from(index).ok().and_then(|i| rows.disclosure_at(i)).is_some() {
                    return (f64::from(style.row_height()) - table.intercellSpacing().height).max(1.);
                }
            }
            if self.ivars().theme.is_some() && rows.has_variable_cells() {
                if let Some(height) = usize::try_from(index).ok().and_then(|i| rows.cell_height_at(i)) {
                    return f64::from(height);
                }
            }
            let extra = usize::try_from(index)
                .ok()
                .and_then(|i| rows.items().get(i))
                .map_or(0., |item| rows::footer_height(item, self.ivars().theme.is_some(), &rows));
            table.rowHeight() + extra
        }

        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn table_cell(&self, table:&NSTableView, _:Option<&NSTableColumn>, index:isize)->Option<Retained<NSView>> {
            self.cell(table, index)
        }
        #[unsafe(method(tableViewColumnDidResize:))]
        fn column_resized(&self, note: &NSNotification) {
            let Some(object) = note.object() else { return };
            if let Ok(table) = object.downcast::<NSTableView>() {
                self.resize_rows(&table);
            }
        }
        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selected(&self,note:&NSNotification) {
            let Some(object)=note.object() else {return};
            if let Ok(table)=object.downcast::<NSTableView>() {
                if let Some(id)=self.id_at(table.selectedRow()) {
                    send(Event::Input(self.ivars().key,Input::Select(id)));
                }
            }
        }
    }
    impl Target {
        #[unsafe(method(mouseEntered:))]
        fn enter_scrollbar(&self,_:&NSEvent){send(Event::ScrollbarHover(self.ivars().key,true));}

        #[unsafe(method(mouseExited:))]
        fn exit_scrollbar(&self,_:&NSEvent){send(Event::ScrollbarHover(self.ivars().key,false));}

        #[unsafe(method(peelPress:))]
        fn press(&self,_:&NSButton){send(Event::Input(self.ivars().key,Input::Activate));}

        #[unsafe(method(peelTextPress:))]
        fn text_press(&self, button: &NSButton) {
            let id = u64::from_ne_bytes(button.tag().to_ne_bytes());
            send(Event::Input(self.ivars().key, Input::Open(id)));
        }

        #[unsafe(method(peelCheck:))]
        fn check(&self, button: &NSButton) {
            let id = u64::from_ne_bytes(button.tag().to_ne_bytes());
            send(Event::Input(self.ivars().key, Input::Check(id, button.state() == NSControlStateValueOn)));
        }

        #[unsafe(method(peelRowAction:))]
        fn row_action(&self, button: &NSButton) {
            let Some(key) = button.identifier() else { return };
            let id = u64::from_ne_bytes(button.tag().to_ne_bytes());
            let Some(table) = rows::table_of(button) else { return };
            if key.to_string() == "peel-row-menu" {
                self.pop_up_row_menu(&table, id, button);
                self.retrack_hover(&table);
                return;
            }
            let key = key.to_string();
            let command = self.ivars().rows.borrow().items().iter()
                .find(|item| item.id == id)
                .and_then(|item| item.commands.as_ref()?.iter().find(|c| c.key == key))
                .map(|c| c.key);
            if let Some(key) = command {
                let frame = button.convertRect_toView(button.bounds(), None);
                send(Event::RowAction(self.ivars().key, id, key, frame));
                self.retrack_hover(&table);
            }
        }

        #[unsafe(method(peelOpenRowMenu:))]
        fn open_row_menu(&self, table: &NSTableView) {
            if let Some(id) = self.ivars().reopen.take() {
                self.pop_up_row_menu_for(table, id);
            }
        }

        #[unsafe(method(peelInline:))]
        fn inline(&self,button:&NSButton){
            let Some(key)=button.identifier() else{return};
            let id=u64::from_ne_bytes(button.tag().to_ne_bytes());
            let key=key.to_string();
            let command=self.ivars().rows.borrow().buttons().iter().find(|b|b.key==key).map(|b|b.key);
            if let Some(key)=command{send(Event::Input(self.ivars().key,Input::ContextMenu(id,key)));}
        }

        #[unsafe(method(peelOpen:))]
        fn open(&self,table:&NSTableView) {
            if let Some(id)=self.id_at(table.clickedRow()) {
                send(Event::Input(self.ivars().key,if shifted(table){Input::ExtendOpen(id)}else{Input::Open(id)}));
            }
        }
    }
);

impl Target {
    fn forward(&self, editor: &NSTextView, command: Sel) -> bool {
        if NSTextInputClient::hasMarkedText(editor) {
            return false;
        }
        let event = if command == sel!(moveDown:) {
            Input::Down
        } else if command == sel!(moveUp:) {
            Input::Up
        } else if command == sel!(insertNewline:)
            || command == sel!(insertNewlineIgnoringFieldEditor:)
        {
            if shifted(editor) || command == sel!(insertNewlineIgnoringFieldEditor:) {
                Input::Extend
            } else {
                Input::Activate
            }
        } else if command == sel!(cancelOperation:) {
            Input::Cancel
        } else {
            return false;
        };
        send(Event::Input(self.ivars().key, event))
    }
    fn make(mtm: MainThreadMarker, key: Key, theme: Option<Theme>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(TargetState {
            field_caret: Default::default(),
            field_selection: Default::default(),
            hover: Default::default(),
            menu_open: Default::default(),
            reopen: Default::default(),
            covered: Default::default(),
            held: Default::default(),
            theme,
            key,
            rows: RefCell::default(),
            column_width: Default::default(),
            transfer: Default::default(),
            wrap: Default::default(),
            press: Default::default(),
            header_fills: RefCell::default(),
        });
        // SAFETY: The superclass initializer takes no arguments.
        unsafe { msg_send![super(this), init] }
    }
    fn sync_caret(&self, field: &NSTextField) {
        if let Some(editor) = field
            .currentEditor()
            .and_then(|v| v.downcast::<NSTextView>().ok())
        {
            let color = self
                .ivars()
                .field_caret
                .get()
                .map(style::color)
                .or_else(|| field.textColor());
            editor.setInsertionPointColor(color.as_deref());
            if let (Some(fill), Some(ink)) = (self.ivars().field_selection.get(), field.textColor())
            {
                style::select_with(&editor, fill, &ink);
            }
        }
    }

    fn id_at(&self, index: isize) -> Option<u64> {
        self.ivars()
            .rows
            .borrow()
            .items()
            .get(usize::try_from(index).ok()?)
            .map(|item| item.id)
    }
}

enum Widget {
    Divider(Retained<divider::Divider>),
    Editor(editor::Editor),
    Document(document::Document),
    Canvas(metal::Surface),
    Drawing(Retained<drawing::Canvas>),
    #[cfg(feature = "webview")]
    Web(crate::WebSession),
    Unavailable(Retained<NSTextField>),
    Label(Retained<NSTextField>),
    Image(Retained<NSImageView>),
    Button(Retained<NSButton>),
    #[cfg(feature = "reference-appkit")]
    Drawn(Retained<drawn::Surface>),
    Field(
        Retained<NSTextField>,
        Option<Retained<NSView>>,
        std::cell::RefCell<Option<Rc<crate::ControlStyle>>>,
    ),
    List(Retained<NSScrollView>, Retained<NSTableView>),
}

fn framed_field<A>(control: &Control<A>) -> bool {
    matches!(control, Control::Field { style: Some(style), .. }
        if style.fill.is_some() || style.border.is_some() || style.text_padding.is_some() || style.radius > 0)
}

fn is_image<A>(control: &Control<A>) -> bool {
    matches!(control,Control::Label{style:Some(style),..} if style.svg.is_some())
}

define_class!(
    // SAFETY: Decoration belongs to its native button. All pointer input
    // passes through to that button, including presses on the icon.
    #[unsafe(super=NSImageView)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelButtonAccessory"]
    struct Accessory;
    impl Accessory {
        #[unsafe(method_id(hitTest:))]
        fn hit(&self,_:NSPoint)->Option<Retained<NSView>>{None}
    }
);

define_class!(
    // SAFETY: A caption belongs to its native button. All pointer input
    // passes through to that button, including presses on the caption.
    #[unsafe(super=NSTextField)]
    #[thread_kind=MainThreadOnly]
    #[name="PeelButtonCaption"]
    struct Caption;
    impl Caption {
        #[unsafe(method_id(hitTest:))]
        fn hit(&self,_:NSPoint)->Option<Retained<NSView>>{None}
    }
);

const CAPTION_TEXT_INSET: f64 = 2.;

struct Mounted {
    presentation: Option<u64>,
    hover_area: Option<Retained<NSTrackingArea>>,
    accessory: Option<Retained<Accessory>>,
    caption: Option<Retained<Caption>>,
    binding: Option<crate::ButtonBinding>,
    widget: Widget,
    target: Retained<Target>,
    role: Role,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        if let Some(area) = self.hover_area.take() {
            self.view().removeTrackingArea(&area);
        }
    }
}

impl Mounted {
    fn make<A>(
        mtm: MainThreadMarker,
        key: Key,
        control: &Control<A>,
        theme: Option<Theme>,
        scrollbars: Option<crate::ScrollbarStyle>,
    ) -> Self {
        let role = control.role();
        let target = Target::make(mtm, key, theme);
        let widget = match role {
            #[cfg(feature = "webview")]
            Role::WebView => {
                let Control::WebView { session, .. } = control else {
                    unreachable!()
                };
                session.mount(mtm);
                session.view().setAccessibilityHidden(false);
                Widget::Web(session.clone())
            }
            Role::Divider => Widget::Divider(divider::Divider::make(mtm, key)),
            Role::Editor => Widget::Editor(editor::Editor::new(mtm, key, theme)),
            Role::Document => {
                let doc = document::Document::new(mtm, scrollbars.is_some());
                doc.view
                    .setDelegate(Some(ProtocolObject::from_ref(&*target)));
                Widget::Document(doc)
            }
            Role::Canvas
                if matches!(
                    control,
                    Control::Canvas {
                        drawing: Some(_),
                        ..
                    }
                ) =>
            {
                Widget::Drawing(drawing::Canvas::make(mtm, key))
            }
            Role::Canvas => match metal::Surface::new(mtm) {
                Ok(surface) => Widget::Canvas(surface),
                Err(error) => {
                    eprintln!("Peel canvas: {error}");
                    Widget::Unavailable(NSTextField::labelWithString(&NSString::new(), mtm))
                }
            },
            Role::Label if is_image(control) => {
                let image = NSImageView::new(mtm);
                image.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
                Widget::Image(image)
            }
            Role::Label => Widget::Label(NSTextField::labelWithString(&NSString::new(), mtm)),
            Role::Button => {
                // SAFETY: The retained target implements peelPress: for NSButton.
                Widget::Button(unsafe {
                    NSButton::buttonWithTitle_target_action(
                        &NSString::new(),
                        Some(&target),
                        Some(sel!(peelPress:)),
                        mtm,
                    )
                })
            }
            Role::Field => {
                let field = NSTextField::textFieldWithString(&NSString::new(), mtm);
                field.setUsesSingleLineMode(true);
                // SAFETY: The target is retained alongside the field.
                unsafe { field.setDelegate(Some(ProtocolObject::from_ref(&*target))) };
                let frame = framed_field(control).then(|| {
                    let frame = NSView::new(mtm);
                    frame.setWantsLayer(true);
                    field.setBezeled(false);
                    field.setDrawsBackground(false);
                    field.setFocusRingType(NSFocusRingType::Exterior);
                    frame.addSubview(&field);
                    frame
                });
                Widget::Field(field, frame, Default::default())
            }
            Role::List => {
                let scroll = NSScrollView::new(mtm);
                let table = ListView::alloc(mtm).set_ivars(target.clone());
                // SAFETY: The allocated subclass has initialized Rust ivars.
                let table: Retained<ListView> =
                    unsafe { msg_send![super(table), initWithFrame: NSRect::default()] };
                let table = Retained::into_super(table);
                let column = NSTableColumn::initWithIdentifier(
                    NSTableColumn::alloc(mtm),
                    &NSString::from_str(key),
                );
                column.setEditable(false);
                table.addTableColumn(&column);
                table.setHeaderView(None);
                table.setRowHeight(28.);
                table.setUsesAutomaticRowHeights(false);
                table.setIntercellSpacing(NSSize::new(0., 2.));
                table.setAllowsMultipleSelection(false);
                table.setUsesAlternatingRowBackgroundColors(true);
                // SAFETY: The target implements the protocols and peelOpen:,
                // and outlives the table's membership in the window.
                unsafe {
                    table.setDataSource(Some(ProtocolObject::from_ref(&*target)));
                    table.setDelegate(Some(ProtocolObject::from_ref(&*target)));
                    table.setTarget(Some(&target));
                    table.setAction(Some(sel!(peelOpen:)));
                }
                scroll.setHasVerticalScroller(scrollbars.is_none());
                scroll.setDocumentView(Some(&table));
                rows::track_rows(&table);
                Widget::List(scroll, table)
            }
        };
        if let Some(theme) = theme {
            let font = style::font(theme.body);
            let surface = style::color(theme.surface);
            match &widget {
                Widget::Button(button) => button.setFont(Some(&font)),
                Widget::Field(field, _, _) => {
                    field.setFont(Some(&font));
                    field.setBackgroundColor(Some(&surface));
                    if let Some(ink) = theme.body.foreground {
                        field.setTextColor(Some(&style::color(ink)));
                    }
                }
                Widget::List(scroll, table) => {
                    scroll.setBackgroundColor(&surface);
                    table.setUsesAlternatingRowBackgroundColors(false);
                    table.setBackgroundColor(&surface);
                    table.setStyle(NSTableViewStyle::Plain);
                }
                _ => {}
            }
        }
        if let Some(style) = scrollbars {
            match &widget {
                Widget::List(scroll, _) => scrollbar::install(scroll, style, false),
                Widget::Document(doc) => scrollbar::install(&doc.scroll, style, true),
                Widget::Editor(editor) => {
                    if let Some(scroll) = editor.view.enclosingScrollView() {
                        scrollbar::install(&scroll, style, false);
                    }
                }
                _ => {}
            }
        }
        let hover_area = if control.is_scrollbar() {
            use objc2::AllocAnyThread;
            use NSTrackingAreaOptions as Options;
            let Widget::Button(button) = &widget else {
                unreachable!()
            };
            // SAFETY: The target implements both selectors. Mounted removes
            // the tracking area before releasing the target and button.
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    NSRect::default(),
                    Options::ActiveInKeyWindow
                        | Options::MouseEnteredAndExited
                        | Options::InVisibleRect,
                    Some(&target),
                    None,
                )
            };
            button.addTrackingArea(&area);
            Some(area)
        } else {
            None
        };
        let mounted = Self {
            presentation: None,
            hover_area,
            accessory: None,
            caption: None,
            binding: control.button_binding().cloned(),
            role,
            widget,
            target,
        };
        mounted
            .responder()
            .setAccessibilityIdentifier(Some(&NSString::from_str(key)));
        mounted
    }

    #[cfg(feature = "reference-appkit")]
    fn replace_button(&self, window: &NSWindow) -> bool {
        let focused = self.focused(window.firstResponder().as_deref());
        self.unmount();
        focused
    }

    fn unmount(&self) {
        match &self.widget {
            Widget::Button(button) => button.setEnabled(false),
            #[cfg(feature = "reference-appkit")]
            Widget::Drawn(view) => view.detach(),
            _ => {}
        }
        self.view().removeFromSuperview();
    }

    fn view(&self) -> &NSView {
        match &self.widget {
            Widget::Divider(v) => v,
            Widget::Drawing(v) => v,
            #[cfg(feature = "webview")]
            Widget::Web(session) => session.view(),
            Widget::Canvas(s) => &s.view,
            Widget::Editor(e) => &e.frame,
            Widget::Document(d) => &d.scroll,
            Widget::Unavailable(v) => v,
            Widget::Button(v) => v,
            #[cfg(feature = "reference-appkit")]
            Widget::Drawn(v) => v,
            Widget::Image(v) => v,
            Widget::Field(_, Some(frame), _) => frame,
            Widget::Field(v, None, _) | Widget::Label(v) => v,
            Widget::List(v, _) => v,
        }
    }
    fn responder(&self) -> &NSView {
        match &self.widget {
            Widget::Field(field, _, _) => field,
            Widget::List(_, table) => table,
            Widget::Editor(e) => &e.view,
            Widget::Document(d) => &d.view,
            _ => self.view(),
        }
    }

    fn focused(&self, first: Option<&NSResponder>) -> bool {
        #[cfg(feature = "webview")]
        if let Widget::Web(session) = &self.widget {
            return first
                .and_then(|responder| responder.downcast_ref::<NSView>())
                .is_some_and(|view| view == session.view() || view.isDescendantOf(session.view()));
        }
        let responder: &NSResponder = self.responder();
        first == Some(responder)
            || matches!(&self.widget, Widget::Field(field, _, _) if field.currentEditor().is_some())
    }

    fn select(
        table: &NSTableView,
        rows: &Rows,
        selected: Option<u64>,
        changed: bool,
        preserve_scroll: bool,
    ) {
        if let Some(position) = selected.and_then(|id| rows.position(id)) {
            let index = isize::try_from(position).expect("valid table index");
            if changed || table.selectedRow() != index {
                table.selectRowIndexes_byExtendingSelection(
                    &NSIndexSet::indexSetWithIndex(position),
                    false,
                );
                if !preserve_scroll {
                    table.scrollRowToVisible(index);
                }
            }
        } else if table.selectedRow() >= 0 {
            // SAFETY: This mounted table is on the main thread. There is no sender.
            unsafe { table.deselectAll(None) };
        }
    }

    fn sync<A>(
        &mut self,
        node: &Node<A>,
        frame: NSRect,
        theme: Option<Theme>,
        fills: &[crate::Background],
        fills_changed: bool,
    ) {
        if let (
            Widget::Document(d),
            Control::Document {
                text,
                style,
                actions,
                ..
            },
        ) = (&self.widget, &node.control)
        {
            d.sync(
                &NSString::from_str(node.control.name()),
                text,
                actions,
                theme,
                style.as_deref(),
                frame,
            );
            return;
        }
        #[cfg(feature = "webview")]
        if let (
            Widget::Web(_),
            Control::WebView {
                session,
                url,
                revision,
                name,
            },
        ) = (&self.widget, &node.control)
        {
            session
                .view()
                .setAccessibilityLabel(Some(&NSString::from_str(name)));
            session.place(frame);
            session.sync(url, *revision);
            return;
        }
        let resized = self.view().frame() != frame;
        if !resized
            && self.presentation == Some(node.presentation_revision)
            && matches!(
                node.control,
                Control::Label { rich: None, .. } | Control::Button { .. }
            )
        {
            return;
        }
        self.presentation = Some(node.presentation_revision);
        if resized {
            self.view().setFrame(frame);
        }
        let name = NSString::from_str(node.control.name());
        match (&self.widget, &node.control) {
            (
                Widget::Editor(e),
                Control::Editor {
                    style,
                    value,
                    document_id,
                    command,
                    ..
                },
            ) => e.sync(&name, *document_id, value, *command, style.as_deref()),
            (Widget::Divider(view), Control::Divider { .. }) => {
                view.setAccessibilityElement(true);
                // SAFETY: AppKit declares this process-lifetime accessibility role.
                view.setAccessibilityRole(Some(unsafe { NSAccessibilitySplitterRole }));
                view.setAccessibilityLabel(Some(&name));
            }
            (
                Widget::Drawing(view),
                Control::Canvas {
                    drawing: Some(layer),
                    ..
                },
            ) => {
                view.setAccessibilityLabel(Some(&name));
                view.sync(&layer.drawing);
            }
            (Widget::Canvas(surface), Control::Canvas { scene, .. }) => {
                surface.view.setAccessibilityElement(true);
                // SAFETY: This immutable AppKit role is available on every supported macOS.
                surface
                    .view
                    .setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
                surface.view.setAccessibilityLabel(Some(&name));
                if let Err(error) = surface.paint(scene) {
                    eprintln!("Peel draw: {error}");
                }
            }
            (Widget::Unavailable(fallback), Control::Canvas { .. }) => {
                fallback.setStringValue(&name)
            }
            (
                Widget::Image(widget),
                Control::Label {
                    style: Some(hints), ..
                },
            ) => {
                let tint = hints.text.foreground.map(style::color);
                let image = hints
                    .svg
                    .and_then(|bytes| style::svg(bytes, tint.is_some(), 16, 0, 0));
                widget.setImage(image.as_deref());
                widget.setContentTintColor(tint.as_deref());
                widget.setAccessibilityElement(!name.is_empty());
                widget.setAccessibilityLabel(Some(&name));
            }
            (
                Widget::Label(widget),
                Control::Label {
                    heading,
                    style: hints,
                    rich,
                    ..
                },
            ) => {
                let fallback = theme.map(|t| if *heading { t.heading } else { t.body });
                let wrap = hints.as_ref().is_some_and(|s| s.wrap_label);
                widget.setLineBreakMode(if wrap {
                    NSLineBreakMode::ByWordWrapping
                } else {
                    NSLineBreakMode::ByClipping
                });
                widget.setAlignment(if hints.as_ref().is_some_and(|s| s.centered) {
                    NSTextAlignment::Center
                } else if hints.as_ref().is_some_and(|s| s.trailing) {
                    NSTextAlignment::Right
                } else {
                    NSTextAlignment::Natural
                });
                let label = hints.as_ref().map(|s| s.text).or(fallback);
                let ink = label
                    .and_then(|s| s.foreground)
                    .or_else(|| fallback.and_then(|s| s.foreground))
                    .map(style::color);
                widget.setTextColor(ink.as_deref());
                let font = if let Some(label) = label {
                    style::font(label)
                } else if *heading {
                    NSFont::boldSystemFontOfSize(19.)
                } else {
                    NSFont::systemFontOfSize(13.)
                };
                widget.setFont(Some(&font));
                if let Some(height) = hints
                    .as_ref()
                    .and_then(|s| s.line_height)
                    .filter(|_| rich.is_none())
                {
                    let text = style::spaced(&name, &font, ink.as_deref(), height, widget);
                    if !widget
                        .attributedStringValue()
                        .isEqualToAttributedString(&text)
                    {
                        widget.setAttributedStringValue(&text);
                    }
                } else if widget.stringValue() != name {
                    widget.setStringValue(&name);
                }
            }
            (
                Widget::Button(widget),
                Control::Button {
                    enabled,
                    icon,
                    radio,
                    style: hints,
                    ..
                },
            ) => {
                widget.setRefusesFirstResponder(matches!(radio, Some((_, false))));
                // SAFETY: AppKit owns the role constants and retains the numeric radio value.
                unsafe {
                    widget.setAccessibilityRole(Some(if radio.is_some() {
                        NSAccessibilityRadioButtonRole
                    } else {
                        NSAccessibilityButtonRole
                    }));
                    let value = radio
                        .map(|(_, selected)| objc2_foundation::NSNumber::numberWithBool(selected));
                    widget.setAccessibilityValue(value.as_deref().map(|v| v.as_ref()));
                }
                let image = if let Some(bytes) = icon {
                    style::template(bytes)
                } else {
                    hints.as_ref().and_then(|style| {
                        let bytes = style.svg?;
                        let template = style.text.foreground.is_some() && !style.preserve_svg_color;
                        let size =
                            style
                                .svg_size
                                .unwrap_or(if template { 16 } else { style.text.size });
                        let spacing = if style.icon_only {
                            0
                        } else {
                            style.svg_spacing
                        };
                        style::svg(
                            bytes,
                            template,
                            size,
                            spacing,
                            style.text_padding.unwrap_or_default().0,
                        )
                    })
                };
                let compact = image.is_some()
                    && (icon.is_some() || hints.as_ref().is_some_and(|s| s.icon_only));
                if compact {
                    widget.setTitle(&NSString::new());
                } else {
                    widget.setTitle(&name);
                }
                widget.setAlignment(if !compact && hints.as_ref().is_some_and(|s| s.leading) {
                    NSTextAlignment::Left
                } else {
                    NSTextAlignment::Center
                });
                widget.setImage(image.as_deref());
                widget.setImagePosition(if compact {
                    NSCellImagePosition::ImageOnly
                } else if image.is_some() {
                    NSCellImagePosition::ImageLeft
                } else {
                    NSCellImagePosition::NoImage
                });
                widget.setBordered(image.is_none() && hints.is_none());
                let description = node.control.accessibility_label().map(NSString::from_str);
                let accessible = description.as_deref().unwrap_or(&name);
                widget.setToolTip((image.is_some() || description.is_some()).then_some(accessible));
                widget.setAccessibilityLabel(Some(accessible));
                if let Some(text) = hints
                    .as_ref()
                    .map(|s| s.text)
                    .or_else(|| theme.map(|t| t.body))
                {
                    widget.setFont(Some(&style::font(text)));
                }
                widget.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                let tint = hints
                    .as_ref()
                    .and_then(|s| s.text.foreground)
                    .or_else(|| image.as_ref().and_then(|_| theme?.secondary.foreground))
                    .map(style::color);
                widget.setContentTintColor(tint.as_deref());
                if let Some((bytes, size)) = hints.as_ref().and_then(|s| s.accessory) {
                    let accessory=self.accessory.get_or_insert_with(||{
                        // SAFETY: Accessory inherits the designated NSImageView initializer.
                        let icon:Retained<Accessory>=unsafe{
                            msg_send![super(Accessory::alloc(widget.mtm()).set_ivars(())),initWithFrame:NSRect::default()]
                        };
                        icon.setAccessibilityElement(false);
                        widget.addSubview(&icon);
                        icon
                    });
                    let side = f64::from(size);
                    let inset = hints
                        .as_ref()
                        .and_then(|s| s.text_padding)
                        .unwrap_or_default()
                        .0;
                    let x = frame.size.width - f64::from(inset) - side;
                    accessory.setFrame(NSRect::new(
                        NSPoint::new(x, (frame.size.height - side) * 0.5),
                        NSSize::new(side, side),
                    ));
                    let template = !hints.as_ref().is_some_and(|s| s.preserve_svg_color);
                    accessory.setImage(style::svg(bytes, template, size, 0, 0).as_deref());
                    accessory.setContentTintColor(tint.as_deref().filter(|_| template));
                } else if let Some(icon) = self.accessory.take() {
                    icon.removeFromSuperview();
                }
                if let Some((text, look)) = hints.as_ref().and_then(|s| s.trailing_caption.as_ref())
                {
                    let caption = self.caption.get_or_insert_with(|| {
                        // SAFETY: Caption inherits the designated NSTextField initializer.
                        let caption: Retained<Caption> = unsafe {
                            msg_send![super(Caption::alloc(widget.mtm()).set_ivars(())), initWithFrame: NSRect::default()]
                        };
                        caption.setEditable(false);
                        caption.setSelectable(false);
                        caption.setBordered(false);
                        caption.setBezeled(false);
                        caption.setDrawsBackground(false);
                        caption.setAccessibilityElement(false);
                        widget.addSubview(&caption);
                        caption
                    });
                    caption.setFont(Some(&style::font(*look)));
                    caption.setTextColor(look.foreground.map(style::color).as_deref());
                    caption.setStringValue(&NSString::from_str(text));
                    caption.sizeToFit();
                    let size = caption.frame().size;
                    let inset = hints
                        .as_ref()
                        .and_then(|s| s.text_padding)
                        .unwrap_or_default()
                        .0;
                    caption.setFrame(NSRect::new(
                        NSPoint::new(
                            frame.size.width - f64::from(inset) - size.width + CAPTION_TEXT_INSET,
                            (frame.size.height - size.height) * 0.5,
                        ),
                        size,
                    ));
                } else if let Some(caption) = self.caption.take() {
                    caption.removeFromSuperview();
                }
                if let Some(stroke) = hints.as_ref().and_then(|s| s.border) {
                    widget.setWantsLayer(true);
                    if let Some(layer) = widget.layer() {
                        layer.setCornerRadius(f64::from(hints.as_ref().map_or(0, |s| s.radius)));
                        layer.setBorderColor(Some(&style::color(stroke).CGColor()));
                        layer.setBorderWidth(1.);
                    }
                } else if let Some(layer) = widget.layer() {
                    if layer.borderWidth() != 0. {
                        layer.setBorderWidth(0.);
                    }
                }
                widget.setEnabled(*enabled);
            }
            (
                Widget::Field(widget, wrapper, applied),
                Control::Field {
                    value,
                    plain,
                    style: hints,
                    ..
                },
            ) => {
                let restyle = *applied.borrow() != *hints;
                if restyle {
                    applied.borrow_mut().clone_from(hints);
                    let text = hints
                        .as_ref()
                        .map(|s| s.text)
                        .or_else(|| theme.map(|t| t.body))
                        .unwrap_or_default();
                    widget.setFont(Some(&style::font(text)));
                    let ink = text
                        .foreground
                        .or_else(|| theme.and_then(|t| t.body.foreground))
                        .map_or_else(NSColor::textColor, style::color);
                    widget.setTextColor(Some(&ink));
                    self.target
                        .ivars()
                        .field_caret
                        .set(hints.as_ref().and_then(|s| s.caret));
                    self.target
                        .ivars()
                        .field_selection
                        .set(hints.as_ref().and_then(|s| s.selection));
                    self.target.sync_caret(widget);
                }
                if let (Some(style), Some(wrapper)) = (hints, wrapper) {
                    if restyle || resized {
                        let (x, y) = style.text_padding.unwrap_or_default();
                        let (x, y) = (f64::from(x), f64::from(y));
                        let y = y.min(
                            ((frame.size.height - widget.intrinsicContentSize().height) / 2.)
                                .max(0.),
                        );
                        let inner = NSRect::new(
                            NSPoint::new(x, y),
                            NSSize::new(
                                (frame.size.width - 2. * x).max(0.),
                                (frame.size.height - 2. * y).max(0.),
                            ),
                        );
                        if widget.frame() != inner {
                            widget.setFrame(inner);
                        }
                        if let Some(layer) = wrapper.layer() {
                            let fill = style.fill.map(|color| style::color(color).CGColor());
                            layer.setBackgroundColor(fill.as_deref());
                            layer.setCornerRadius(style.radius.into());
                            layer.setMasksToBounds(style.radius != 0);
                            layer.setBorderWidth(if style.border.is_some() { 1. } else { 0. });
                            if let Some(stroke) = style.border {
                                layer.setBorderColor(Some(&style::color(stroke).CGColor()));
                            }
                        }
                    }
                } else if widget.isBezeled() == *plain {
                    widget.setBezeled(!*plain);
                    widget.setDrawsBackground(!*plain);
                }
                if restyle || widget.placeholderString().as_deref() != Some(&*name) {
                    if let Some(ink) = hints.as_ref().and_then(|s| s.placeholder).or_else(|| {
                        theme
                            .and_then(|t| t.secondary.foreground)
                            .filter(|_| *plain)
                    }) {
                        use objc2::AnyThread;
                        use objc2_foundation::{NSMutableAttributedString, NSRange};
                        let hint = NSMutableAttributedString::initWithString(
                            NSMutableAttributedString::alloc(),
                            &name,
                        );
                        // SAFETY: The color and font use their declared AppKit types.
                        // The range covers the entire UTF-16 placeholder.
                        unsafe {
                            if let Some(font) = widget.font() {
                                hint.addAttribute_value_range(
                                    NSFontAttributeName,
                                    &font,
                                    NSRange::new(0, name.length()),
                                );
                            }
                            hint.addAttribute_value_range(
                                NSForegroundColorAttributeName,
                                &style::color(ink),
                                NSRange::new(0, name.length()),
                            );
                        }
                        widget.setPlaceholderAttributedString(Some(&hint));
                    } else {
                        widget.setPlaceholderString(Some(&name));
                    }
                }
                let description = node.control.accessibility_label().map(NSString::from_str);
                widget.setAccessibilityLabel(Some(description.as_deref().unwrap_or(&name)));
                if widget.stringValue().to_string() != *value {
                    widget.setStringValue(&NSString::from_str(value));
                }
            }
            (
                Widget::List(scroll, table),
                Control::List {
                    rows,
                    wrap,
                    transfer,
                    ..
                },
            ) => {
                self.target.ivars().transfer.set(transfer.is_some());
                if resized || fills_changed {
                    let b = node.bounds;
                    let header = fills
                        .iter()
                        .filter(|fill| fill.header_of == Some(node.key))
                        .map(|fill| crate::Background {
                            bounds: crate::Rect {
                                x: fill.bounds.x - b.x,
                                y: fill.bounds.y - b.y,
                                ..fill.bounds
                            },
                            header_of: None,
                            ..*fill
                        })
                        .collect::<Vec<_>>();
                    if *self.target.ivars().header_fills.borrow() != header {
                        self.target.ivars().header_fills.replace(header);
                        NSView::setNeedsDisplay(table, true);
                    }
                    let painted = fills.iter().rev().any(|fill| {
                        let r = fill.bounds;
                        fill.header_of.is_none()
                            && fill.scroll == node.scroll
                            && r.x <= b.x
                            && r.y <= b.y
                            && r.x + r.width >= b.x + b.width
                            && r.y + r.height >= b.y + b.height
                    });
                    if scroll.drawsBackground() == painted {
                        scroll.setDrawsBackground(!painted);
                        let color = if painted {
                            NSColor::clearColor()
                        } else {
                            scroll.backgroundColor()
                        };
                        table.setBackgroundColor(&color);
                        table.setUsesAlternatingRowBackgroundColors(
                            !painted && theme.is_none() && !rows.has_details(),
                        );
                    }
                }
                self.target.ivars().wrap.set(*wrap);
                table.setAccessibilityLabel(Some(&name));
                if resized {
                    table.sizeLastColumnToFit();
                }
                let changed = !self.target.ivars().rows.borrow().same_snapshot(rows);
                let template = rows.cell_height().filter(|_| theme.is_some());
                if changed {
                    let height = if let Some(height) = template {
                        f64::from(height)
                    } else if rows.has_details() {
                        68.
                    } else if rows.check_style.is_some() {
                        f64::from(crate::Rows::CHECK_ROW_HEIGHT) - table.intercellSpacing().height
                    } else {
                        28.
                    };
                    let spacing = if rows.has_cards() { 0. } else { 2. };
                    if table.intercellSpacing().height != spacing {
                        table.setIntercellSpacing(NSSize::new(0., spacing));
                    }
                    let height_changed = table.rowHeight() != height;
                    if height_changed {
                        table.setRowHeight(height);
                        table.setUsesAlternatingRowBackgroundColors(
                            theme.is_none() && scroll.drawsBackground() && !rows.has_details(),
                        );
                    }
                    self.target.sync_rows(table, rows, height_changed);
                }
                Self::select(table, rows, node.selected, changed, node.preserve_scroll);
            }
            _ => unreachable!("control kind changed without remount"),
        }
    }
}

struct Covered {
    content: Retained<Content>,
    controls: HashMap<Key, Mounted>,
    areas: HashMap<Key, area::Area>,
    held: Option<(Key, rows::Held)>,
}

fn hold_row(controls: &HashMap<Key, Mounted>, key: Key, held: Option<rows::Held>) {
    if let Some(control) = controls.get(key) {
        if let Widget::List(_, table) = &control.widget {
            control.target.set_held(table, held);
        }
    }
}

struct Host<M: App> {
    preview: Option<(Retained<NSView>, f64)>,
    suspended: crate::runtime::SuspendedEditors<Mounted>,
    covered: Option<Covered>,
    row_opener: Option<(Key, rows::Held)>,
    theme: Option<Theme>,
    scrollbars: Option<crate::ScrollbarStyle>,
    window: Retained<NSWindow>,
    content: Retained<Content>,
    mounted: HashMap<Key, Mounted>,
    areas: HashMap<Key, area::Area>,
    #[cfg(feature = "reference-appkit")]
    drawn: Option<drawn::Buttons>,
    ui: Session<M>,
}

impl<M: App> Host<M> {
    fn dialog_keys(&self) -> Vec<&NSView> {
        self.ui
            .nodes()
            .iter()
            .filter_map(|node| {
                let control = &self.mounted[node.key];
                let view = control.responder();
                let focusable = match &control.widget {
                    Widget::Button(button) => button.isEnabled() && !button.refusesFirstResponder(),
                    _ => view.acceptsFirstResponder(),
                };
                focusable.then_some(view)
            })
            .collect()
    }

    fn dialog_button(&mut self, key: DialogKey) -> bool {
        let first = self.window.firstResponder();
        if matches!(
            key,
            DialogKey::Move(Input::Up | Input::Down) | DialogKey::Cancel
        ) {
            if let Some((&id, _)) = self.mounted.iter().find(|(_, control)| {
                matches!(&control.widget, Widget::Editor(editor) if control.focused(first.as_deref())
                    && !NSTextInputClient::hasMarkedText(&*editor.view))
            }) {
                let input = match key {
                    DialogKey::Move(direction) => direction,
                    _ => Input::Cancel,
                };
                return self.event(Event::Input(id, input));
            }
        }
        if matches!(key, DialogKey::Cancel) {
            if let Some((&id, _)) = self.mounted.iter().find(|(_, control)| {
                control.focused(first.as_deref())
                    && matches!(control.role, Role::Document | Role::List | Role::Button)
            }) {
                return self.event(Event::Input(id, Input::Cancel));
            }
            return false;
        }
        if self.covered.is_none() && !matches!(key, DialogKey::Move(_)) {
            return false;
        }
        let Some((&id, control)) = self.mounted.iter().find(|(_, control)| {
            let enabled = match &control.widget {
                Widget::Button(button) => button.isEnabled(),
                #[cfg(feature = "reference-appkit")]
                Widget::Drawn(button) => button.enabled(),
                _ => false,
            };
            enabled && control.focused(first.as_deref())
        }) else {
            return false;
        };
        match key {
            DialogKey::Move(direction) => {
                let revision = self.ui.revision();
                if !self.ui.input(id, direction) {
                    return false;
                }
                if self.ui.revision() != revision {
                    self.sync(false);
                    return true;
                }
                self.ui
                    .take_focus()
                    .and_then(|key| self.mounted.get(key))
                    .is_some_and(|target| self.window.makeFirstResponder(Some(target.responder())))
            }
            DialogKey::Activate => self.event(Event::Input(id, Input::Activate)),
            DialogKey::Cancel => unreachable!(),
            DialogKey::Tab { reverse } => {
                let keys = self.dialog_keys();
                let Some(index) = keys.iter().position(|view| *view == control.responder()) else {
                    return false;
                };
                let step = if reverse { keys.len() - 1 } else { 1 };
                self.window
                    .makeFirstResponder(Some(keys[(index + step) % keys.len()]))
            }
        }
    }

    fn menu_anchor(&self, key: Key, id: u64) -> Option<crate::Rect> {
        let Control::List { rows, .. } = &self.ui.node(key)?.control else {
            return None;
        };
        let Widget::List(_, table) = &self.mounted.get(key)?.widget else {
            return None;
        };
        let row = table.rectOfRow(isize::try_from(rows.position(id)?).ok()?);
        let viewport = table.visibleRect();
        if row.origin.y + row.size.height <= viewport.origin.y
            || row.origin.y >= viewport.origin.y + viewport.size.height
        {
            return None;
        }
        let rect = table.convertRect_toView(row, Some(&self.content));
        Some(crate::Rect {
            x: rect.origin.x,
            y: self.content.bounds().size.height - rect.origin.y - rect.size.height,
            width: rect.size.width,
            height: rect.size.height,
        })
    }

    fn row_command(&mut self, key: Key, id: u64, command: Key, button: Option<NSRect>) -> bool {
        let opened_by = button.is_some().then_some(command);
        self.row_opener = Some((key, rows::Held { id, opened_by }));
        let Some(anchor) = self.menu_anchor(key, id) else {
            return self.ui.input(key, Input::ContextMenu(id, command));
        };
        let Some(frame) = button else {
            return self.ui.context_menu_at(key, id, command, anchor);
        };
        let rect = self.content.convertRect_fromView(frame, None);
        let pressed = crate::Rect {
            x: rect.origin.x,
            y: self.content.bounds().size.height - rect.origin.y - rect.size.height,
            width: rect.size.width,
            height: rect.size.height,
        };
        self.ui.row_action_at(key, id, command, (anchor, pressed))
    }

    fn open_row_menu(&self, key: Key, id: u64) {
        let Some(control) = self.mounted.get(key) else {
            return;
        };
        let Widget::List(_, table) = &control.widget else {
            return;
        };
        control.target.ivars().reopen.set(Some(id));
        use objc2_foundation::NSObjectNSDelayedPerforming;
        // SAFETY: The selector takes the list this target serves. The run
        // loop retains both until it runs, after the host borrow ends.
        unsafe {
            control.target.performSelector_withObject_afterDelay(
                sel!(peelOpenRowMenu:),
                Some(table),
                0.,
            );
        }
    }

    fn sync_held_row(&mut self) {
        let Some(covered) = self.covered.as_mut() else {
            return;
        };
        let next = self.ui.model().dialog_row().map(|(key, id)| {
            let opened_by = [self.row_opener, covered.held]
                .into_iter()
                .flatten()
                .find(|&(k, held)| k == key && held.id == id)
                .and_then(|(_, held)| held.opened_by);
            (key, rows::Held { id, opened_by })
        });
        if covered.held == next {
            return;
        }
        if let Some((key, _)) = covered.held {
            hold_row(&covered.controls, key, None);
        }
        if let Some((key, held)) = next {
            hold_row(&covered.controls, key, Some(held));
        }
        covered.held = next;
    }

    fn event(&mut self, event: Event) -> bool {
        self.report_scroll_offsets();
        let handled = match event {
            #[cfg(feature = "reference-appkit")]
            Event::DrawnPress(key) => {
                if !matches!(self.mounted.get(key).map(|m| &m.widget), Some(Widget::Drawn(view)) if view.enabled())
                {
                    return false;
                }
                return self.event(Event::Input(key, Input::Activate));
            }
            Event::ScrollbarHover(key, over) => {
                if self.ui.hover_scrollbar(key, over) {
                    self.sync_fills();
                }
                return true;
            }
            Event::Range(_) | Event::CancelRange => {
                #[cfg(feature = "reference-appkit")]
                if matches!(event, Event::CancelRange) && self.drawn.is_some() {
                    for m in self.mounted.values() {
                        if let Widget::Drawn(view) = &m.widget {
                            view.cancel();
                        }
                    }
                }
                use crate::ViewportPointer::*;
                let pointer = if let Event::Range(event) = event {
                    let point = self
                        .content
                        .convertPoint_fromView(event.locationInWindow(), None);
                    let y = self.content.bounds().size.height - point.y;
                    match event.r#type() {
                        NSEventType::LeftMouseDown => Press(point.x, y),
                        NSEventType::LeftMouseDragged => Move(point.x, y),
                        _ => Release(point.x, y),
                    }
                } else {
                    Cancel
                };
                let revision = self.ui.revision();
                if !self.ui.viewport_pointer(pointer) {
                    return false;
                }
                if self.ui.revision() == revision {
                    self.sync_fills();
                    return true;
                }
                true
            }
            Event::Row(pointer) => {
                let revision = self.ui.revision();
                let previous = self.ui.row_drop_target();
                let consumed = self.ui.row_pointer(pointer);
                self.sync_preview();
                if revision == self.ui.revision() {
                    if previous != self.ui.row_drop_target() {
                        self.sync_fills();
                    }
                    return consumed;
                }
                true
            }
            Event::Wheel(event) => {
                let point = self
                    .content
                    .convertPoint_fromView(event.locationInWindow(), None);
                let precise = event.hasPreciseScrollingDeltas();
                let delta = event.scrollingDeltaY();
                if self.ui.scroll_at(
                    point.x,
                    self.content.bounds().size.height - point.y,
                    -delta * if precise { 1. } else { 40. },
                ) {
                    true
                } else if let Some(key) = self.mounted.iter().find_map(|(&key, m)| {
                    let view = m.view();
                    let visible = view.convertRect_toView(view.visibleRect(), Some(&self.content));
                    (m.role == Role::Document && self.content.mouse_inRect(point, visible))
                        .then_some(key)
                }) {
                    self.ui.scroll_document(key, delta, precise)
                } else {
                    false
                }
            }
            Event::DialogButton(key) => return self.dialog_button(key),
            Event::Release(key) => self.ui.release_shortcut(key),
            Event::DocumentKey(_) | Event::Character(_) | Event::Shortcut(..) => {
                let first = self.window.firstResponder();
                if first
                    .as_deref()
                    .and_then(|v| v.downcast_ref::<NSTextView>())
                    .is_some_and(NSTextInputClient::hasMarkedText)
                {
                    return false;
                }
                let focus = self
                    .mounted
                    .iter()
                    .find_map(|(&key, control)| control.focused(first.as_deref()).then_some(key));
                match event {
                    Event::DocumentKey(event) => {
                        let Some(key) = focus else { return false };
                        if !matches!(
                            self.ui.node(key).map(|n| &n.control),
                            Some(Control::Document {
                                key_input: Some(_),
                                ..
                            })
                        ) {
                            return false;
                        }
                        document::key_input(&event)
                            .is_some_and(|input| self.ui.input(key, Input::DocumentKey(input)))
                    }
                    Event::Character(ch) => self.ui.character(ch, focus),
                    Event::Shortcut(shortcut, code, repeat) => {
                        self.ui
                            .press_shortcut(shortcut, focus, code, repeat, |editor| {
                                let Widget::Editor(e) = &self.mounted.get(editor)?.widget else {
                                    return None;
                                };
                                (!NSTextInputClient::hasMarkedText(&*e.view))
                                    .then(|| editor::selection(&e.view))
                            })
                    }
                    _ => unreachable!(),
                }
            }
            Event::Input(key, Input::ContextMenu(id, command)) => {
                self.row_command(key, id, command, None)
            }
            Event::RowAction(key, id, command, frame) => {
                self.row_command(key, id, command, Some(frame))
            }
            Event::Drawing(key, event) => self.ui.draw_input(key, event),
            Event::Input(key, input) => {
                let revision = self.ui.revision();
                if !self.ui.input_with_selection(key, input, |editor| {
                    let Widget::Editor(e) = &self.mounted.get(editor)?.widget else {
                        return None;
                    };
                    (!NSTextInputClient::hasMarkedText(&*e.view))
                        .then(|| editor::selection(&e.view))
                }) {
                    return false;
                }
                if revision == self.ui.revision() {
                    for node in self.ui.nodes() {
                        if let Control::List { rows, .. } = &node.control {
                            if let Widget::List(_, table) = &self.mounted[node.key].widget {
                                Mounted::select(table, rows, node.selected, false, false);
                            }
                        }
                    }
                    return true;
                }
                true
            }
            Event::Resize => {
                let size = self.content.bounds().size;
                if let Some(bar) = self.content.ivars().bar {
                    chrome::layout(&self.window, bar);
                }
                self.ui.resize_window(
                    size.width,
                    size.height,
                    self.window
                        .styleMask()
                        .contains(NSWindowStyleMask::FullScreen),
                );
                true
            }
            Event::Active(active) => {
                self.ui.set_active(active);
                true
            }
            Event::Local => true,
            Event::Dismiss => self.ui.dismiss_dialog(),
            Event::Alert(target) => {
                let opened = self.ui.activate_alert(&target);
                if opened {
                    self.window.makeKeyAndOrderFront(None);
                    self.ui.set_active(self.window.isKeyWindow());
                }
                opened
            }
            Event::Ready(result) => result.downcast::<Completion<M::Action>>().is_ok_and(|v| {
                self.ui.complete_with_focus(*v, |key| {
                    self.mounted.get(key).is_some_and(|control| {
                        control.focused(self.window.firstResponder().as_deref())
                    })
                })
            }),
        };
        if handled {
            self.sync(false);
        }
        handled
    }

    fn sync_dialog(&mut self) {
        if let Some(bounds) = self.ui.dialog_bounds() {
            if self.covered.is_none() {
                let layer = Content::alloc(self.window.mtm()).set_ivars(Surface::default());
                // SAFETY: This allocated NSView subclass has initialized Rust ivars.
                let layer: Retained<Content> =
                    unsafe { msg_send![super(layer),initWithFrame:self.content.bounds()] };
                layer.setAutoresizingMask(
                    NSAutoresizingMaskOptions::ViewWidthSizable
                        | NSAutoresizingMaskOptions::ViewHeightSizable,
                );
                layer.setWantsLayer(true);
                layer.setAccessibilityModal(true);
                layer.setAccessibilityIdentifier(Some(&NSString::from_str("peel-dialog")));
                for control in self.mounted.values() {
                    control.view().setAccessibilityHidden(true);
                    if let Widget::List(_, table) = &control.widget {
                        control.target.set_covered(table, true);
                    }
                }
                for area in self.areas.values() {
                    area.set_hidden_from_accessibility(true);
                }
                self.content.addSubview(&layer);
                self.covered = Some(Covered {
                    content: std::mem::replace(&mut self.content, layer),
                    controls: std::mem::take(&mut self.mounted),
                    areas: std::mem::take(&mut self.areas),
                    held: None,
                });
            }
            self.sync_held_row();
            self.content.ivars().dialog.set(Some(bounds));
            let backdrop = Some(
                self.ui
                    .model()
                    .dialog_backdrop()
                    .unwrap_or((crate::Rgb(0, 0, 0), 107)),
            );
            if self.content.ivars().backdrop.replace(backdrop) != backdrop {
                self.content.setNeedsDisplay(true);
            }
        } else if let Some(previous) = self.covered.take() {
            if let Some((key, _)) = previous.held {
                hold_row(&previous.controls, key, None);
            }
            self.content.removeFromSuperview();
            self.content = previous.content;
            self.mounted = previous.controls;
            self.areas = previous.areas;
            for area in self.areas.values() {
                area.set_hidden_from_accessibility(false);
            }
            for control in self.mounted.values() {
                #[cfg(feature = "webview")]
                if let Widget::Web(page) = &control.widget {
                    if !page.view().isDescendantOf(&self.content) {
                        self.content.addSubview(page.view());
                    }
                }
                control.view().setAccessibilityHidden(false);
                if let Widget::List(_, table) = &control.widget {
                    control.target.set_covered(table, false);
                }
            }
        }
    }

    fn sync_fills(&self) -> bool {
        let fills = self.ui.backgrounds();
        let mut changed = false;
        for (key, area) in &self.areas {
            changed |= area.set_fills(fills.iter().filter(|fill| fill.scroll == Some(*key)));
        }
        let page: Vec<_> = fills
            .iter()
            .filter(|fill| fill.scroll.is_none())
            .copied()
            .collect();
        if *self.content.ivars().fills.borrow() != page {
            self.content.ivars().fills.replace(page);
            self.content.setNeedsDisplay(true);
            changed = true;
        }
        changed
    }

    fn sync_areas(&mut self) {
        let areas = self.ui.scroll_areas();
        self.areas
            .retain(|key, _| areas.iter().any(|area| area.key == *key));
        let height = self.content.bounds().size.height;
        for area in areas {
            let view = self.areas.entry(area.key).or_insert_with(|| {
                area::Area::new(
                    self.window.mtm(),
                    area.key,
                    area.label,
                    &self.content,
                    self.scrollbars,
                )
            });
            view.sync(area, height);
        }
        let mut reading = Reading::default();
        if !areas.is_empty() {
            for node in self.ui.nodes() {
                if let Some(area) = node.scroll.filter(|area| !reading.areas.contains(area)) {
                    reading.areas.push(area);
                    reading.order.push(area);
                }
                if node.scroll.is_none() {
                    reading.order.push(node.key);
                }
            }
        }
        self.content.ivars().reading.replace(reading);
    }

    fn report_scroll_offsets(&mut self) {
        for (key, area) in &self.areas {
            self.ui.set_scroll_offset(key, area.offset());
        }
    }

    fn sync(&mut self, initial: bool) {
        self.ui.poll_frame(|| {
            dispatch2::DispatchQueue::main().exec_async(|| {
                send(Event::Local);
            });
        });
        self.sync_dialog();
        self.row_opener = None;
        self.sync_preview();
        let mtm = self.window.mtm();
        self.sync_areas();
        let fills_changed = self.sync_fills();
        self.ui.sync_suspended_editor(
            &mut self.suspended,
            &mut self.mounted,
            |m| match &m.widget {
                Widget::Editor(e) => e.id.get(),
                _ => None,
            },
            |m| m.view().removeFromSuperview(),
            |m| self.content.addSubview(m.view()),
        );
        self.mounted.retain(|key, mounted| {
            let keep =
                self.ui
                    .node(key)
                    .is_some_and(|node| match (&mounted.widget, &node.control) {
                        (Widget::Button(_), Control::Button { binding, .. }) => {
                            mounted.binding == *binding
                                && mounted.hover_area.is_some() == node.control.is_scrollbar()
                        }
                        #[cfg(feature = "webview")]
                        (Widget::Web(current), Control::WebView { session, .. }) => {
                            current.same(session)
                        }
                        (widget, Control::Canvas { drawing, .. }) => {
                            mounted.role == Role::Canvas
                                && matches!(widget, Widget::Drawing(_)) == drawing.is_some()
                        }
                        (Widget::Field(_, wrapper, _), Control::Field { .. }) => {
                            wrapper.is_some() == framed_field(&node.control)
                        }
                        (Widget::Editor(e), Control::Editor { document_id, .. }) => {
                            e.id.get() == Some(*document_id)
                        }
                        (Widget::Image(_) | Widget::Label(_), Control::Label { .. }) => {
                            matches!(mounted.widget, Widget::Image(_)) == is_image(&node.control)
                        }
                        _ => node.control.role() == mounted.role,
                    });
            if !keep {
                mounted.unmount();
            }
            keep
        });
        if let Some((key, change)) = self.ui.pending_editor_edit() {
            if let (
                Some(Mounted {
                    widget: Widget::Editor(editor),
                    ..
                }),
                Some(Control::Editor { value, .. }),
            ) = (
                self.mounted.get(key),
                self.ui.node(key).map(|node| &node.control),
            ) {
                editor.replace(change, value);
            }
        }
        let nodes = self.ui.nodes();
        let (headers, rest): (Vec<_>, Vec<_>) = nodes.iter().partition(|n| n.header_of.is_some());
        for node in rest.into_iter().chain(headers) {
            let row = match &node.control {
                Control::Field {
                    row_title: Some((key, id)),
                    ..
                } => self.mounted.get(key).and_then(|m| m.title_frame(*id)),
                _ => node.header_of.and_then(|list| {
                    let Widget::List(_, table) = &self.mounted.get(list)?.widget else {
                        return None;
                    };
                    let origin = self.ui.node(list)?.bounds;
                    let b = node.bounds;
                    Some((
                        table.clone(),
                        NSRect::new(
                            NSPoint::new(b.x - origin.x, b.y - origin.y),
                            NSSize::new(b.width, b.height),
                        ),
                    ))
                }),
            };
            let (parent, frame): (&NSView, NSRect) = if let Some((table, frame)) = &row {
                (table, *frame)
            } else if let Some(area) = node.scroll.and_then(|key| self.areas.get(key)) {
                let b = node.bounds;
                (
                    area.page(),
                    NSRect::new(NSPoint::new(b.x, b.y), NSSize::new(b.width, b.height)),
                )
            } else {
                let b = node.bounds;
                (
                    &self.content,
                    NSRect::new(
                        NSPoint::new(b.x, self.content.bounds().size.height - b.y - b.height),
                        NSSize::new(b.width, b.height),
                    ),
                )
            };
            let moved = |view: &NSView| {
                // SAFETY: Mounted views are read on the main thread and objc2 retains the superview.
                let current = unsafe { view.superview() };
                current.as_deref() != Some(parent)
            };
            #[cfg(feature = "reference-appkit")]
            let mut restore = false;
            #[cfg(feature = "reference-appkit")]
            if node.control.role() == Role::Button {
                if self.covered.is_none()
                    && self.drawn.as_mut().is_some_and(|drawn| {
                        self.theme.is_some_and(|theme| {
                            drawn.sync(node, theme, parent, frame, &mut self.mounted)
                        })
                    })
                {
                    continue;
                }
                if matches!(
                    self.mounted.get(node.key).map(|m| &m.widget),
                    Some(Widget::Drawn(_))
                ) {
                    restore = self
                        .mounted
                        .remove(node.key)
                        .is_some_and(|m| m.replace_button(&self.window));
                }
            }
            let control = self.mounted.entry(node.key).or_insert_with(|| {
                let mounted =
                    Mounted::make(mtm, node.key, &node.control, self.theme, self.scrollbars);
                parent.addSubview(mounted.view());
                mounted
            });
            if moved(control.view()) {
                parent.addSubview(control.view());
            }
            control.sync(
                node,
                frame,
                self.theme,
                self.ui.backgrounds(),
                fills_changed,
            );
            #[cfg(feature = "reference-appkit")]
            if restore {
                self.window.makeFirstResponder(Some(control.responder()));
            }
        }
        if self.covered.is_some() {
            let keys = self.dialog_keys();
            for (i, v) in keys.iter().enumerate() {
                // SAFETY: Each responder is retained by the current dialog.
                unsafe {
                    v.setNextKeyView(Some(keys[(i + 1) % keys.len()]));
                }
            }
        }
        let request = self.ui.take_editor_selection();
        let focus = request.as_ref().map(|(key, _)| *key).or_else(|| {
            if !initial {
                return None;
            }
            self.ui
                .nodes()
                .iter()
                .find(|n| matches!(n.control.role(), Role::Field | Role::Editor))
                .map(|n| n.key)
        });
        if let Some(control) = focus.and_then(|k| self.mounted.get(k)) {
            self.window.makeFirstResponder(Some(control.responder()));
            if let (Some((key, Some(range))), Widget::Editor(editor)) = (request, &control.widget) {
                if let Some(Control::Editor { value, .. }) =
                    self.ui.node(key).map(|node| &node.control)
                {
                    let text: &NSText = &editor.view;
                    if !NSTextInputClient::hasMarkedText(&*editor.view)
                        && text.string().to_string() == *value
                    {
                        let start = crate::edit::to_utf16(value, range.start);
                        text.setSelectedRange(objc2_foundation::NSRange::new(
                            start,
                            crate::edit::to_utf16(value, range.end) - start,
                        ));
                        text.scrollRangeToVisible(text.selectedRange());
                    }
                }
            }
            if let Widget::Field(field, _, _) = &control.widget {
                control.target.sync_caret(field);
                if matches!(
                    focus
                        .and_then(|k| self.ui.node(k))
                        .map(|node| &node.control),
                    Some(Control::Field {
                        select_on_focus: true,
                        ..
                    })
                ) {
                    // SAFETY: A focused native field accepts a nil sender.
                    unsafe { field.selectText(None) };
                }
            }
        }
        if let Some((key, id)) = self.ui.take_row_menu() {
            self.open_row_menu(key, id);
        }
        if let Some(prompt) = self.ui.take_file_prompt() {
            let (panel, open) = if let Some(name) = prompt.suggested_name {
                let panel = NSSavePanel::savePanel(self.window.mtm());
                panel.setNameFieldStringValue(&NSString::from_str(name));
                (panel, None)
            } else {
                let panel = NSOpenPanel::openPanel(self.window.mtm());
                panel.setCanChooseDirectories(prompt.folder);
                panel.setCanChooseFiles(!prompt.folder);
                panel.setCanCreateDirectories(prompt.folder);
                panel.setAllowsMultipleSelection(!prompt.folder);
                (Retained::into_super(panel.clone()), Some(panel))
            };
            panel.setPrompt(Some(&NSString::from_str(prompt.title)));
            let save = panel.clone();
            let pending = RefCell::new(Some(prompt));
            let done = block2::RcBlock::new(move |response: NSModalResponse| {
                let Some(prompt) = pending.take() else { return };
                let paths = if response == NSModalResponseOK {
                    open.as_ref()
                        .map_or_else(
                            || save.URL().into_iter().collect::<Vec<_>>(),
                            |open| open.URLs().to_vec(),
                        )
                        .iter()
                        .map(|url| {
                            url.to_file_path()
                                .ok_or_else(|| io::Error::other("Expected a local file"))
                        })
                        .collect()
                } else if response == NSModalResponseCancel {
                    Ok(Vec::new())
                } else {
                    Err(io::Error::other("File chooser unavailable"))
                };
                dispatch2::DispatchQueue::main().exec_async(move || {
                    if let Some(result) = prompt.finish(paths) {
                        send(Event::Ready(Box::new(result)));
                    }
                });
            });
            panel.beginSheetModalForWindow_completionHandler(&self.window, &done);
        }
        for req in self.ui.take_requests() {
            req.dispatch_on_apple(|result| {
                send(Event::Ready(Box::new(result)));
            });
        }
    }
}

fn copy_text(board: &NSPasteboard, text: &str) -> bool {
    let text = NSString::from_str(text);
    board.clearContents();
    // SAFETY: The string type is a constant supplied by AppKit.
    board.setString_forType(&text, unsafe { NSPasteboardTypeString })
}

#[test]
fn clipboard_round_trip_on_a_private_pasteboard() {
    objc2::rc::autoreleasepool(|_| {
        let board = NSPasteboard::pasteboardWithUniqueName();
        let value = "Example 🍊\n選択";
        assert!(copy_text(&board, value));
        // SAFETY: The string type is a constant supplied by AppKit.
        let read = board.stringForType(unsafe { NSPasteboardTypeString });
        assert_eq!(read.unwrap().to_string(), value);
        board.clearContents();
    });
}

fn menu(app: &NSApplication, mtm: MainThreadMarker) {
    let bar = NSMenu::new(mtm);
    let file = NSMenuItem::new(mtm);
    let edit = NSMenuItem::new(mtm);
    let actions = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Edit"));
    let system = NSMenu::new(mtm);
    // SAFETY: Standard single-sender actions resolved via AppKit's responder chain.
    unsafe {
        system.addItemWithTitle_action_keyEquivalent(
            &NSString::from_str("Quit"),
            Some(sel!(terminate:)),
            &NSString::from_str("q"),
        );
        for (title, action, key) in [
            ("Undo", sel!(undo:), "z"),
            ("Redo", sel!(redo:), "Z"),
            ("Cut", sel!(cut:), "x"),
            ("Copy", sel!(copy:), "c"),
            ("Paste", sel!(paste:), "v"),
            ("Select All", sel!(selectAll:), "a"),
        ] {
            actions.addItemWithTitle_action_keyEquivalent(
                &NSString::from_str(title),
                Some(action),
                &NSString::from_str(key),
            );
        }
    }
    bar.addItem(&file);
    bar.addItem(&edit);
    file.setSubmenu(Some(&system));
    edit.setSubmenu(Some(&actions));
    app.setMainMenu(Some(&bar));
}

fn announce(text: &str) {
    use objc2_app_kit::{
        NSAccessibilityAnnouncementKey, NSAccessibilityAnnouncementRequestedNotification,
        NSAccessibilityPostNotificationWithUserInfo,
    };
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let text = NSString::from_str(text);
    // SAFETY: AppKit owns the announcement constants for the process lifetime,
    // and the dictionary maps the announcement key to a string as documented.
    unsafe {
        let info = objc2_foundation::NSDictionary::from_slices(
            &[NSAccessibilityAnnouncementKey],
            &[text.as_ref()],
        );
        NSAccessibilityPostNotificationWithUserInfo(
            &app,
            NSAccessibilityAnnouncementRequestedNotification,
            Some(&info),
        );
    }
}

pub(super) fn run<M: App>(title: &str, width: u16, height: u16, model: M) -> io::Result<()> {
    let mtm = MainThreadMarker::new()
        .ok_or_else(|| io::Error::other("run must be called on the main thread"))?;
    if HANDLER.with_borrow(Option::is_some) {
        return Err(io::Error::other("Peel is already running"));
    }
    let app = NSApplication::sharedApplication(mtm);
    let delegate = Target::make(mtm, "window", None);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    menu(&app, mtm);
    let bar = model.title_bar();
    let size = NSSize::new(width.into(), height.into());
    // SAFETY: Created on the main thread and retained by Host. Disable
    // AppKit's default self-release on close before displaying it.
    let window = unsafe {
        let window = PeelWindow::alloc(mtm).set_ivars(std::cell::Cell::new(false));
        let frame = NSRect::new(NSPoint::new(0., 0.), size);
        let mut style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::Miniaturizable;
        if bar.is_some() {
            style |= NSWindowStyleMask::FullSizeContentView;
        }
        let window: Retained<PeelWindow> = msg_send![super(window),initWithContentRect:frame, styleMask:style, backing:NSBackingStoreType::Buffered, defer:false];
        let window = window.into_super();
        window.setReleasedWhenClosed(false);
        window
    };
    window.setContentMinSize(NSSize::new(size.width.min(340.), size.height.min(250.)));
    let theme = model.theme();
    let scrollbars = model.scrollbar_style();
    if let Some(theme) = theme {
        // SAFETY: Both immutable AppKit appearance names exist on supported macOS releases.
        let appearance = unsafe {
            if theme.dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        };
        let appearance = NSAppearance::appearanceNamed(appearance);
        window.setAppearance(appearance.as_deref());
        window.setBackgroundColor(Some(&style::color(theme.window)));
    }
    window.setTitle(&NSString::from_str(title));
    if bar.is_some() {
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitlebarAppearsTransparent(true);
        window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    }
    window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    window.center();
    let content = Content::alloc(mtm).set_ivars(Surface {
        bar,
        ..Default::default()
    });
    // SAFETY: The initialized Rust ivars belong to this allocated NSView subclass.
    let content: Retained<Content> = unsafe {
        msg_send![super(content), initWithFrame: NSRect::new(NSPoint::new(0., 0.), size)]
    };
    window.setContentView(Some(&content));
    content.setWantsLayer(true);
    let mut ui = Session::create(model, size.width, size.height, Some(Vec::new()), bar);
    ui.set_clipboard_reader(|| {
        // SAFETY: AppKit supplies this immutable pasteboard type constant.
        NSPasteboard::generalPasteboard()
            .stringForType(unsafe { NSPasteboardTypeString })
            .map(|s| s.to_string())
    });
    ui.set_clipboard_writer(|value| copy_text(&NSPasteboard::generalPasteboard(), value));
    ui.set_alert_sink(crate::apple_alert::post);
    crate::apple_alert::listen(|target| {
        send(Event::Alert(target));
    });
    ui.set_announcer(announce);
    let mut host = Host {
        scrollbars,
        preview: None,
        suspended: Default::default(),
        covered: None,
        row_opener: None,
        theme,
        window: window.clone(),
        content,
        mounted: HashMap::new(),
        areas: HashMap::new(),
        #[cfg(feature = "reference-appkit")]
        drawn: drawn::Buttons::requested(),
        ui,
    };
    host.sync(true);
    let host = RefCell::new(host);
    HANDLER.replace(Some(Rc::new(move |event| {
        host.try_borrow_mut()
            .is_ok_and(|mut host| host.event(event))
    })));
    if assumed_key() {
        window.orderBack(None);
    } else {
        window.makeKeyAndOrderFront(None);
    }
    if let Some(bar) = bar {
        chrome::layout(&window, bar);
    }
    if !assumed_key() {
        app.activate();
    }
    let monitor = block2::RcBlock::new(|event: std::ptr::NonNull<NSEvent>| {
        // SAFETY: AppKit supplies a live event for the duration of this callback.
        release(unsafe { event.as_ref() });
        event.as_ptr()
    });
    // SAFETY: The callback always returns the original event unmodified.
    let observer = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(
            NSEventMask::KeyUp | NSEventMask::FlagsChanged,
            &monitor,
        )
    };
    app.run();
    if let Some(observer) = observer {
        // SAFETY: The token came from this monitor and is removed once.
        unsafe { NSEvent::removeMonitor(&observer) };
    }
    HANDLER.take();
    app.setDelegate(None);
    Ok(())
}
