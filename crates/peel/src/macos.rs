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
mod group;
mod gutter;
mod host;
mod list;
mod metal;
mod mounted;
mod move_mark;
mod paste;
mod pointer;
mod reveal;
mod reveal_field;
mod rows;
mod scrollbar;
mod style;
mod transfer;
#[cfg(feature = "webview")]
pub(super) mod web;
use crate::{App, Completion, Control, Input, Key, Node, Role, Rows, Session};
use crate::{Shortcut, ShortcutKey, ShortcutRelease, Theme};
use host::Host;
use mounted::{Mounted, Widget};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel, DefinedClass, MainThreadOnly,
};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSArray, NSIndexSet, NSNotification, NSObject, NSObjectProtocol, NSPoint,
    NSRect, NSSize, NSString,
};
use std::{any::Any, cell::RefCell, collections::HashMap, io, rc::Rc};

enum Event {
    RowTooltip(rows::tooltip::Signal),
    Row(crate::RowPointer),
    Range(Retained<NSEvent>),
    CancelRange,
    ScrollbarHover(Key, bool),
    Pointer(Option<(f64, f64)>),
    Motion,
    Wheel(Retained<NSEvent>),
    DocumentKey(Retained<NSEvent>),
    Shortcut(Shortcut, u16, bool),
    Paste,
    Release(ShortcutRelease),
    Character(char),
    DialogButton(DialogKey),
    Input(Key, Input),
    RowAction(Key, u64, Key, NSRect),
    #[cfg(feature = "reference-appkit")]
    DrawnPress(Key),
    Drawing(Key, crate::DrawEvent),
    Resize,
    FullScreen(bool),
    Active(bool),
    Focus,
    DragFiles(Option<(f64, f64)>),
    DropFiles(f64, f64, Vec<std::path::PathBuf>),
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
        || !(flags.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Option)
            || matches!(named_key(event.keyCode()), Some(ShortcutKey::Function(_))))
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
            if made {
                dispatch2::DispatchQueue::main().exec_async(|| { send(Event::Focus); });
            }
            made
        }

        #[unsafe(method(peelPaste:))]
        fn paste(&self, sender: Option<&AnyObject>) {
            if !(self.isKeyWindow() && send(Event::Paste)) {
                paste::forward(self, sender);
            }
        }

        #[unsafe(method(validateMenuItem:))]
        fn validate(&self, item: &NSMenuItem) -> bool {
            if paste::is_paste(item) {
                paste::enabled(self)
            } else {
                // SAFETY: Forward the same menu item to NSWindow's validation.
                unsafe { msg_send![super(self), validateMenuItem: item] }
            }
        }

        #[unsafe(method(sendEvent:))]
        fn deliver(&self, event:&NSEvent) {
            release(event);
            if event.r#type()==NSEventType::KeyDown && self.firstResponder().as_deref().and_then(|v| v.downcast_ref::<drawing::Canvas>()).is_some_and(|view| view.key(event)) { return; }
            if matches!(event.r#type(),NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged | NSEventType::LeftMouseUp)
                && send(Event::Range(objc2::Message::retain(event))) {return;}
            if event.r#type()==NSEventType::KeyDown && event.keyCode()==53 && send(Event::CancelRange) {return;}
            if event.r#type()==NSEventType::ScrollWheel && send(Event::Wheel(objc2::Message::retain(event))) {return;}
            if event.r#type()==NSEventType::KeyDown && !event.modifierFlags().intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Option)
                && shortcut(event).is_some_and(|key|send(Event::Shortcut(key,event.keyCode(),event.isARepeat()))) {return;}
            if event.r#type()==NSEventType::KeyDown && self.firstResponder().as_deref().is_some_and(document::is_document)
                && send(Event::DocumentKey(objc2::Message::retain(event))) {return;}
            if !event.modifierFlags().contains(NSEventModifierFlags::Command) && event.modifierFlags().contains(NSEventModifierFlags::Option)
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
        #[unsafe(method(mouseMoved:))]
        fn pointer_moved(&self, event: &NSEvent) {
            send(Event::Pointer(Some(pointer::location(self, event))));
        }
        #[unsafe(method(mouseExited:))]
        fn pointer_left(&self, _: &NSEvent) {
            send(Event::Pointer(None));
        }
        #[unsafe(method(draggingEntered:))]
        fn drag_enter(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation { transfer::drag(self, info) }
        #[unsafe(method(draggingUpdated:))]
        fn drag_move(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation { transfer::drag(self, info) }
        #[unsafe(method(draggingExited:))]
        fn drag_leave(&self, _: Option<&ProtocolObject<dyn NSDraggingInfo>>) { transfer::leave() }
        #[unsafe(method(performDragOperation:))]
        fn drop_files(&self, info: &ProtocolObject<dyn NSDraggingInfo>) -> bool { transfer::drop(self, info) }
        #[unsafe(method_id(accessibilityChildren))]
        fn accessibility_children(&self) -> Option<Retained<NSArray>> {
            // SAFETY: NSView supplies its accessible subviews on the main thread.
            let children: Option<Retained<NSArray>> = unsafe { msg_send![super(self), accessibilityChildren] };
            in_reading_order(&self.ivars().reading.borrow(), children).map(group::collapse)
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
    secure: std::cell::Cell<Option<u64>>,
    hover: std::cell::Cell<Option<(u64, Option<usize>)>>,
    menu_open: std::cell::Cell<Option<u64>>,
    reopen: std::cell::Cell<Option<u64>>,
    covered: std::cell::Cell<Option<bool>>,
    held: std::cell::Cell<Option<rows::Held>>,
    transfer: std::cell::Cell<bool>,
    within: std::cell::Cell<bool>,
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
        fn entered_full_screen(&self,_:&NSNotification) {send(Event::FullScreen(true));}

        #[unsafe(method(windowDidExitFullScreen:))]
        fn exited_full_screen(&self,_:&NSNotification) {send(Event::FullScreen(false));}

        #[unsafe(method(windowDidFailToEnterFullScreen:))]
        fn failed_full_screen(&self,_:&NSWindow) {send(Event::FullScreen(false));}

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
                let value=field.stringValue().to_string();
                let input=if self.ivars().secure.get().is_some() {Input::Secret(crate::SecretText::new(value))} else {Input::Edit(value)};
                send(Event::Input(self.ivars().key,input));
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
            usize::try_from(index)
                .ok()
                .and_then(|i| rows.items().get(i))
                .map_or(table.rowHeight(), |item| rows::card_height(item, self.ivars().theme.is_some(), &rows, table.rowHeight()))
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
            document::focus_choice(button);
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
            secure: Default::default(),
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
            within: Default::default(),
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
            ("Paste", sel!(peelPaste:), "v"),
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
    transfer::accept_files(&content);
    pointer::track(&content);
    content.setWantsLayer(true);
    let mut ui = Session::create(model, size.width, size.height, Some(Vec::new()), bar);
    ui.set_clipboard_reader(transfer::read_text);
    ui.set_clipboard_writer(|value| transfer::copy_text(&NSPasteboard::generalPasteboard(), value));
    ui.set_transfer_reader(transfer::read);
    ui.set_alert_sink(crate::apple_alert::post);
    crate::apple_alert::listen(|target| {
        send(Event::Alert(target));
    });
    ui.set_announcer(announce);
    let mut host = Host {
        scrollbars,
        preview: None,
        tooltip: Default::default(),
        move_mark: None,
        suspended: Default::default(),
        covered: None,
        presentation: Default::default(),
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
    let motion = rows::pulse::observe();
    app.run();
    drop(motion);
    if let Some(observer) = observer {
        // SAFETY: The token came from this monitor and is removed once.
        unsafe { NSEvent::removeMonitor(&observer) };
    }
    HANDLER.take();
    app.setDelegate(None);
    Ok(())
}
