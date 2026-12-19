use super::{
    send,
    style::{self, Appearance},
    text, wide, Event,
};
use crate::{edit, Control, Input, Key, Node, Rect, Role, Rows, Scene, TextSnapshot};
use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::InvalidateRect,
        System::{
            LibraryLoader::GetModuleHandleW,
            SystemServices::{SS_CENTER, SS_NOPREFIX, SS_RIGHT},
        },
        UI::{
            Controls::*,
            Input::KeyboardAndMouse::*,
            Shell::{DefSubclassProc, GetWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
};

fn reveal_horizontal(hwnd: HWND, range: std::ops::Range<usize>) {
    const EM_GETSCROLLPOS: u32 = WM_USER + 221;
    const EM_SETSCROLLPOS: u32 = WM_USER + 222;
    let mut rect = RECT::default();
    let mut scroll = POINT::default();
    // SAFETY: Synchronous Rich Edit messages to our document. All output
    // buffers are live through each call. Use full-width point coordinates.
    unsafe {
        SendMessageW(hwnd, EM_GETRECT, 0, (&raw mut rect) as isize);
        let x = |index| {
            let mut point = POINT::default();
            SendMessageW(
                hwnd,
                EM_POSFROMCHAR,
                (&raw mut point) as usize,
                isize::try_from(index).expect("text index"),
            );
            point.x
        };
        let start = x(range.start);
        let end = x(range.end);
        if start >= rect.left && end < rect.right {
            return;
        }
        SendMessageW(hwnd, EM_GETSCROLLPOS, 0, (&raw mut scroll) as isize);
        let delta = (end - rect.right + 1).max(0).min(start - rect.left);
        scroll.x = (scroll.x + delta).max(0);
        SendMessageW(hwnd, EM_SETSCROLLPOS, 0, (&raw mut scroll) as isize);
    }
}

fn shifted() -> bool {
    // SAFETY: Read only the modifier state of the UI thread.
    unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 }
}

fn unmodified() -> bool {
    // SAFETY: Query only this thread's key state.
    unsafe {
        [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .into_iter()
            .all(|k| GetKeyState(i32::from(k)) >= 0)
    }
}

const CANVAS: usize = 1;
const DRAWING: usize = 19;
const SEARCH: usize = 2;
const EDITOR: usize = 3;
const LIST: usize = 4;
const DIVIDER: usize = 5;
const DOCUMENT: usize = 6;
const CHECKS: usize = 7;
const DRAGGABLE: usize = 16;
const RANGE: usize = 17;
const SCROLLBAR: usize = 18;
const IME: usize = 8;

thread_local! {
    static LINK: std::cell::Cell<Option<(Key,u64)>> = const { std::cell::Cell::new(None) };
    static PRESSED: std::cell::Cell<Option<(Key, Input)>> = const { std::cell::Cell::new(None) };
    static NAVIGATING: std::cell::Cell<HWND> = const { std::cell::Cell::new(null_mut()) };
}

pub(super) fn composing(hwnd: HWND) -> bool {
    let mut state = 0;
    // SAFETY: Query our own subclass on the UI thread. The out pointer lives
    // for the call. Unsubclassed controls have no pending text composition.
    unsafe { GetWindowSubclass(hwnd, Some(subclass), 1, &mut state) != 0 && state & IME != 0 }
}

fn coordinates(location: LPARAM) -> POINT {
    let [a, b, c, d, ..] = location.to_le_bytes();
    POINT {
        x: i32::from(i16::from_le_bytes([a, b])),
        y: i32::from(i16::from_le_bytes([c, d])),
    }
}

fn document_hit(hwnd: HWND, point: POINT) -> Option<(Key, u64)> {
    // SAFETY: Rich Edit uses UTF-16 positions and borrows the points only
    // for the synchronous message. Ignore the nearest character in margins.
    unsafe {
        let mut rect = RECT::default();
        SendMessageW(hwnd, EM_GETRECT, 0, (&raw mut rect) as isize);
        if !(rect.left..rect.right).contains(&point.x)
            || !(rect.top..rect.bottom).contains(&point.y)
        {
            return None;
        }
        let mut offset = SendMessageW(hwnd, EM_CHARFROMPOS, 0, (&raw const point) as isize);
        if offset < 0 {
            return None;
        }
        let position = |at| {
            let mut p = POINT::default();
            SendMessageW(hwnd, EM_POSFROMCHAR, (&raw mut p) as usize, at);
            p
        };
        let origin = position(offset);
        if point.y < origin.y {
            return None;
        }
        if point.x < origin.x {
            if offset == 0 {
                return None;
            }
            let left = position(offset - 1);
            if left.y != origin.y || point.x < left.x {
                return None;
            }
            offset -= 1;
        }
        let mut result = None;
        send(Event::TextAction(
            hwnd,
            usize::try_from(offset).ok()?,
            &mut result,
        ));
        result
    }
}

fn list_hit(hwnd: HWND, point: &mut POINT, keyboard: bool) -> Option<(usize, RECT)> {
    // SAFETY: Query only the live fixed-height LISTBOX during message dispatch.
    unsafe {
        let index = if keyboard {
            SendMessageW(hwnd, LB_GETCURSEL, 0, 0)
        } else {
            let height = SendMessageW(hwnd, LB_GETITEMHEIGHT, 0, 0);
            if height <= 0 || point.y < 0 {
                return None;
            }
            SendMessageW(hwnd, LB_GETTOPINDEX, 0, 0) + point.y as isize / height
        };
        let Ok(index) = usize::try_from(index) else {
            return None;
        };
        let mut rect = RECT::default();
        if SendMessageW(hwnd, LB_GETITEMRECT, index, (&raw mut rect) as isize) < 0 {
            return None;
        }
        if keyboard {
            point.x = rect.left;
            point.y = rect.bottom;
        } else if point.x < rect.left
            || point.x >= rect.right
            || point.y < rect.top
            || point.y >= rect.bottom
        {
            return None;
        }
        Some((index, rect))
    }
}

pub(super) fn post_row_menu(hwnd: HWND, index: usize) {
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    let mut rect = RECT::default();
    // SAFETY: A synchronous query of this host's live LISTBOX and a posted
    // message that carries only screen coordinates.
    unsafe {
        if SendMessageW(hwnd, LB_GETITEMRECT, index, (&raw mut rect) as isize) < 0 {
            return;
        }
        let mut point = POINT {
            x: rect.left,
            y: rect.top + (rect.bottom - rect.top) / 2,
        };
        if ClientToScreen(hwnd, &mut point) == 0 {
            return;
        }
        let (Ok(x), Ok(y)) = (i16::try_from(point.x), i16::try_from(point.y)) else {
            return;
        };
        let [a, b] = x.to_le_bytes();
        let [c, d] = y.to_le_bytes();
        let location = i32::from_le_bytes([a, b, c, d]);
        PostMessageW(
            hwnd,
            WM_CONTEXTMENU,
            hwnd.addr(),
            LPARAM::try_from(location).unwrap_or(-1),
        );
    }
}

fn row_point(hwnd: HWND, location: LPARAM) -> (f64, f64) {
    let mut point = coordinates(location);
    // SAFETY: The subclass and its parent are live for this mouse message.
    let scale = unsafe {
        let parent = GetParent(hwnd);
        windows_sys::Win32::Graphics::Gdi::MapWindowPoints(hwnd, parent, &raw mut point, 1);
        style::scale(parent)
    };
    (f64::from(point.x) / scale, f64::from(point.y) / scale)
}

fn row_hit(hwnd: HWND, location: LPARAM) -> Option<(Key, Input)> {
    let mut point = coordinates(location);
    let mut client = RECT::default();
    // SAFETY: Mouse capture can deliver releases outside this live list box.
    if unsafe { GetClientRect(hwnd, &raw mut client) } == 0
        || point.x < 0
        || point.x >= client.right
        || point.y < 0
        || point.y >= client.bottom
    {
        return None;
    }
    let (index, rect) = list_hit(hwnd, &mut point, false)?;
    let mut result = None;
    send(Event::ListRow(hwnd, index, false, &mut result));
    let (key, row) = result?;
    let Some(checked) = row.checked else {
        return Some((key, Input::Open(row.id)));
    };
    let input = if point.x - rect.left < rect.bottom - rect.top {
        Input::Check(row.id, !checked)
    } else {
        Input::Open(row.id)
    };
    Some((key, input))
}

fn context_menu(hwnd: HWND, location: LPARAM) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
    // SAFETY: Called synchronously for this host's LISTBOX. Rectangles live
    // through their queries. TrackPopupMenu pumps messages, so copy the row
    // and release the host borrow before opening it. Never retain a row index.
    unsafe {
        let keyboard = location == -1;
        let mut point = coordinates(location);
        if !keyboard && ScreenToClient(hwnd, &mut point) == 0 {
            return false;
        }
        let Some((index, _)) = list_hit(hwnd, &mut point, keyboard) else {
            return false;
        };
        if ClientToScreen(hwnd, &mut point) == 0 {
            return false;
        }
        let mut result = None;
        send(Event::ListRow(hwnd, index, true, &mut result));
        let Some((key, row)) = result else {
            return false;
        };
        let Some(commands) = row.commands.clone() else {
            return false;
        };
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return false;
        }
        for (i, command) in commands.iter().enumerate() {
            let appended = if command.is_separator() {
                AppendMenuW(menu, MF_SEPARATOR, 0, null())
            } else {
                AppendMenuW(
                    menu,
                    if row.command_enabled(command.key) {
                        MF_STRING
                    } else {
                        MF_STRING | MF_GRAYED
                    },
                    i + 1,
                    wide(&command.label.replace('&', "&&")).as_ptr(),
                )
            };
            if appended == 0 {
                DestroyMenu(menu);
                return false;
            }
        }
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        if let Some(command) = usize::try_from(chosen)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| commands.get(i))
            .filter(|command| row.command_enabled(command.key))
        {
            send(Event::RowInput(
                key,
                Input::ContextMenu(row.id, command.key),
            ));
        }
        true
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    state: usize,
) -> LRESULT {
    // SAFETY: Comctl32 calls this for our own child. The data consists of
    // flags, never a borrowed Rust pointer. Unhandled messages go to Windows.
    unsafe {
        let checkable = state == CHECKS;
        let track = checkable || state == DRAGGABLE;
        if matches!(state, SCROLLBAR | DIVIDER) && msg == WM_MOUSEMOVE && GetCapture() != hwnd {
            let mut track = TRACKMOUSEEVENT {
                cbSize: u32::try_from(size_of::<TRACKMOUSEEVENT>()).expect("tracking size"),
                dwFlags: TME_QUERY,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            if TrackMouseEvent(&mut track) != 0
                && (track.hwndTrack != hwnd || track.dwFlags & TME_LEAVE == 0)
            {
                track.hwndTrack = hwnd;
                track.dwFlags = TME_LEAVE;
                if TrackMouseEvent(&mut track) != 0 {
                    send(if state == SCROLLBAR {
                        Event::ScrollbarHover(hwnd, true)
                    } else {
                        Event::Divider(hwnd, crate::DividerEvent::Hover(true))
                    });
                }
            }
        }
        if state == SCROLLBAR && msg == WM_MOUSELEAVE {
            send(Event::ScrollbarHover(hwnd, false));
            return 0;
        }
        let state = if track {
            LIST
        } else if state == SCROLLBAR {
            RANGE
        } else {
            state
        };
        match (state, msg) {
            (RANGE, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) => {
                let (x, y) = row_point(hwnd, l);
                if send(Event::Range(crate::ViewportPointer::Press(x, y))).is_some() {
                    SetFocus(hwnd);
                    SetCapture(hwnd);
                    return 0;
                }
            }
            (RANGE, WM_MOUSEMOVE) if GetCapture() == hwnd && w & 1 != 0 => {
                let (x, y) = row_point(hwnd, l);
                send(Event::Range(crate::ViewportPointer::Move(x, y)));
                return 0;
            }
            (RANGE, WM_KEYDOWN) if w == usize::from(VK_ESCAPE) && GetCapture() == hwnd => {
                ReleaseCapture();
                return 0;
            }
            (RANGE, WM_LBUTTONUP) if GetCapture() == hwnd => {
                let (x, y) = row_point(hwnd, l);
                let handled = send(Event::Range(crate::ViewportPointer::Release(x, y))).is_some();
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                if handled {
                    return 0;
                }
            }
            (RANGE, WM_CAPTURECHANGED) => {
                send(Event::Range(crate::ViewportPointer::Cancel));
            }
            (LIST, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) if track => {
                if let Some(hit) = row_hit(hwnd, l) {
                    SetFocus(hwnd);
                    SetCapture(hwnd);
                    if let Input::Open(row) = hit.1 {
                        let (x, y) = row_point(hwnd, l);
                        send(Event::Row(crate::RowPointer::Press(hit.0, row, x, y)));
                    }
                    PRESSED.set(Some(hit));
                    return 0;
                }
            }
            (LIST, WM_MOUSEMOVE) if track && GetCapture() == hwnd && w & 1 != 0 => {
                let (x, y) = row_point(hwnd, l);
                send(Event::Row(crate::RowPointer::Move(x, y)));
                return 0;
            }
            (LIST, WM_KEYDOWN) if track && w == usize::from(VK_ESCAPE) && GetCapture() == hwnd => {
                send(Event::Row(crate::RowPointer::Cancel));
                ReleaseCapture();
                return 0;
            }
            (LIST, WM_LBUTTONUP) if track && GetCapture() == hwnd => {
                if let Some(press) = PRESSED.take() {
                    let (x, y) = row_point(hwnd, l);
                    ReleaseCapture();
                    if matches!(press.1, Input::Open(_))
                        && send(Event::Row(crate::RowPointer::Release(x, y))).is_some()
                    {
                        return 0;
                    }
                    if row_hit(hwnd, l).as_ref() == Some(&press) {
                        send(Event::RowInput(press.0, press.1));
                    }
                    return 0;
                }
            }
            (LIST, WM_CAPTURECHANGED) if track => {
                if PRESSED.take().is_some() {
                    send(Event::Row(crate::RowPointer::Cancel));
                }
            }
            (LIST, WM_CHAR) if checkable && w == usize::from(VK_SPACE) => return 0,
            (DOCUMENT, WM_SETCURSOR) if u32::try_from(l & 0xffff) == Ok(HTCLIENT) => {
                let mut point = POINT::default();
                if GetCursorPos(&mut point) != 0
                    && windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut point) != 0
                    && document_hit(hwnd, point).is_some()
                {
                    SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                    return 1;
                }
            }
            (DOCUMENT, WM_LBUTTONDOWN) => LINK.set(document_hit(hwnd, coordinates(l))),
            (DOCUMENT, WM_CAPTURECHANGED | WM_LBUTTONDBLCLK) => LINK.set(None),
            (DOCUMENT, WM_LBUTTONUP) => {
                let press = LINK.take();
                let result = DefSubclassProc(hwnd, msg, w, l);
                if let Some((key, action)) = press {
                    let (mut start, mut end) = (0u32, 0u32);
                    SendMessageW(
                        hwnd,
                        EM_GETSEL,
                        (&raw mut start) as usize,
                        (&raw mut end) as isize,
                    );
                    if start == end && document_hit(hwnd, coordinates(l)) == press {
                        send(Event::RowInput(key, Input::Open(action)));
                    }
                }
                return result;
            }
            (DOCUMENT, WM_NCDESTROY) => super::gutter::remove(hwnd),
            (DOCUMENT, WM_SIZE) => {
                let result = DefSubclassProc(hwnd, msg, w, l);
                super::gutter::resize(hwnd);
                return result;
            }
            (DOCUMENT, WM_PAINT | WM_PRINTCLIENT) => {
                let result = DefSubclassProc(hwnd, msg, w, l);
                super::gutter::paint(hwnd, (msg == WM_PRINTCLIENT).then_some(w as _));
                return result;
            }
            (DIVIDER, WM_NCHITTEST) => {
                return isize::try_from(HTCLIENT).expect("HTCLIENT fits LRESULT")
            }
            (DIVIDER, WM_PAINT) => {
                use windows_sys::Win32::Graphics::Gdi::{
                    BeginPaint, EndPaint, MapWindowPoints, SetViewportOrgEx, PAINTSTRUCT,
                };
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                if !dc.is_null() {
                    let mut offset = POINT::default();
                    MapWindowPoints(GetParent(hwnd), hwnd, &mut offset, 1);
                    SetViewportOrgEx(dc, offset.x, offset.y, null_mut());
                    send(Event::Erase(dc));
                    EndPaint(hwnd, &paint);
                }
                return 0;
            }
            (DIVIDER, WM_MOUSELEAVE) => {
                send(Event::Divider(hwnd, crate::DividerEvent::Hover(false)));
                return 0;
            }
            (DIVIDER, WM_SETCURSOR) => {
                SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
                return 1;
            }
            (DIVIDER, WM_LBUTTONDOWN | WM_MOUSEMOVE) => {
                use crate::DividerEvent::{Move, Press};
                use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
                let press = msg == WM_LBUTTONDOWN;
                if press {
                    SetCapture(hwnd);
                }
                let held =
                    w & usize::try_from(windows_sys::Win32::System::SystemServices::MK_LBUTTON)
                        .expect("button flag")
                        != 0;
                if GetCapture() == hwnd && (press || held) {
                    let [a, b, c, d, ..] = l.to_le_bytes();
                    let mut point = POINT {
                        x: i32::from(i16::from_le_bytes([a, b])),
                        y: i32::from(i16::from_le_bytes([c, d])),
                    };
                    let parent = GetParent(hwnd);
                    if ClientToScreen(hwnd, &mut point) != 0
                        && ScreenToClient(parent, &mut point) != 0
                    {
                        let x = style::pixels(f64::from(point.x) / style::scale(parent));
                        send(Event::Divider(hwnd, if press { Press(x) } else { Move(x) }));
                    }
                }
                return 0;
            }
            (DIVIDER, WM_LBUTTONUP) if GetCapture() == hwnd => {
                send(Event::Divider(hwnd, crate::DividerEvent::Release));
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                return 0;
            }
            (DIVIDER, WM_CAPTURECHANGED) => {
                send(Event::Divider(hwnd, crate::DividerEvent::Cancel));
                return 0;
            }
            (LIST, WM_CONTEXTMENU) if context_menu(hwnd, l) => return 0,
            (DRAWING, WM_SETTEXT) => return DefWindowProcW(hwnd, msg, w, l),
            (DRAWING, WM_ERASEBKGND) => return 1,
            (
                DRAWING,
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP
                | WM_MBUTTONUP,
            ) => {
                let [a, b, c, d, ..] = l.to_le_bytes();
                let scale = style::scale(hwnd);
                let x = f64::from(i16::from_le_bytes([a, b])) / scale;
                let y = f64::from(i16::from_le_bytes([c, d])) / scale;
                let event = match msg {
                    WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MBUTTONDOWN => {
                        SetFocus(hwnd);
                        SetCapture(hwnd);
                        crate::DrawEvent::Press {
                            x,
                            y,
                            pan: msg == WM_MBUTTONDOWN,
                            clicks: if msg == WM_LBUTTONDBLCLK { 2 } else { 1 },
                            shift: GetKeyState(i32::from(VK_SHIFT)) < 0,
                        }
                    }
                    _ if GetCapture() != hwnd => return DefSubclassProc(hwnd, msg, w, l),
                    WM_MOUSEMOVE => crate::DrawEvent::Drag { x, y },
                    _ => crate::DrawEvent::Release { x, y },
                };
                send(Event::Draw(hwnd, event));
                if matches!(msg, WM_LBUTTONUP | WM_MBUTTONUP) && GetCapture() == hwnd {
                    ReleaseCapture();
                }
                return 0;
            }
            (DRAWING, WM_CAPTURECHANGED | WM_CANCELMODE) => {
                send(Event::Draw(hwnd, crate::DrawEvent::Cancel));
                if GetCapture() == hwnd {
                    ReleaseCapture();
                }
                return 0;
            }
            (CANVAS | DRAWING, WM_PAINT) => {
                if let Some(r) = send(Event::Canvas(hwnd)) {
                    return r;
                }
            }
            (SEARCH | EDITOR, WM_IME_STARTCOMPOSITION) => {
                SetWindowSubclass(hwnd, Some(subclass), id, state | IME);
            }
            (_, WM_IME_ENDCOMPOSITION) => {
                SetWindowSubclass(hwnd, Some(subclass), id, state & !IME);
            }
            (SEARCH | EDITOR | LIST, WM_GETDLGCODE) if l != 0 => {
                let key = (*(l as *const MSG)).wParam;
                if key == usize::from(VK_RETURN)
                    || (checkable && key == usize::from(VK_SPACE))
                    || (state == SEARCH && key == usize::from(VK_ESCAPE))
                {
                    return isize::try_from(DLGC_WANTALLKEYS).expect("dialog code");
                }
            }
            (SEARCH | LIST, WM_KEYDOWN) | (EDITOR, WM_CHAR) => {
                if let Ok(key) = u32::try_from(w) {
                    if let Some(r) = send(Event::Key(hwnd, key)) {
                        return r;
                    }
                }
            }
            (SEARCH | LIST, WM_CHAR)
                if w == usize::from(VK_RETURN) || w == usize::from(VK_ESCAPE) =>
            {
                return 0
            }
            _ => {}
        }
        if state == LIST && matches!(msg, WM_KEYDOWN | WM_CHAR) {
            let previous = NAVIGATING.replace(hwnd);
            let result = DefSubclassProc(hwnd, msg, w, l);
            NAVIGATING.set(previous);
            return result;
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

pub(super) struct Mounted {
    label_alignment: u32,
    pub hit_area: bool,
    scrollbar: bool,
    presentation: Option<u64>,
    range: bool,
    checkable: bool,
    draggable: bool,
    wrap: bool,
    binding: Option<crate::ButtonBinding>,
    pub hwnd: HWND,
    pub role: Role,
    id: Option<u64>,
    rows: Rows,
    text: Option<TextSnapshot>,
    horizontal_scroll: bool,
    search: crate::search::Selection,
    scene: Option<Scene>,
    pub(super) layer: Option<super::drawing::Layer>,
    command: Option<edit::CommandHandler>,
    frame: Option<(Rect, f64, bool)>,
}

impl Drop for Mounted {
    fn drop(&mut self) {
        // SAFETY: Child windows are owned by our UI thread. The parent
        // destroys its children automatically during WM_DESTROY.
        unsafe {
            if IsWindow(self.hwnd) != 0 {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

pub(super) fn native(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\n', "\r\n")
}
fn source(value: &str) -> String {
    value.replace("\r\n", "\n")
}

fn label_alignment<A>(control: &Control<A>) -> u32 {
    match control {
        Control::Label { style: Some(s), .. } if s.centered => SS_CENTER,
        Control::Label { style: Some(s), .. } if s.trailing => SS_RIGHT,
        _ => 0,
    }
}

impl Mounted {
    pub fn new<A>(parent: HWND, control: &Control<A>) -> io::Result<Self> {
        let layer = match control {
            Control::Canvas {
                drawing: Some(layer),
                ..
            } => Some(super::drawing::Layer::new(&layer.drawing)?),
            _ => None,
        };
        let label_alignment = label_alignment(control);
        let (class, bits, sub) = match control {
            Control::Divider { .. } => (w!("STATIC"), 0, DIVIDER),
            Control::Canvas {
                drawing: Some(_), ..
            } => (w!("STATIC"), 0x100, DRAWING),
            Control::Canvas { .. } => (w!("STATIC"), 0, CANVAS),
            Control::Label { .. } => {
                let style = SS_NOPREFIX | label_alignment;
                (w!("STATIC"), i32::try_from(style).expect("label style"), 0)
            }
            Control::Button { range, .. } => (
                w!("BUTTON"),
                if control.hit_label().is_some() {
                    BS_OWNERDRAW
                } else {
                    BS_PUSHBUTTON
                },
                if control.is_scrollbar() {
                    SCROLLBAR
                } else if range.is_some() {
                    RANGE
                } else {
                    0
                },
            ),
            Control::Field { .. } => (w!("EDIT"), ES_AUTOHSCROLL, SEARCH),
            Control::List {
                check, transfer, ..
            } => (
                w!("LISTBOX"),
                LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_HASSTRINGS,
                if check.is_some() {
                    CHECKS
                } else if transfer.is_some() {
                    DRAGGABLE
                } else {
                    LIST
                },
            ),
            Control::Editor { .. } => (
                w!("EDIT"),
                ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL,
                EDITOR,
            ),
            Control::Document { .. } => (
                w!("RICHEDIT50W"),
                ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL,
                DOCUMENT,
            ),
        };
        let mut flags = WS_CHILD | WS_VISIBLE | u32::try_from(bits).expect("control style");
        if !matches!(
            control,
            Control::Divider { .. } | Control::Canvas { drawing: None, .. } | Control::Label { .. }
        ) {
            flags |= WS_TABSTOP;
        }
        if matches!(
            control,
            Control::List { .. } | Control::Editor { .. } | Control::Document { .. }
        ) {
            flags |= WS_VSCROLL;
        }
        // SAFETY: Parent and child belong to the same thread. All class
        // names are static and the Rich Edit library remains loaded.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class,
                null(),
                flags,
                0,
                0,
                1,
                1,
                parent,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mounted = Self {
            layer,
            label_alignment,
            hit_area: control.hit_label().is_some(),
            scrollbar: control.is_scrollbar(),
            range: matches!(sub, RANGE | SCROLLBAR),
            checkable: sub == CHECKS,
            draggable: sub == DRAGGABLE,
            wrap: matches!(control, Control::List { wrap: true, .. }),
            hwnd,
            role: control.role(),
            binding: control.button_binding().cloned(),
            id: match control {
                Control::Editor { document_id, .. } => Some(*document_id),
                _ => None,
            },
            rows: Rows::default(),
            text: None,
            horizontal_scroll: false,
            search: Default::default(),
            scene: None,
            command: None,
            frame: None,
            presentation: None,
        };
        // SAFETY: The subclass has static lifetime and its context is an integer.
        unsafe {
            if sub != 0 && SetWindowSubclass(hwnd, Some(subclass), 1, sub) == 0 {
                return Err(io::Error::other("could not subclass child"));
            }
            if matches!(control, Control::Editor { .. } | Control::Document { .. }) {
                SendMessageW(hwnd, EM_LIMITTEXT, 0x7ffffffe, 0);
            }
        }
        Ok(mounted)
    }
    pub fn editor_id(&self) -> Option<u64> {
        self.id
    }

    pub fn matches<A>(&self, control: &Control<A>) -> bool {
        if self.binding.as_ref() != control.button_binding() {
            return false;
        }
        self.role == control.role()
            && self.hit_area == control.hit_label().is_some()
            && self.scrollbar == control.is_scrollbar()
            && self.range == matches!(control, Control::Button { range: Some(_), .. })
            && match control {
                Control::Canvas { drawing, .. } => self.layer.is_some() == drawing.is_some(),
                Control::Label { .. } => label_alignment(control) == self.label_alignment,
                Control::List {
                    check,
                    transfer,
                    wrap,
                    ..
                } => {
                    check.is_some() == self.checkable
                        && (check.is_none() && transfer.is_some()) == self.draggable
                        && *wrap == self.wrap
                }
                Control::Editor { document_id, .. } => Some(*document_id) == self.id,
                _ => true,
            }
    }
    fn selected(&self) -> Option<u64> {
        // SAFETY: Called only for a live list box. LB_ERR does not convert to usize.
        let n = unsafe { SendMessageW(self.hwnd, LB_GETCURSEL, 0, 0) };
        self.rows
            .items()
            .get(usize::try_from(n).ok()?)
            .map(|row| row.id)
    }
    pub fn command(&self, code: u32) -> Option<Input> {
        match (self.role, code) {
            (Role::Field, EN_KILLFOCUS) => Some(Input::Blur),
            (Role::Button, BN_CLICKED) => Some(Input::Activate),
            (Role::Field | Role::Editor, EN_CHANGE) => Some(Input::Edit(source(&text(self.hwnd)))),
            (Role::List, LBN_DBLCLK) if unmodified() => self.selected().map(Input::DoubleClick),
            (Role::List, LBN_SELCHANGE) if NAVIGATING.get() == self.hwnd => {
                self.selected().map(Input::Select)
            }
            (Role::List, LBN_SELCHANGE) => self.selected().map(if shifted() {
                Input::ExtendOpen
            } else {
                Input::Open
            }),
            _ => None,
        }
    }
    pub fn editor_selection(&self) -> Option<(String, std::ops::Range<usize>)> {
        if self.role != Role::Editor || composing(self.hwnd) {
            return None;
        }
        let (mut start, mut end) = (0u32, 0u32);
        // SAFETY: Synchronous local edit selection outputs are writable.
        unsafe {
            SendMessageW(
                self.hwnd,
                EM_GETSEL,
                (&raw mut start) as usize,
                (&raw mut end) as isize,
            );
        }
        let raw = text(self.hwnd);
        let offset = |n| {
            source(&raw[..edit::from_utf16(&raw, usize::try_from(n).expect("native offset"))]).len()
        };
        Some((source(&raw), offset(start)..offset(end)))
    }

    pub fn keystroke(&self, code: u32) -> Option<Input> {
        let key = u16::try_from(code).ok()?;
        match (self.role, key) {
            (Role::Button | Role::Editor, VK_UP) if unmodified() => Some(Input::Up),
            (Role::Button | Role::Editor, VK_DOWN) if unmodified() => Some(Input::Down),
            (Role::Button, VK_LEFT) if unmodified() => Some(Input::Left),
            (Role::Button, VK_RIGHT) if unmodified() => Some(Input::Right),
            (Role::Button, VK_HOME) if unmodified() => Some(Input::Home),
            (Role::Button, VK_END) if unmodified() => Some(Input::End),
            (Role::List, VK_UP) if self.wrap && unmodified() => Some(Input::Up),
            (Role::List, VK_DOWN) if self.wrap && unmodified() => Some(Input::Down),
            (Role::List, VK_SPACE) if self.checkable && unmodified() => Some(Input::ToggleCheck),
            (Role::List, VK_F2) if unmodified() => Some(Input::EditRow),
            (Role::Field, VK_UP) => Some(Input::Up),
            (Role::Field, VK_DOWN) => Some(Input::Down),
            (
                Role::Field | Role::List | Role::Document | Role::Button | Role::Editor,
                VK_ESCAPE,
            ) if unmodified() => Some(Input::Cancel),
            (Role::Field | Role::List, VK_RETURN) => Some(if shifted() {
                Input::Extend
            } else {
                Input::Activate
            }),
            (Role::Editor, VK_RETURN | VK_TAB) => {
                let handler = self.command?;
                // SAFETY: This reads the modifier for the current key message.
                let shift = unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 };
                let command = match (key, shift) {
                    (VK_RETURN, true) => edit::Command::ShiftEnter,
                    (VK_RETURN, false) => edit::Command::Enter,
                    (_, true) => edit::Command::ShiftTab,
                    (_, false) => edit::Command::Tab,
                };
                let (old, range) = self.editor_selection()?;
                let Some((change, next)) = edit::resolve_command(handler, &old, range, command)
                else {
                    return (command == edit::Command::Enter).then_some(Input::Activate);
                };
                let select = |s: &str, r: std::ops::Range<usize>| {
                    let ix = |n| native(&s[..n]).encode_utf16().count();
                    // SAFETY: Command resolution verified these UTF-8 offsets.
                    unsafe {
                        SendMessageW(
                            self.hwnd,
                            EM_SETSEL,
                            ix(r.start),
                            isize::try_from(ix(r.end)).expect("selection end"),
                        );
                    }
                };
                select(&old, change.range);
                // SAFETY: The control copies this nul-terminated string during the call.
                unsafe {
                    SendMessageW(
                        self.hwnd,
                        EM_REPLACESEL,
                        1,
                        wide(&native(&change.text)).as_ptr() as isize,
                    );
                }
                select(&next, change.selection);
                Some(Input::Edit(source(&text(self.hwnd))))
            }
            _ => None,
        }
    }
    pub fn sync<A>(
        &mut self,
        node: &Node<A>,
        scale: f64,
        appearance: &mut Appearance,
    ) -> io::Result<()> {
        let hwnd = self.hwnd;
        let b = node.bounds;
        let heading = matches!(node.control, Control::Label { heading: true, .. });
        if self.frame == Some((b, scale, heading))
            && self.presentation == Some(node.presentation_revision)
            && matches!(
                node.control,
                Control::Label { rich: None, .. } | Control::Button { .. }
            )
        {
            return Ok(());
        }
        self.presentation = Some(node.presentation_revision);
        if self.frame != Some((b, scale, heading)) {
            let px = |v| style::pixels(v * scale);
            let font = appearance.font(heading, scale)?;
            // SAFETY: The host retains the font while its child is alive.
            unsafe {
                MoveWindow(hwnd, px(b.x), px(b.y), px(b.width), px(b.height), 1);
                SendMessageW(hwnd, WM_SETFONT, font as usize, 1);
            }
            self.frame = Some((b, scale, heading));
        }
        let set = |s: &str| {
            if text(hwnd) != s {
                let units = wide(s);
                // SAFETY: The child copies the terminated buffer synchronously.
                // The editor selection uses native UTF-16 offsets including CRLF.
                unsafe {
                    if SetWindowTextW(hwnd, units.as_ptr()) != 0 && self.role == Role::Editor {
                        SendMessageW(hwnd, EM_SETSEL, units.len() - 1, -1);
                        SendMessageW(hwnd, EM_SCROLLCARET, 0, 0);
                    }
                }
            }
        };
        match &node.control {
            Control::Divider { name, .. } => {
                set(name);
                // SAFETY: Invalidate our own child once its new frame and fills agree.
                unsafe {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            Control::Label { text, .. } => set(text),
            Control::Button {
                title,
                enabled,
                radio,
                ..
            } => {
                set(node.control.hit_label().unwrap_or(title));
                // SAFETY: This thread owns the mounted button. Only the tab stop bit changes.
                unsafe {
                    let flags = GetWindowLongW(hwnd, GWL_STYLE);
                    let tab = WS_TABSTOP.cast_signed();
                    let next = if matches!(radio, Some((_, false))) {
                        flags & !tab
                    } else {
                        flags | tab
                    };
                    if flags != next {
                        SetWindowLongW(hwnd, GWL_STYLE, next);
                    }
                    EnableWindow(hwnd, (*enabled).into());
                    if self.hit_area {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
            }
            Control::Field { value, name, .. } => {
                // SAFETY: The entry copies its placeholder during this call.
                unsafe {
                    SendMessageW(hwnd, EM_SETCUEBANNER, 1, wide(name).as_ptr() as isize);
                }
                set(value);
            }
            Control::Editor { value, command, .. } => {
                self.command = *command;
                set(&native(value));
            }
            Control::List { rows, .. } => {
                // SAFETY: Standard list boxes copy each row during LB_ADDSTRING.
                unsafe {
                    if !self.rows.same_snapshot(rows) {
                        SendMessageW(hwnd, WM_SETREDRAW, 0, 0);
                        SendMessageW(hwnd, LB_RESETCONTENT, 0, 0);
                        for item in rows.items() {
                            if SendMessageW(
                                hwnd,
                                LB_ADDSTRING,
                                0,
                                wide(&item.display_text(", ")).as_ptr() as isize,
                            ) < 0
                            {
                                return Err(io::Error::other("failed to populate list"));
                            }
                        }
                        self.rows = rows.clone();
                        SendMessageW(hwnd, WM_SETREDRAW, 1, 0);
                        InvalidateRect(hwnd, null(), 1);
                    }
                    if self.selected() != node.selected {
                        if let Some(i) = node.selected.and_then(|id| rows.position(id)) {
                            let top = node
                                .preserve_scroll
                                .then(|| SendMessageW(hwnd, LB_GETTOPINDEX, 0, 0));
                            SendMessageW(hwnd, LB_SETCURSEL, i, 0);
                            if let Some(top) = top.and_then(|n| usize::try_from(n).ok()) {
                                SendMessageW(hwnd, LB_SETTOPINDEX, top, 0);
                            }
                        } else {
                            SendMessageW(hwnd, LB_SETCURSEL, usize::MAX, 0);
                        }
                    }
                }
            }
            Control::Document { text, style, .. } => {
                let horizontal = style.as_ref().is_some_and(|s| s.horizontal_scroll);
                if horizontal != self.horizontal_scroll {
                    self.horizontal_scroll = horizontal;
                    const EM_SETTARGETDEVICE: u32 = WM_USER + 72;
                    const EM_SHOWSCROLLBAR: u32 = WM_USER + 96;
                    // SAFETY: This is our Rich Edit control. A null target
                    // uses the display, with width 0 wrapping to the window
                    // and width 1 disabling wrapping. No pointers are passed.
                    unsafe {
                        SendMessageW(hwnd, EM_SETTARGETDEVICE, 0, isize::from(horizontal));
                        SendMessageW(hwnd, EM_SHOWSCROLLBAR, 0, isize::from(horizontal));
                    }
                }
                super::gutter::sync(hwnd, appearance, text.line_numbers())?;
                let replaced = self
                    .text
                    .as_ref()
                    .is_none_or(|old| text.appended_since(old) != Some(text.byte_len()));
                style::document(hwnd, appearance, &mut self.text, text);
                // SAFETY: Only access our native Rich Edit with synchronous
                // messages. The selection pointers remain live until return.
                unsafe {
                    let target = self.search.update(text, style.as_deref(), replaced, || {
                        let (mut start, mut end) = (0u32, 0u32);
                        SendMessageW(
                            hwnd,
                            EM_GETSEL,
                            (&raw mut start) as usize,
                            (&raw mut end) as isize,
                        );
                        usize::try_from(start).expect("start")..usize::try_from(end).expect("end")
                    });
                    if let Some(range) = target {
                        SendMessageW(
                            hwnd,
                            EM_SETSEL,
                            range.start,
                            isize::try_from(range.end).expect("match end"),
                        );
                        SendMessageW(hwnd, EM_SCROLLCARET, 0, 0);
                        if horizontal {
                            reveal_horizontal(hwnd, range);
                        }
                    }
                }
            }
            Control::Canvas {
                drawing: Some(layer),
                name,
                ..
            } => {
                set(name);
                if self
                    .layer
                    .as_mut()
                    .is_some_and(|view| view.sync(&layer.drawing))
                {
                    // SAFETY: The retained drawing changed on this live child.
                    unsafe {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
            }
            Control::Canvas { scene, .. } => {
                if self.scene.as_ref().is_none_or(|s| !s.same_snapshot(scene)) {
                    self.scene = Some(scene.clone());
                    // SAFETY: Queue WM_PAINT for the full canvas.
                    unsafe {
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
            }
        }
        Ok(())
    }
}

impl<M: crate::App> super::Host<M> {
    pub(super) fn sync_preview(&mut self) {
        use windows_sys::Win32::{
            Graphics::Gdi::*,
            System::SystemServices::{SS_CENTERIMAGE, SS_ENDELLIPSIS},
        };
        // SAFETY: The preview is a non-activating child of this UI thread's
        // window. The parent owns its lifetime. Restore the borrowed DC font.
        unsafe {
            let Some(preview) = self.session.row_preview() else {
                if let Some((hwnd, _)) = self.preview.take() {
                    DestroyWindow(hwnd);
                }
                return;
            };
            let dpi = style::scale(self.window);
            if self.preview.is_none() {
                let text = wide(&preview.item.title());
                let hwnd = CreateWindowExW(
                    WS_EX_NOACTIVATE,
                    w!("STATIC"),
                    text.as_ptr(),
                    WS_CHILD
                        | WS_BORDER
                        | SS_CENTER
                        | SS_CENTERIMAGE
                        | SS_NOPREFIX
                        | SS_ENDELLIPSIS,
                    0,
                    0,
                    1,
                    1,
                    self.window,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                );
                if hwnd.is_null() {
                    return;
                }
                let mut size = SIZE::default();
                let dc = GetDC(hwnd);
                if !dc.is_null() {
                    let previous = self.style.font(false, dpi).ok().map(|font| {
                        SendMessageW(hwnd, WM_SETFONT, font as usize, 0);
                        SelectObject(dc, font)
                    });
                    GetTextExtentPoint32W(
                        dc,
                        text.as_ptr(),
                        i32::try_from(text.len() - 1).unwrap_or(i32::MAX),
                        &raw mut size,
                    );
                    if let Some(old) = previous {
                        SelectObject(dc, old);
                    }
                    ReleaseDC(hwnd, dc);
                }
                self.preview = Some((hwnd, f64::from(size.cx) / dpi));
            }
            if let Some((hwnd, width)) = self.preview {
                let b = preview.bounds(width);
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    style::pixels(b.x * dpi),
                    style::pixels(b.y * dpi),
                    style::pixels(b.width * dpi),
                    style::pixels(b.height * dpi),
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }
}
