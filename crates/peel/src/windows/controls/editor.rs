use super::*;
use windows_sys::Win32::Graphics::Gdi::{
    GetDC, GetTextExtentPoint32W, ReleaseDC, SelectObject, HFONT,
};

fn hit(hwnd: HWND, location: LPARAM, raw: &str) -> Option<usize> {
    let point = coordinates(location);
    // SAFETY: This is a live multiline EDIT on the current UI thread. It returns packed coordinates, unlike Rich Edit.
    unsafe {
        let near = SendMessageW(hwnd, EM_CHARFROMPOS, 0, location);
        if near == -1 {
            return None;
        }
        let line = usize::try_from((near >> 16) & 0xffff).ok()?;
        let first = usize::try_from(SendMessageW(hwnd, EM_LINEINDEX, line, 0)).ok()?;
        let at = first + (usize::try_from(near & 0xffff).ok()?.wrapping_sub(first) & 0xffff);
        for index in [at, at.saturating_sub(1)] {
            let pos = SendMessageW(hwnd, EM_POSFROMCHAR, index, 0);
            if pos == -1 {
                continue;
            }
            let start = coordinates(pos);
            if point.x < start.x || point.y < start.y {
                continue;
            }
            let byte = edit::from_utf16(raw, index);
            let ch = raw.get(byte..)?.chars().next()?;
            if ch.is_control() {
                continue;
            }
            let mut units = [0; 2];
            let glyph = ch.encode_utf16(&mut units);
            let dc = GetDC(hwnd);
            if dc.is_null() {
                return None;
            }
            let font = SendMessageW(hwnd, WM_GETFONT, 0, 0) as HFONT;
            let old = (!font.is_null()).then(|| SelectObject(dc, font));
            let mut size = SIZE::default();
            GetTextExtentPoint32W(
                dc,
                glyph.as_ptr(),
                i32::try_from(glyph.len()).expect("UTF-16 scalar"),
                &raw mut size,
            );
            if let Some(old) = old {
                SelectObject(dc, old);
            }
            ReleaseDC(hwnd, dc);
            if point.y >= start.y + size.cy {
                continue;
            }
            let next = SendMessageW(hwnd, EM_POSFROMCHAR, index + glyph.len(), 0);
            let right = if next != -1 && coordinates(next).y == start.y {
                coordinates(next).x
            } else {
                start.x + size.cx
            };
            if point.x < right {
                return Some(source(&raw[..byte]).len());
            }
        }
        None
    }
}

impl Mounted {
    pub(in crate::windows) fn editor_click(&self, location: LPARAM) -> Option<Input> {
        let handler = self.command?;
        let (old, range) = self.editor_selection()?;
        let at = hit(self.hwnd, location, &native(&old))?;
        self.apply_edit(handler, old, range, edit::Command::Click(at))
    }

    pub(super) fn apply_edit(
        &self,
        handler: edit::CommandHandler,
        old: String,
        range: std::ops::Range<usize>,
        command: edit::Command,
    ) -> Option<Input> {
        let Some((change, next)) = edit::resolve_command(handler, &old, range, command) else {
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
}
