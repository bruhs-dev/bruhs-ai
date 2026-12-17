//! Window capture for the shipping desktop and the Peel launcher.
//! The picker runs off the UI thread. Only the initiating thread receives the result.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaptureSound {
    Click,
    #[default]
    Whoosh,
    Off,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub sound: CaptureSound,
    include_text: bool,
    pub global: bool,
    disable_flash: bool,
    disable_animations: bool,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct WindowTarget {
    window_id: u32,
    owner_pid: i32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn bruhs_front_snapshot_target(target: *mut WindowTarget) -> bool;
    fn bruhs_snapshot_control_text(target: WindowTarget) -> *mut std::ffi::c_char;
    fn bruhs_snapshot_feedback(
        target: WindowTarget,
        flash: bool,
        animate: bool,
        bytes: *const u8,
        count: usize,
    );
}

pub struct Capture {
    pub target: Option<WindowTarget>,
    pub image: Vec<u8>,
    pub text: Result<String, String>,
}

#[cfg(target_os = "macos")]
fn visible_text(path: &std::path::Path, target: Option<WindowTarget>) -> Result<String, String> {
    use std::ffi::{c_char, CStr, CString};
    unsafe extern "C" {
        fn bruhs_snapshot_visible_text(path: *const c_char) -> *mut c_char;
        fn bruhs_free_snapshot_text(value: *mut c_char);
    }
    let path = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: `path` is a valid NUL-terminated CString; returned pointers are checked non-null,
    // converted to owned strings, and freed with `bruhs_free_snapshot_text`.
    unsafe {
        if let Some(target) = target {
            let ptr = bruhs_snapshot_control_text(target);
            if !ptr.is_null() {
                let text = CStr::from_ptr(ptr).to_string_lossy().into_owned();
                bruhs_free_snapshot_text(ptr);
                if !text.trim().is_empty() {
                    return Ok(text);
                }
            }
        }
        let ptr = bruhs_snapshot_visible_text(path.as_ptr());
        if ptr.is_null() {
            return Err("The image was captured, but text recognition failed.".into());
        }
        let text = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        bruhs_free_snapshot_text(ptr);
        Ok(text)
    }
}

#[cfg(target_os = "macos")]
pub fn pick_window(
    prefs: Preferences,
    target: Option<WindowTarget>,
) -> Result<Option<Capture>, String> {
    capture_with(prefs, target, |command, _| command.output())
}

#[cfg(target_os = "macos")]
fn capture_with(
    prefs: Preferences,
    target: Option<WindowTarget>,
    run: impl FnOnce(
        &mut std::process::Command,
        &std::path::Path,
    ) -> std::io::Result<std::process::Output>,
) -> Result<Option<Capture>, String> {
    use std::process::Command;
    let dir = bruhs_os::temp::tempdir().map_err(|e| e.to_string())?;
    let path = dir.path().join("selected-window.png");
    let mut picker = Command::new("/usr/sbin/screencapture");
    picker.args(["-o", "-t", "png"]);
    if let Some(target) = target {
        picker.arg(format!("-l{}", target.window_id));
    } else {
        picker.args(["-i", "-w"]);
    }
    if prefs.sound != CaptureSound::Click {
        picker.arg("-x");
    }
    let output = run(picker.arg(&path), &path).map_err(|e| e.to_string())?;
    if !path.is_file() {
        let error = String::from_utf8_lossy(&output.stderr);
        let error = error.trim();
        if target.is_none() && (error.is_empty() || error.eq_ignore_ascii_case("user canceled")) {
            return Ok(None);
        }
        return Err(if error.is_empty() {
            "The window closed or macOS denied screen capture.".to_owned()
        } else {
            error.to_owned()
        });
    }
    if !output.status.success() {
        return Err("The system could not finish capturing the selected window.".into());
    }
    if path.metadata().map_err(|e| e.to_string())?.len()
        > bruhs_models::logic::attachments::MAX_IMAGE_BYTES
    {
        return Err(
            "The captured window exceeds the 10 MB image limit. Try a smaller window.".into(),
        );
    }
    let image = std::fs::read(&path).map_err(|e| e.to_string())?;
    if !image.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("The capture did not produce a PNG image.".into());
    }
    if prefs.sound == CaptureSound::Whoosh {
        let _ = Command::new("/usr/bin/afplay")
            .arg("/System/Library/Sounds/Blow.aiff")
            .status();
    }
    let text = if prefs.include_text {
        visible_text(&path, target)
    } else {
        Ok(String::new())
    };
    Ok(Some(Capture {
        target,
        image,
        text,
    }))
}

#[cfg(not(target_os = "macos"))]
pub fn pick_window(_: Preferences, _: Option<WindowTarget>) -> Result<Option<Capture>, String> {
    Err("Window capture is available on macOS.".into())
}

#[cfg(target_os = "macos")]
pub fn front_window() -> Option<WindowTarget> {
    let mut target = WindowTarget::default();
    // SAFETY: The native function initializes a single caller-owned target.
    unsafe { bruhs_front_snapshot_target(&mut target) }.then_some(target)
}

/// Call on the main thread while the destination conversation is visible.
#[cfg(target_os = "macos")]
pub fn feedback(prefs: Preferences, target: Option<WindowTarget>, image: &[u8]) {
    // SAFETY: The native function checks for the main thread and copies image
    // data before returning. Its animations never borrow this slice.
    unsafe {
        bruhs_snapshot_feedback(
            target.unwrap_or_default(),
            target.is_some() && !prefs.disable_flash,
            !prefs.disable_animations,
            image.as_ptr(),
            image.len(),
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::process::ExitStatusExt,
        process::{ExitStatus, Output},
    };

    fn output(code: i32, stderr: &str) -> Output {
        Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: Vec::new(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    #[test]
    fn window_capture_picker_is_interactive_cancel_safe_and_temporary() {
        let mut selected = std::path::PathBuf::new();
        let prefs = Preferences {
            sound: CaptureSound::Off,
            ..Default::default()
        };
        let png = include_bytes!("../assets/search-engines/bing.png");
        let captured = capture_with(prefs, None, |command, path| {
            assert_eq!(command.get_program(), "/usr/sbin/screencapture");
            let args: Vec<_> = command.get_args().collect();
            assert_eq!(args[..6], ["-o", "-t", "png", "-i", "-w", "-x"]);
            assert_eq!(args[6], path);
            selected = path.to_owned();
            fs::write(path, png)?;
            Ok(output(0, ""))
        })
        .unwrap()
        .unwrap();
        assert!(captured.target.is_none());
        assert_eq!(captured.image, png);
        assert_eq!(captured.text.unwrap(), "");
        assert!(!selected.exists());
        for message in ["", "User Canceled\n"] {
            assert!(
                capture_with(Preferences::default(), None, |_, _| Ok(output(1, message)))
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    fn window_capture_rejects_failed_invalid_and_oversized_results() {
        let prefs = Preferences {
            sound: CaptureSound::Off,
            ..Default::default()
        };
        let denied = capture_with(prefs, None, |_, _| Ok(output(1, "permission denied\n")));
        assert_eq!(denied.err().as_deref(), Some("permission denied"));
        for (status, size, expected) in [
            (1, 3, "could not finish"),
            (0, 3, "PNG"),
            (
                0,
                bruhs_models::logic::attachments::MAX_IMAGE_BYTES + 1,
                "exceeds",
            ),
        ] {
            let result = capture_with(prefs, None, |_, path| {
                fs::File::create(path)?.set_len(size)?;
                Ok(output(status, ""))
            });
            assert!(result.err().unwrap().contains(expected));
        }
    }
}
