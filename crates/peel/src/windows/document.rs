use super::*;
use crate::{DocumentKey, TextSnapshot};

#[derive(Default)]
pub(super) struct Decoder {
    high: Option<(TextSnapshot, u16)>,
}

impl Decoder {
    pub fn decode(&mut self, msg: &MSG, snapshot: &TextSnapshot) -> Option<DocumentKey> {
        let code = u16::try_from(msg.wParam).ok()?;
        if msg.message == WM_CHAR {
            if (0xd800..=0xdbff).contains(&code) {
                self.high = Some((snapshot.clone(), code));
                return None;
            }
            let first = self
                .high
                .take()
                .filter(|(old, _)| old.same_document(snapshot) && (0xdc00..=0xdfff).contains(&code))
                .map(|(_, unit)| unit);
            let ch = char::decode_utf16(first.into_iter().chain([code]))
                .next()?
                .ok()?;
            return (!ch.is_control()).then(|| DocumentKey::Text(ch.to_string()));
        }
        // SAFETY: Query only this UI thread's key state. Let the OS translate
        // AltGr combinations and leave system shortcuts to the window.
        let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(i32::from(key)) < 0 };
        if down(VK_RMENU) || down(VK_LWIN) || down(VK_RWIN) {
            return None;
        }
        let shift = down(VK_SHIFT);
        let control = down(VK_CONTROL);
        let alt = down(VK_MENU);
        let mut scratch = [0; 4];
        let name = match code {
            VK_F4 if alt => return None,
            VK_SPACE if control => "space",
            VK_V if control && shift && !alt => return paste(msg.hwnd).map(DocumentKey::Paste),
            VK_C if control && shift && !alt => return None,
            code if named_key(code).is_some() => named_key(code)?.name(&mut scratch)?,
            _ if control || alt => {
                // SAFETY: This layout query does not consume a dead key.
                let ch =
                    char::from_u32(unsafe { MapVirtualKeyW(u32::from(code), MAPVK_VK_TO_CHAR) })?;
                if ch.is_control() {
                    return None;
                }
                return Some(DocumentKey::Key {
                    name: ch.to_ascii_lowercase().to_string(),
                    shift,
                    control,
                    alt,
                });
            }
            _ => return None,
        };
        Some(DocumentKey::Key {
            name: name.into(),
            shift,
            control,
            alt,
        })
    }
}

pub(super) fn paste(window: HWND) -> Option<String> {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT};
    // SAFETY: Read only on an explicit paste into a focused document. Bound
    // the UTF-16 read by the allocation, and copy before unlocking it.
    unsafe {
        if OpenClipboard(window) == 0 {
            return None;
        }
        let handle = GetClipboardData(u32::from(CF_UNICODETEXT));
        let text = if !handle.is_null() {
            let len = GlobalSize(handle) / 2;
            let p = GlobalLock(handle).cast::<u16>();
            if !p.is_null() {
                let data = std::slice::from_raw_parts(p, len);
                let text = data
                    .iter()
                    .position(|&u| u == 0)
                    .map(|end| String::from_utf16_lossy(&data[..end]));
                GlobalUnlock(handle);
                text
            } else {
                None
            }
        } else {
            None
        };
        CloseClipboard();
        text
    }
}
