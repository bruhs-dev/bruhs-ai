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
    use windows_sys::Win32::System::{
        DataExchange::*,
        Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT},
    };
    // SAFETY: Read only on an explicit paste. The clipboard owns the drop
    // handle and image memory, which are read before the clipboard closes.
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
        let image =
            if files.is_empty() && IsClipboardFormatAvailable(u32::from(CF_UNICODETEXT)) == 0 {
                let png = RegisterClipboardFormatW(windows_sys::core::w!("PNG"));
                global_bytes(GetClipboardData(png))
                    .filter(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
                    .or_else(|| {
                        global_bytes(GetClipboardData(u32::from(CF_DIB)))
                            .and_then(|dib| crate::dib::png(&dib))
                    })
                    .map(|bytes| crate::PastedImage {
                        bytes,
                        format: crate::ImageFormat::Png,
                    })
            } else {
                None
            };
        CloseClipboard();
        crate::Transfer { files, image }
    }
}

fn global_bytes(handle: windows_sys::Win32::Foundation::HANDLE) -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    if handle.is_null() {
        return None;
    }
    // SAFETY: The open clipboard owns this global memory. The read is bounded
    // by its size and copied before unlocking it, and every successful lock
    // is unlocked.
    unsafe {
        let len = GlobalSize(handle);
        let data = GlobalLock(handle).cast::<u8>();
        if data.is_null() {
            return None;
        }
        let bytes = (len > 0).then(|| std::slice::from_raw_parts(data, len).to_vec());
        GlobalUnlock(handle);
        bytes
    }
}
