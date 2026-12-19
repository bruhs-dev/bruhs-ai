use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::EM_EMPTYUNDOBUFFER,
        WindowsAndMessaging::{GetWindowTextLengthW, GetWindowTextW, SendMessageW, SetWindowTextW},
    },
};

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
