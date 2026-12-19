use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::InvalidateRect,
    UI::{
        Controls::{EM_EMPTYUNDOBUFFER, EM_SETPASSWORDCHAR},
        WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW, SendMessageW, SetWindowTextW},
    },
};

const MASK: usize = 0x25CF;

pub(super) fn read(hwnd: HWND) -> crate::SecretText {
    // SAFETY: Read our own live child into a buffer sized in UTF-16 units.
    unsafe {
        let size = GetWindowTextLengthW(hwnd).saturating_add(1);
        let mut buf = vec![0u16; usize::try_from(size).unwrap_or(1)];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), size);
        let used = usize::try_from(n).unwrap_or(0).min(buf.len());
        let value = String::from_utf16_lossy(&buf[..used]);
        for unit in &mut buf {
            std::ptr::write_volatile(unit, 0);
        }
        crate::SecretText::new(value)
    }
}

pub(super) fn clear(hwnd: HWND) {
    let empty = [0u16];
    // SAFETY: The child copies the terminated buffer synchronously.
    unsafe {
        SetWindowTextW(hwnd, empty.as_ptr());
        SendMessageW(hwnd, EM_EMPTYUNDOBUFFER, 0, 0);
    }
}

pub(super) fn reveal(hwnd: HWND, shown: bool) {
    // SAFETY: Our own live edit control takes a password character and
    // repaints itself; no buffer crosses the call.
    unsafe {
        SendMessageW(hwnd, EM_SETPASSWORDCHAR, if shown { 0 } else { MASK }, 0);
        InvalidateRect(hwnd, std::ptr::null(), 1);
    }
}
