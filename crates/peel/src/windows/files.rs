use super::wide;
use std::io;
use windows_sys::Win32::Foundation::HWND;

pub(super) fn choose_files(window: HWND, title: &str, name: Option<&str>) -> crate::FileSelection {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let title = wide(title);
    let mut files = vec![0u16; 65536];
    if let Some(name) = name {
        let suggestion = wide(name);
        if suggestion.len() > files.len() {
            return Err(io::Error::other("Destination name is too long"));
        }
        files[..suggestion.len()].copy_from_slice(&suggestion);
    }
    let mut picker = OPENFILENAMEW {
        lStructSize: u32::try_from(std::mem::size_of::<OPENFILENAMEW>()).expect("structure size"),
        hwndOwner: window,
        lpstrTitle: title.as_ptr(),
        lpstrFile: files.as_mut_ptr(),
        nMaxFile: u32::try_from(files.len()).expect("buffer length"),
        Flags: OFN_EXPLORER
            | if name.is_some() {
                OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT
            } else {
                OFN_ALLOWMULTISELECT | OFN_FILEMUSTEXIST
            }
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY,
        ..Default::default()
    };
    // SAFETY: Both UTF-16 buffers outlive the modal call. The output limit
    // counts code units and the owner is the active window on this thread.
    unsafe {
        let accepted = if name.is_some() {
            GetSaveFileNameW(&mut picker)
        } else {
            GetOpenFileNameW(&mut picker)
        };
        if accepted == 0 {
            return if CommDlgExtendedError() == 0 {
                Ok(Vec::new())
            } else {
                Err(io::Error::other("Could not select files"))
            };
        }
    }
    if name.is_some() {
        if let Some(end) = files.iter().position(|u| *u == 0) {
            files.truncate(end + 1)
        }
    }
    Ok(selected_paths(&files))
}

fn selected_paths(files: &[u16]) -> Vec<std::path::PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    let mut parts = files
        .split(|c| *c == 0)
        .take_while(|p| !p.is_empty())
        .map(OsString::from_wide);
    let Some(first) = parts.next().map(PathBuf::from) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = parts.map(|name| first.join(name)).collect();
    if paths.is_empty() {
        paths.push(first);
    }
    paths
}

#[test]
fn file_prompt_decodes_explorer_paths() {
    use std::path::PathBuf;
    let root = r"C:\test files";
    let one = PathBuf::from(root).join("café 🟠.txt");
    assert_eq!(
        selected_paths(&wide(one.to_str().unwrap())),
        std::slice::from_ref(&one)
    );
    let many = format!("{root}\0café 🟠.txt\0two.png\0\0ignored");
    assert_eq!(
        selected_paths(&many.encode_utf16().collect::<Vec<_>>()),
        [one, PathBuf::from(root).join("two.png")]
    );
}
