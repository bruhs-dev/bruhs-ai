//! Shared device preference for human-readable times. Input and wire formats stay fixed.
use std::cell::Cell;

thread_local! {
    static TWENTY_FOUR: Cell<bool> = Cell::new(system_uses_24_hours());
}

pub fn refresh() {
    TWENTY_FOUR.set(system_uses_24_hours());
}

#[cfg(any(test, feature = "test-support"))]
pub fn set_for_test(twenty_four: bool) {
    TWENTY_FOUR.set(twenty_four);
}

pub fn uses_24_hours() -> bool {
    TWENTY_FOUR.get()
}

pub fn pattern() -> &'static str {
    if uses_24_hours() {
        "%H:%M"
    } else {
        "%-I:%M %p"
    }
}

#[cfg(target_vendor = "apple")]
fn regional_pattern(template: &str) -> String {
    use objc2_foundation::{NSDateFormatter, NSLocale, NSString};
    NSDateFormatter::dateFormatFromTemplate_options_locale(
        &NSString::from_str(template),
        0,
        Some(&NSLocale::currentLocale()),
    )
    .map(|format| format.to_string())
    .unwrap_or_default()
}

#[cfg(target_vendor = "apple")]
fn system_uses_24_hours() -> bool {
    regional_pattern("j").contains(['H', 'k'])
}

#[cfg(all(unix, not(target_vendor = "apple")))]
fn system_uses_24_hours() -> bool {
    // SAFETY: Use a new, private locale. Copy the borrowed format before freeing it.
    unsafe {
        let locale = libc::newlocale(libc::LC_TIME_MASK, c"".as_ptr(), std::ptr::null_mut());
        if locale.is_null() {
            return true;
        }
        let format = libc::nl_langinfo_l(libc::T_FMT, locale);
        let uses_24_hours = !format.is_null() && {
            let format = std::ffi::CStr::from_ptr(format).to_string_lossy();
            !format.contains("%I")
                && !format.contains("%l")
                && !format.contains("%r")
                && !format.contains("%p")
        };
        libc::freelocale(locale);
        uses_24_hours
    }
}

#[cfg(not(unix))]
fn system_uses_24_hours() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, length: i32) -> i32;
        }
        let mut digits = [0u16; 4];
        // SAFETY: A null locale requests the current user. The buffer holds four UTF-16 units.
        unsafe {
            GetLocaleInfoEx(std::ptr::null(), 0x23, digits.as_mut_ptr(), 4) > 0
                && digits[0] == u16::from(b'1')
        }
    }
    #[cfg(not(windows))]
    true
}

/// Numeric date pattern, including regional punctuation before the clock.
pub fn date_time_prefix_pattern() -> String {
    #[cfg(target_vendor = "apple")]
    {
        let mut date = regional_pattern("yMd");
        let combined = regional_pattern("yMdjm");
        if let Some(clock) = combined.strip_prefix(&date) {
            let punctuation = clock
                .split(|c: char| c.is_alphanumeric() || c == '\'')
                .next()
                .unwrap_or_default();
            date.push_str(punctuation.trim_end());
        }
        date
    }
    #[cfg(all(unix, not(target_vendor = "apple")))]
    // SAFETY: Use a new, private locale. Copy the borrowed format before freeing it.
    unsafe {
        let locale = libc::newlocale(libc::LC_TIME_MASK, c"".as_ptr(), std::ptr::null_mut());
        if locale.is_null() {
            return String::new();
        }
        let pattern = libc::nl_langinfo_l(libc::D_FMT, locale);
        let result = if pattern.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr(pattern)
                .to_string_lossy()
                .into_owned()
        };
        libc::freelocale(locale);
        result
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, length: i32) -> i32;
        }
        let mut pattern = [0u16; 128];
        // SAFETY: GetLocaleInfoEx receives the full writable buffer length, in UTF-16 units.
        let count = unsafe { GetLocaleInfoEx(std::ptr::null(), 0x1f, pattern.as_mut_ptr(), 128) };
        String::from_utf16_lossy(&pattern[..usize::try_from(count.saturating_sub(1)).unwrap_or(0)])
    }
    #[cfg(not(any(unix, windows)))]
    {
        String::new()
    }
}
