use super::*;
use crate::windows::{copy, Platform, HANDLER};
use std::{cell::RefCell, rc::Rc};
use windows_sys::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};

unsafe extern "system" fn native_copy(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_COPY {
        return 1;
    }
    // SAFETY: Forward the original parameters from our live test control.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

#[test]
fn document_wm_copy_filters_actions_and_preserves_native_selection() {
    let mut text = crate::TextBuffer::default();
    text.push("Answer\nCopy");
    let reveals = [crate::HoverReveal {
        hover: 0..11,
        shown: 7..11,
    }];
    let copied = Rc::new(RefCell::new(None));
    let output = copied.clone();
    // SAFETY: The test thread owns the message-only control. Both subclasses
    // have static lifetimes and the system DLL stays loaded through destruction.
    unsafe {
        let platform = Platform {
            previous: null_mut(),
            rich: LoadLibraryExW(w!("msftedit.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32),
        };
        assert!(!platform.rich.is_null());
        let hwnd = CreateWindowExW(
            0,
            w!("RICHEDIT50W"),
            null(),
            WS_CHILD | u32::try_from(ES_MULTILINE | ES_READONLY).unwrap(),
            0,
            0,
            100,
            100,
            HWND_MESSAGE,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!hwnd.is_null());
        if SetWindowTextW(hwnd, w!("Answer\rCopy")) == 0
            || SetWindowSubclass(hwnd, Some(native_copy), 1, 0) == 0
            || SetWindowSubclass(hwnd, Some(subclass), 1, DOCUMENT) == 0
        {
            DestroyWindow(hwnd);
            panic!("could not prepare Rich Edit document");
        }
        let previous = HANDLER.replace(Some(Rc::new(move |event| {
            let Event::Copy(target) = event else {
                return None;
            };
            let value = copy::without_reveals(target, &text.snapshot(), &reveals)?;
            output.replace(Some(value));
            Some(0)
        })));
        SendMessageW(hwnd, EM_SETSEL, 2, 11);
        let filtered = SendMessageW(hwnd, WM_COPY, 0, 0);
        let selection = SendMessageW(hwnd, EM_GETSEL, 0, 0);
        SendMessageW(hwnd, EM_SETSEL, 0, 6);
        let native = SendMessageW(hwnd, WM_COPY, 0, 0);
        HANDLER.replace(previous);
        DestroyWindow(hwnd);
        assert_eq!(filtered, 0);
        assert_eq!(copied.borrow().as_deref(), Some("swer"));
        assert_eq!(selection, 2 | (11 << 16));
        assert_eq!(native, 1);
    }
}
