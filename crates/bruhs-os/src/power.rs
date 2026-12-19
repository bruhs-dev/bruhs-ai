//! Whether the machine runs on battery, for work that should slow down then.

#[cfg(any(target_os = "linux", test))]
use std::path::Path;

/// `Some(true)` on battery, `Some(false)` on mains power, `None` when the OS
/// does not say (no power source, a desktop without one, or an unsupported OS).
pub fn on_battery() -> Option<bool> {
    sys::on_battery()
}

/// Reads `<root>/*/{type,online}` (`/sys/class/power_supply`): any online
/// supply that is not a `Battery` (`Mains`, `USB`, `USB_C`, `USB_PD`, ...)
/// means AC, otherwise any `Battery` means battery.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn linux_on_battery(root: &Path) -> Option<bool> {
    let mut has_battery = false;
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let dir = entry.path();
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
        match read("type").as_deref().map(str::trim) {
            Some("Battery") => has_battery = true,
            Some(_) if read("online").as_deref().map(str::trim) == Some("1") => {
                return Some(false);
            }
            _ => {}
        }
    }
    has_battery.then_some(true)
}

#[cfg(target_os = "linux")]
mod sys {
    pub fn on_battery() -> Option<bool> {
        super::linux_on_battery(std::path::Path::new("/sys/class/power_supply"))
    }
}

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::{c_char, c_void};

    type CFTypeRef = *const c_void;
    type CFIndex = isize;
    const UTF8: u32 = 0x0800_0100;
    const EQUAL: CFIndex = 0;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringCreateWithCString(
            allocator: CFTypeRef,
            c_str: *const c_char,
            encoding: u32,
        ) -> CFTypeRef;
        fn CFStringCompare(a: CFTypeRef, b: CFTypeRef, options: usize) -> CFIndex;
        fn CFRelease(object: CFTypeRef);
    }

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
        fn IOPSGetProvidingPowerSourceType(info: CFTypeRef) -> CFTypeRef;
    }

    pub fn on_battery() -> Option<bool> {
        // SAFETY: every pointer passed below is either non-null (checked) or
        // owned here and released exactly once.
        unsafe {
            let info = IOPSCopyPowerSourcesInfo();
            if info.is_null() {
                return None;
            }
            // Get rule: the source type is owned by `info`, so it is not released.
            let source = IOPSGetProvidingPowerSourceType(info);
            let result = if source.is_null() {
                None
            } else {
                // kIOPSBatteryPowerValue
                let battery =
                    CFStringCreateWithCString(std::ptr::null(), c"Battery Power".as_ptr(), UTF8);
                if battery.is_null() {
                    None
                } else {
                    let same = CFStringCompare(source, battery, 0) == EQUAL;
                    CFRelease(battery);
                    Some(same)
                }
            };
            CFRelease(info);
            result
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod sys {
    pub fn on_battery() -> Option<bool> {
        None
    }
}

#[cfg(test)]
mod tests;
