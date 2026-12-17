use super::{style, wide};
use crate::LineNumbers;
use std::{cell::RefCell, collections::HashMap, io, rc::Rc};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{Controls::*, WindowsAndMessaging::*},
};

#[derive(Clone)]
struct Gutter {
    index: Rc<LineNumbers>,
    column: i32,
    font: HFONT,
}

thread_local! {
    static GUTTERS:RefCell<HashMap<HWND,Gutter>>=RefCell::default();
}

pub(super) fn remove(hwnd: HWND) {
    GUTTERS.with_borrow_mut(|map| map.remove(&hwnd));
}

pub(super) fn sync(
    hwnd: HWND,
    appearance: &mut style::Appearance,
    index: Option<&Rc<LineNumbers>>,
) -> io::Result<()> {
    let old = GUTTERS.with_borrow(|map| map.get(&hwnd).cloned());
    if let Some(index) = index {
        let scale = style::scale(hwnd);
        let column = style::pixels(f64::from(index.column_width) * scale).min(32767);
        let font = appearance.styled_font(index.style, scale)?;
        if old
            .as_ref()
            .is_some_and(|g| Rc::ptr_eq(index, &g.index) && column == g.column && font == g.font)
        {
            return Ok(());
        }
        GUTTERS.with_borrow_mut(|map| {
            map.insert(
                hwnd,
                Gutter {
                    index: index.clone(),
                    column,
                    font,
                },
            )
        });
        resize(hwnd);
    } else if old.is_some() {
        remove(hwnd);
        // SAFETY: A null rectangle resets the control to its default insets.
        unsafe {
            SendMessageW(hwnd, EM_SETRECT, 0, 0);
        }
    }
    Ok(())
}

pub(super) fn resize(hwnd: HWND) {
    let Some(column) = GUTTERS.with_borrow(|map| map.get(&hwnd).map(|g| g.column)) else {
        return;
    };
    let mut rect = RECT::default();
    // SAFETY: Set the formatting rectangle on the UI thread. Unlike edit
    // margins, this also works on the Wine implementation of Rich Edit.
    unsafe {
        GetClientRect(hwnd, &raw mut rect);
        if rect.right > 0 && rect.bottom > 0 {
            rect.left = (2 * column).min(rect.right - 1);
            SendMessageW(hwnd, EM_SETRECT, 0, (&raw const rect) as isize);
            InvalidateRect(hwnd, std::ptr::null(), 1);
        }
    }
}

pub(super) fn paint(hwnd: HWND, target: Option<HDC>) {
    let Some(g) = GUTTERS.with_borrow(|map| map.get(&hwnd).cloned()) else {
        return;
    };
    // SAFETY: WM_PAINT runs on the owning thread. No map borrow spans
    // dispatch. The host retains the font until all controls are destroyed.
    unsafe {
        let mut client = RECT::default();
        GetClientRect(hwnd, &raw mut client);
        let first = SendMessageW(hwnd, EM_GETFIRSTVISIBLELINE, 0, 0);
        let at = SendMessageW(
            hwnd,
            EM_LINEINDEX,
            usize::try_from(first).unwrap_or_default(),
            0,
        );
        let start = g
            .index
            .lines
            .partition_point(|line| line.utf16 < usize::try_from(at).unwrap_or_default());
        let dc = target.unwrap_or_else(|| GetDC(hwnd));
        if dc.is_null() {
            return;
        }
        let saved = SaveDC(dc);
        if saved != 0 {
            SelectObject(dc, g.font);
            SetBkMode(dc, i32::try_from(TRANSPARENT).expect("background mode"));
            if let Some(ink) = g.index.style.foreground {
                SetTextColor(dc, style::rgb(ink));
            }
            for line in &g.index.lines[start..] {
                let pos = SendMessageW(hwnd, EM_POSFROMCHAR, line.utf16, 0).to_le_bytes();
                let y = i32::from(i16::from_le_bytes([pos[2], pos[3]]));
                if y >= client.bottom {
                    break;
                }
                let mut right = -4;
                for value in line.columns {
                    right += g.column;
                    let Some(n) = value else { continue };
                    let mut rect = RECT {
                        left: (right - g.column).max(0),
                        right,
                        top: y,
                        bottom: client.bottom,
                    };
                    DrawTextW(
                        dc,
                        wide(&n.to_string()).as_ptr(),
                        -1,
                        &raw mut rect,
                        DT_RIGHT | DT_SINGLELINE | DT_NOPREFIX,
                    );
                }
            }
            RestoreDC(dc, saved);
        }
        if target.is_none() {
            ReleaseDC(hwnd, dc);
        }
    }
}
