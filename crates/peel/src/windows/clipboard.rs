use super::wide;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};

pub(super) fn copy_text(window: HWND, value: &str) -> bool {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT};
    let units = wide(&value.replace("\r\n", "\n").replace('\n', "\r\n"));
    // SAFETY: Allocate enough movable storage for the UTF-16 text including
    // its terminator. Only an unlocked handle may pass to SetClipboardData.
    // After success the system owns it. All failure paths free our handle.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(units.as_slice()));
        if memory.is_null() {
            return false;
        }
        let data = GlobalLock(memory).cast::<u16>();
        if data.is_null() {
            GlobalFree(memory);
            return false;
        }
        data.copy_from_nonoverlapping(units.as_ptr(), units.len());
        GlobalUnlock(memory);
        if OpenClipboard(window) == 0 {
            GlobalFree(memory);
            return false;
        }
        let copied =
            EmptyClipboard() != 0 && !SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null();
        CloseClipboard();
        if !copied {
            GlobalFree(memory);
        }
        copied
    }
}
