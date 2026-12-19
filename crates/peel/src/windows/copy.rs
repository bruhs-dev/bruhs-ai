use super::*;
use crate::{HoverReveal, TextSnapshot};
use windows_sys::Win32::UI::Controls::EM_GETSEL;

pub(super) fn is_copy(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    // SAFETY: Query only this UI thread's key state for the key being handled.
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key)) < 0 };
    down(VK_CONTROL)
        && !down(VK_MENU)
        && !down(VK_SHIFT)
        && u16::try_from(msg.wParam).is_ok_and(|code| matches!(code, VK_C | VK_INSERT))
}

pub(super) fn without_reveals(
    hwnd: HWND,
    text: &TextSnapshot,
    reveals: &[HoverReveal],
) -> Option<String> {
    if reveals.is_empty() {
        return None;
    }
    let (mut anchor, mut head) = (0u32, 0u32);
    // SAFETY: The message targets our Rich Edit document and writes both
    // offsets into locals that outlive the synchronous call.
    unsafe {
        SendMessageW(
            hwnd,
            EM_GETSEL,
            (&raw mut anchor) as usize,
            (&raw mut head) as isize,
        );
    }
    let start = usize::try_from(anchor.min(head)).ok()?;
    let end = usize::try_from(anchor.max(head)).ok()?;
    crate::copied_without_reveals(&text.text(), start..end, reveals)
}
