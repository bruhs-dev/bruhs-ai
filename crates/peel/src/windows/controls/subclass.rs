use super::super::{gutter, pictures};
use super::*;

#[cfg(test)]
mod tests;

pub(super) unsafe extern "system" fn subclass(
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
                    if let (WM_LBUTTONDBLCLK, Input::Open(row)) = (msg, &hit.1) {
                        if unmodified()
                            && send(Event::RowInput(hit.0, Input::DoubleClick(*row))).is_some()
                        {
                            return 0;
                        }
                    }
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
                let spot = row_spot(hwnd, l);
                send(Event::Row(crate::RowPointer::MoveOver(x, y, spot)));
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
                    let spot = row_spot(hwnd, l);
                    ReleaseCapture();
                    if matches!(press.1, Input::Open(_))
                        && send(Event::Row(crate::RowPointer::ReleaseOver(x, y, spot))).is_some()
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
            (DOCUMENT, WM_COPY) if send(Event::Copy(hwnd)).is_some() => return 0,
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
            (DOCUMENT, WM_NCDESTROY) => {
                gutter::remove(hwnd);
                pictures::remove(hwnd);
            }
            (DOCUMENT, WM_SIZE) => {
                let result = DefSubclassProc(hwnd, msg, w, l);
                gutter::resize(hwnd);
                pictures::resize(hwnd);
                return result;
            }
            (DOCUMENT, WM_PAINT | WM_PRINTCLIENT) => {
                let result = DefSubclassProc(hwnd, msg, w, l);
                let target = (msg == WM_PRINTCLIENT).then_some(w as _);
                gutter::paint(hwnd, target);
                pictures::paint(hwnd, target);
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
            (EDITOR, WM_LBUTTONDOWN) if unmodified() => {
                if send(Event::EditorClick(hwnd, l)).is_some() {
                    SetFocus(hwnd);
                    return 0;
                }
            }
            (EDITOR, WM_PASTE) => {
                if send(Event::Paste(hwnd)).is_some() {
                    return 0;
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

fn row_spot(hwnd: HWND, location: LPARAM) -> Option<crate::RowSpot> {
    let mut point = coordinates(location);
    let hit = list_hit(hwnd, &mut point, false).or_else(|| {
        // SAFETY: Query only the live LISTBOX during this mouse message.
        unsafe {
            let count = SendMessageW(hwnd, LB_GETCOUNT, 0, 0);
            let last = usize::try_from(count.checked_sub(1)?).ok()?;
            let mut rect = RECT::default();
            let found = SendMessageW(hwnd, LB_GETITEMRECT, last, (&raw mut rect) as isize) >= 0;
            (found && point.y >= rect.bottom).then_some((last, rect))
        }
    })?;
    let (index, rect) = hit;
    let mut result = None;
    send(Event::ListRow(hwnd, index, false, &mut result));
    let (_, row) = result?;
    Some(crate::RowSpot {
        id: row.id,
        after: point.y >= rect.top + (rect.bottom - rect.top) / 2,
    })
}
