use crate::{Alert, Delivery};
use std::cell::RefCell;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::Diagnostics::Debug::MessageBeep,
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub(super) const MESSAGE: u32 = WM_APP + 3;
const ICON: u32 = 1;

thread_local! {
    static TARGET: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn copy(into: &mut [u16], text: &str) {
    let room = into.len().saturating_sub(1);
    for (slot, unit) in into.iter_mut().zip(text.encode_utf16().take(room)) {
        *slot = unit;
    }
}

fn icon(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).expect("icon data size"),
        hWnd: window,
        uID: ICON,
        ..Default::default()
    }
}

fn beep(alert: &Alert) -> Delivery {
    // SAFETY: MessageBeep takes a sound type and no pointers.
    if alert.sound && unsafe { MessageBeep(MB_OK) } != 0 {
        Delivery::Sound
    } else {
        Delivery::Unsupported
    }
}

pub(super) fn post(window: HWND, title: &str, alert: &Alert) -> Delivery {
    if !alert.banner {
        return beep(alert);
    }
    let mut data = icon(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_INFO;
    data.uCallbackMessage = MESSAGE;
    // SAFETY: A null module loads the stock application icon.
    data.hIcon = unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) };
    copy(&mut data.szTip, title);
    copy(&mut data.szInfoTitle, &alert.title);
    let body = if alert.body.is_empty() {
        &alert.title
    } else {
        &alert.body
    };
    copy(&mut data.szInfo, body);
    data.dwInfoFlags = if alert.sound {
        NIIF_INFO
    } else {
        NIIF_INFO | NIIF_NOSOUND
    };
    // SAFETY: The icon data is fully initialized and outlives both calls.
    let shown = unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &data) != 0 || Shell_NotifyIconW(NIM_ADD, &data) != 0
    };
    if !shown {
        return beep(alert);
    }
    TARGET.replace(alert.target.clone());
    Delivery::Banner
}

pub(super) fn remove(window: HWND) {
    let data = icon(window);
    // SAFETY: Deleting an icon that was never added fails harmlessly.
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

pub(super) fn clicked(window: HWND, event: LPARAM) -> Option<String> {
    let code = u32::try_from(event & 0xffff).ok()?;
    if !matches!(
        code,
        NIN_BALLOONUSERCLICK | NIN_BALLOONTIMEOUT | NIN_BALLOONHIDE
    ) {
        return None;
    }
    remove(window);
    let target = TARGET.take();
    (code == NIN_BALLOONUSERCLICK).then_some(target).flatten()
}
