use std::{os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    UI::Shell::{DragQueryFileW, DragQueryPoint, HDROP},
};

fn paths(drop: HDROP) -> Vec<PathBuf> {
    // SAFETY: The shell owns this drop handle for the duration of the call.
    // Each name is read into a buffer sized from the reported length.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0);
        (0..count)
            .filter_map(|index| {
                let len = DragQueryFileW(drop, index, std::ptr::null_mut(), 0);
                let mut name = vec![0u16; usize::try_from(len).ok()? + 1];
                let read = DragQueryFileW(drop, index, name.as_mut_ptr(), len + 1);
                name.truncate(usize::try_from(read).ok()?);
                (read != 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&name)))
            })
            .collect()
    }
}

pub(super) fn dropped(window: HWND, drop: HDROP) -> (f64, f64, Vec<PathBuf>) {
    let mut point = POINT::default();
    // SAFETY: The handle came with WM_DROPFILES and is released after reading.
    unsafe {
        DragQueryPoint(drop, &mut point);
    }
    let files = paths(drop);
    // SAFETY: Release the shell's drop handle exactly once.
    unsafe { windows_sys::Win32::UI::Shell::DragFinish(drop) };
    let scale = super::style::scale(window);
    (
        f64::from(point.x) / scale,
        f64::from(point.y) / scale,
        files,
    )
}

pub(super) fn pasted(window: HWND) -> crate::Transfer {
    use windows_sys::Win32::System::{DataExchange::*, Ole::CF_HDROP};
    // SAFETY: Read only on an explicit paste. The clipboard owns the drop
    // handle, which is read before the clipboard closes.
    unsafe {
        if OpenClipboard(window) == 0 {
            return crate::Transfer::default();
        }
        let handle = GetClipboardData(u32::from(CF_HDROP));
        let files = if handle.is_null() {
            Vec::new()
        } else {
            paths(handle)
        };
        CloseClipboard();
        crate::Transfer { files, image: None }
    }
}
