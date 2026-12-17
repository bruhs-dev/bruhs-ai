use super::*;
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    panel::{Backend, Page, Read, Server, Snapshot},
};
use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
};

const PORT: &str = "http://localhost:5173";
const PICKED: &str = "http://localhost:6102";
const OPEN: &str = "Open in browser";
const INVALID: &str = "Enter an HTTP or HTTPS address without credentials, or a local port.";
const FAILED: &str = "Couldn’t open the preview in your browser.";

#[derive(Default, Clone)]
struct Preview {
    scanned: Arc<AtomicBool>,
    opened: Arc<Mutex<Vec<String>>>,
}

impl Backend for Preview {
    fn preview_servers(&self) -> Vec<Server> {
        if !self.scanned.swap(true, Ordering::SeqCst) {
            return Vec::new();
        }
        [6101, 6102, 6102]
            .into_iter()
            .map(|port| Server {
                port,
                command: "fixture".into(),
                pid: 42,
            })
            .collect()
    }

    fn open_preview(&self, url: &str) -> Result<(), String> {
        self.opened.lock().expect("preview log").push(url.into());
        if url == PORT {
            return Err("Synthetic failure".into());
        }
        Ok(())
    }

    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        panic!("unexpected file read")
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        panic!("unexpected task watcher")
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        panic!("unexpected task stop")
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        panic!("unexpected task dismissal")
    }
}

fn wait(step: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "Preview stalled at {step}"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn visible(root: HWND, class: &str, title: &str) -> bool {
    // SAFETY: Only query direct children of the fixture using terminated strings.
    unsafe {
        let hwnd = FindWindowExW(root, null_mut(), wide(class).as_ptr(), wide(title).as_ptr());
        !hwnd.is_null() && IsWindowVisible(hwnd) != 0
    }
}

fn address(root: HWND, draft: HWND) -> HWND {
    let url = focus(root);
    let mut class = [0; 32];
    assert_ne!(url, draft);
    // SAFETY: The fixture owns this focused field. The class buffer holds 32 UTF-16 units.
    unsafe {
        assert_eq!(GetParent(url), root);
        let count = GetClassNameW(url, class.as_mut_ptr(), 32);
        assert!(
            String::from_utf16_lossy(&class[..usize::try_from(count).expect("class name")])
                .eq_ignore_ascii_case("Edit")
        );
    }
    url
}

fn close_panel(root: HWND, draft: HWND) {
    click(root, "Close panel");
    assert_eq!(focus(root), draft);
    assert_eq!(value(draft), "keep 🍊");
    // SAFETY: Read the UTF-16 selection from this fixture's retained draft.
    let selection = unsafe { SendMessageW(draft, EM_GETSEL, 0, 0) };
    assert_eq!(selection, 5 | (7 << 16));
}

fn picker(root: HWND) -> Option<HWND> {
    let mut list = null_mut();
    // SAFETY: Search the fixture's native list boxes synchronously using a live UTF-16 prefix.
    unsafe {
        loop {
            list = FindWindowExW(root, list, w!("ListBox"), std::ptr::null());
            if list.is_null() {
                return None;
            }
            if IsWindowVisible(list) != 0
                && SendMessageW(
                    list,
                    LB_FINDSTRING,
                    usize::MAX,
                    wide(PICKED).as_ptr() as isize,
                ) == 1
            {
                return Some(list);
            }
        }
    }
}

fn check(title: &str, probe: &Preview) {
    let root = parent(title);
    let filter = child(root, "Edit", None, null_mut());
    let draft = child(root, "Edit", None, filter);
    type_chars(draft, "keep 🍊");
    // SAFETY: Select only the emoji in this synthetic editor.
    unsafe {
        SendMessageW(draft, EM_SETSEL, 5, 7);
    }
    click(root, "Toggle right panel");
    let launcher = child(root, "Button", Some("Diff"), null_mut());
    assert_eq!(focus(root), launcher);
    assert!(visible(root, "Button", "Preview"));
    // SAFETY: Exercise launcher key handling on the fixture window's own message queue.
    unsafe {
        assert_ne!(PostMessageW(launcher, WM_CHAR, usize::from(b'p'), 1), 0);
    }
    wait("empty scan", || {
        visible(root, "Static", "Nothing is listening on localhost.")
    });
    let url = address(root, draft);
    type_text(url, "https://user@localhost:5173");
    // SAFETY: Dispatch Return through the fixture's focused URL editor.
    unsafe {
        assert_ne!(PostMessageW(url, WM_KEYDOWN, usize::from(VK_RETURN), 1), 0);
    }
    wait("credential rejection", || visible(root, "Static", INVALID));
    assert_eq!(focus(root), url);
    assert!(!visible(root, "Button", OPEN));
    click(root, "Refresh");
    wait("server refresh", || picker(root).is_some());
    type_text(url, "5173");
    click(root, "Go");
    assert_eq!(value(url), PORT);
    assert!(visible(
        root,
        "Static",
        "Use Open in browser to view this page."
    ));
    assert!(!visible(root, "Static", INVALID));
    assert!(!visible(root, "Button", "Reload preview"));
    close_panel(root, draft);
    click(root, "Toggle right panel");
    let url = address(root, draft);
    assert_eq!(value(url), PORT);
    // SAFETY: Query only the selected range in the reopened synthetic address field.
    let selection = unsafe { SendMessageW(url, EM_GETSEL, 0, 0) };
    assert_eq!(
        selection,
        isize::try_from(PORT.len()).expect("ASCII URL length") << 16
    );
    type_text(url, "https://fixture.test/not-submitted");
    assert!(probe.opened.lock().expect("preview log").is_empty());
    click(root, OPEN);
    wait("synthetic browser failure", || {
        visible(root, "Static", FAILED)
    });
    assert_eq!(*probe.opened.lock().expect("preview log"), [PORT]);
    click(root, "Clear");
    assert_eq!(focus(root), url);
    assert_eq!(value(url), "");
    assert!(!visible(root, "Button", OPEN));
    assert!(!visible(root, "Static", FAILED));
    wait("server picker", || picker(root).is_some());
    let servers = picker(root).expect("server list");
    // SAFETY: Navigate only the local synthetic server list. Activation removes this list.
    unsafe {
        assert_eq!(SendMessageW(servers, LB_GETCOUNT, 0, 0), 2);
        SendMessageW(servers, WM_KEYDOWN, usize::from(VK_HOME), 1);
        SendMessageW(servers, WM_KEYDOWN, usize::from(VK_DOWN), 1);
        assert_eq!(SendMessageW(servers, LB_GETCURSEL, 0, 0), 1);
        SendMessageW(servers, WM_KEYDOWN, usize::from(VK_RETURN), 1);
    }
    assert_eq!(value(url), PICKED);
    assert_eq!(focus(root), url);
    assert_eq!(*probe.opened.lock().expect("preview log"), [PORT]);
    click(root, OPEN);
    let button = child(root, "Button", Some(OPEN), null_mut());
    wait("browser completion", || {
        // SAFETY: The fixture keeps its Open button mounted throughout the browser request.
        let enabled = unsafe { IsWindowEnabled(button) != 0 };
        enabled && probe.opened.lock().expect("preview log").len() >= 2
    });
    assert!(!visible(root, "Static", FAILED));
    close_panel(root, draft);
    assert_eq!(*probe.opened.lock().expect("preview log"), [PORT, PICKED]);
    // SAFETY: Close only the synthetic window verified by parent.
    unsafe {
        assert_ne!(PostMessageW(root, WM_CLOSE, 0, 0), 0);
    }
}

pub(crate) fn run(title: &str) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let probe = Preview::default();
    let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
    let model = desktop_with_files(
        None,
        Some(root.path()),
        "codex/fixture".into(),
        |_| panic!("unexpected catalog"),
        None,
        DesktopServices::from(files).with_panel(probe.clone()),
        |_| panic!("unexpected send"),
    )?;
    let target = title.to_owned();
    let worker = std::thread::spawn(move || {
        if std::panic::catch_unwind(|| check(&target, &probe)).is_err() {
            std::process::exit(1);
        }
    });
    peel::run(title, 1280, 740, model)?;
    worker.join().expect("Windows preview");
    println!("Win32 preview passed");
    Ok(())
}
