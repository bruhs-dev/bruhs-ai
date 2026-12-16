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
mod tests {
    use super::*;
    use crate::temp::tempdir;
    use std::fs;

    fn supply(root: &Path, name: &str, kind: &str, online: Option<&str>) {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("type"), format!("{kind}\n")).unwrap();
        if let Some(online) = online {
            fs::write(dir.join("online"), format!("{online}\n")).unwrap();
        }
    }

    #[test]
    fn linux_mains_online_is_ac() {
        let root = tempdir().unwrap();
        supply(root.path(), "BAT0", "Battery", None);
        supply(root.path(), "AC", "Mains", Some("1"));
        assert_eq!(linux_on_battery(root.path()), Some(false));
    }

    #[test]
    fn linux_battery_without_mains_is_battery() {
        let root = tempdir().unwrap();
        supply(root.path(), "BAT0", "Battery", None);
        supply(root.path(), "AC", "Mains", Some("0"));
        assert_eq!(linux_on_battery(root.path()), Some(true));
    }

    #[test]
    fn linux_usb_charger_online_is_ac() {
        for kind in ["USB", "USB_C", "USB_PD"] {
            let root = tempdir().unwrap();
            supply(root.path(), "BAT0", "Battery", None);
            supply(root.path(), "ucsi-source-psy-USBC000:001", kind, Some("1"));
            assert_eq!(linux_on_battery(root.path()), Some(false), "{kind}");
        }
    }

    #[test]
    fn linux_unknown_supply_type_counts_only_when_online() {
        let root = tempdir().unwrap();
        supply(root.path(), "BAT0", "Battery", None);
        supply(root.path(), "dock", "Wireless", Some("0"));
        assert_eq!(linux_on_battery(root.path()), Some(true));
        supply(root.path(), "dock", "Wireless", Some("1"));
        assert_eq!(linux_on_battery(root.path()), Some(false));
    }

    #[test]
    fn linux_offline_mains_without_battery_is_unknown() {
        let root = tempdir().unwrap();
        supply(root.path(), "AC", "Mains", Some("0"));
        assert_eq!(linux_on_battery(root.path()), None);
    }

    #[test]
    fn linux_no_supplies_is_unknown() {
        let root = tempdir().unwrap();
        assert_eq!(linux_on_battery(root.path()), None);
        assert_eq!(linux_on_battery(&root.path().join("missing")), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires a Mac power source"]
    fn macos_reports_a_power_source() {
        assert!(on_battery().is_some());
    }
}
