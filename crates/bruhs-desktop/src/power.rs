//! Lock and power state that holds scheduled background work, such as
//! Git refreshes, under the desktop's background activity rules.

/// One reading of the session lock, low-power mode and battery power.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Power {
    pub locked: bool,
    pub low: bool,
    pub battery: bool,
}

/// Which conditions pause scheduled work.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct Rules {
    pub locked: bool,
    pub low: bool,
    pub battery: bool,
}

impl Rules {
    /// Whether any condition needs a power reading.
    pub fn monitors(self) -> bool {
        self.locked || self.low || self.battery
    }

    /// Whether work waits. Without a reading yet, any monitored condition holds it.
    pub fn pauses(self, power: Option<Power>) -> bool {
        match power {
            Some(p) => {
                (self.locked && p.locked) || (self.low && p.low) || (self.battery && p.battery)
            }
            None => self.monitors(),
        }
    }

    /// [`Self::pauses`] with a fresh reading, taken only when a rule needs one.
    pub fn pauses_now(self) -> bool {
        self.monitors() && self.pauses(Some(sample()))
    }
}

#[cfg(target_os = "macos")]
pub fn sample() -> Power {
    use core_foundation::{
        base::{CFType, CFTypeRef, TCFType},
        boolean::CFBoolean,
        dictionary::{CFDictionary, CFDictionaryRef},
        string::{CFString, CFStringRef},
    };
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
    }
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
        fn IOPSGetProvidingPowerSourceType(info: CFTypeRef) -> CFStringRef;
    }
    // SAFETY: CGSessionCopyCurrentDictionary takes no arguments and returns an owned CFDictionaryRef or null.
    let session = unsafe { CGSessionCopyCurrentDictionary() };
    let locked = if session.is_null() {
        false
    } else {
        // SAFETY: `session` was checked non-null and follows the CoreFoundation Create Rule.
        let session: CFDictionary<CFString, CFType> =
            unsafe { TCFType::wrap_under_create_rule(session) };
        session
            .find(CFString::new("CGSSessionScreenIsLocked"))
            .and_then(|v| v.downcast::<CFBoolean>())
            .is_some_and(bool::from)
    };
    // SAFETY: IOPSCopyPowerSourcesInfo takes no arguments and returns an owned CFTypeRef or null.
    let info = unsafe { IOPSCopyPowerSourcesInfo() };
    let battery = if info.is_null() {
        false
    } else {
        // SAFETY: `info` was checked non-null and follows the CoreFoundation Create Rule.
        let info: CFType = unsafe { TCFType::wrap_under_create_rule(info) };
        // SAFETY: `info` is a valid CFTypeRef returned by IOPSCopyPowerSourcesInfo.
        let raw = unsafe { IOPSGetProvidingPowerSourceType(info.as_CFTypeRef()) };
        // SAFETY: `raw` is checked non-null and follows the CoreFoundation Get Rule.
        !raw.is_null()
            && unsafe { CFString::wrap_under_get_rule(raw) } == CFString::new("Battery Power")
    };
    let low = objc2_foundation::NSProcessInfo::processInfo().isLowPowerModeEnabled();
    Power {
        locked,
        low,
        battery,
    }
}
#[cfg(target_os = "linux")]
pub fn sample() -> Power {
    use std::{fs, path::Path, process::Command};
    let root = Path::new("/sys/class/power_supply");
    let battery = fs::read_dir(root).into_iter().flatten().flatten().any(|e| {
        fs::read_to_string(e.path().join("status")).is_ok_and(|s| s.trim() == "Discharging")
    });
    let locked = Command::new("loginctl")
        .args(["show-session", "self", "-p", "LockedHint", "--value"])
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout.trim_ascii() == b"yes");
    let low = fs::read_to_string("/sys/firmware/acpi/platform_profile")
        .is_ok_and(|s| s.trim() == "low-power");
    Power {
        locked,
        low,
        battery,
    }
}
#[cfg(target_os = "windows")]
pub fn sample() -> Power {
    #[repr(C)]
    struct Status {
        ac: u8,
        flag: u8,
        percent: u8,
        saver: u8,
        life: u32,
        full: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemPowerStatus(status: *mut Status) -> i32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> *mut std::ffi::c_void;
        fn CloseDesktop(desktop: *mut std::ffi::c_void) -> i32;
    }
    let mut status = Status {
        ac: 255,
        flag: 0,
        percent: 0,
        saver: 0,
        life: 0,
        full: 0,
    };
    // SAFETY: `status` is a live, writable SYSTEM_POWER_STATUS-sized struct for the call.
    let valid = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    // SAFETY: OpenInputDesktop takes plain flags and returns an owned handle or null.
    let desktop = unsafe { OpenInputDesktop(0, 0, 0x100) };
    let locked = desktop.is_null();
    if !locked {
        // SAFETY: `desktop` is the non-null handle opened above and is closed once.
        unsafe {
            CloseDesktop(desktop);
        }
    }
    Power {
        locked,
        battery: valid && status.ac == 0,
        low: valid && status.saver == 1,
    }
}
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub fn sample() -> Power {
    Power::default()
}
