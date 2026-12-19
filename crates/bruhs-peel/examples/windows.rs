#[cfg(target_os = "windows")]
#[path = "support/boards.rs"]
mod board_fixture;
#[cfg(target_os = "windows")]
#[path = "support/chat.rs"]
mod chat;

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("This check requires Windows");
    std::process::exit(1)
}

#[cfg(target_os = "windows")]
fn main() -> std::io::Result<()> {
    let title = format!("Peel checks {}", std::process::id());
    if std::env::args().nth(1).as_deref() == Some("--preview") {
        return win::preview::run(&title);
    }
    if std::env::args().nth(1).as_deref() == Some("--boards") {
        return win::boards::run(&title);
    }
    if std::env::args().nth(1).as_deref() == Some("--setup-copy") {
        let project = bruhs_os::temp::tempdir()?;
        win::schedule_shortcut(true);
        let target = title.clone();
        let worker = std::thread::spawn(move || {
            if std::panic::catch_unwind(|| win::setup_copy(&target)).is_err() {
                std::process::exit(1);
            }
        });
        peel::run(&title, 1280, 740, chat::incomplete_login(project.path())?)?;
        worker.join().expect("Windows setup");
        println!("Win32 setup copy passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--question") {
        let (model, answers) = chat::questions();
        let target = title.clone();
        let worker = std::thread::spawn(move || {
            if std::panic::catch_unwind(|| win::question(&target)).is_err() {
                std::process::exit(1);
            }
        });
        peel::run(&title, 1280, 740, model)?;
        worker.join().expect("Windows question");
        chat::verify_answers(&answers);
        println!("Win32 questions passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--inbox") {
        let target = title.clone();
        let worker = std::thread::spawn(move || {
            if std::panic::catch_unwind(|| win::inbox(&target)).is_err() {
                std::process::exit(1);
            }
        });
        win::schedule_record();
        win::schedule_find();
        peel::run(&title, 1280, 900, chat::inbox()?)?;
        worker.join().expect("Windows Inbox");
        println!("Win32 Inbox grant and focus passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--permission") {
        let (model, choices) = chat::reviews();
        let target = title.clone();
        let worker = std::thread::spawn(move || {
            if std::panic::catch_unwind(|| win::permission(&target)).is_err() {
                std::process::exit(1);
            }
        });
        peel::run(&title, 1280, 740, model)?;
        worker.join().expect("Windows permission");
        assert_eq!(
            *choices.lock().expect("log"),
            [("first", false), ("second", true)]
        );
        println!("Win32 permission passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--turn-diff") {
        let project = bruhs_os::temp::tempdir()?;
        win::schedule_find();
        let target = title.clone();
        let worker = std::thread::spawn(move || {
            if std::panic::catch_unwind(|| win::turn_diff(&target)).is_err() {
                std::process::exit(1);
            }
        });
        peel::run(&title, 1280, 740, chat::turn_diff(project.path())?)?;
        worker.join().expect("Windows turn diff");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--terminal") {
        let project = bruhs_os::temp::tempdir()?;
        let target = title.clone();
        let worker = std::thread::spawn(move || {
            if std::panic::catch_unwind(|| win::terminal(&target)).is_err() {
                std::process::exit(1);
            }
        });
        peel::run(&title, 1280, 740, chat::terminal(project.path())?)?;
        worker.join().expect("Windows terminal");
        println!("Win32 terminal keys, tabs and draft passed");
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--chat") {
        let target = title.clone();
        let worker = std::thread::spawn(move || {
            if std::panic::catch_unwind(|| win::chat(&target)).is_err() {
                std::process::exit(1);
            }
        });
        peel::run(&title, 1410, 740, chat::fixture(true))?;
        worker.join().expect("Windows chat");
        println!("Win32 chat passed");
        return Ok(());
    }
    win::schedule_shortcut(false);
    let target = title.clone();
    let worker = std::thread::spawn(move || {
        if std::panic::catch_unwind(|| win::check(&target)).is_err() {
            std::process::exit(1);
        }
    });
    peel::run(&title, 1280, 640, bruhs_peel::sidebar())?;
    worker.join().expect("Windows checks");
    for option in [
        "--preview",
        "--boards",
        "--turn-diff",
        "--terminal",
        "--chat",
        "--inbox",
        "--permission",
        "--question",
    ] {
        assert!(std::process::Command::new(std::env::current_exe()?)
            .arg(option)
            .status()?
            .success());
    }
    println!("PEEL_WINDOWS_PASS");
    Ok(())
}

#[cfg(target_os = "windows")]
#[path = "windows"]
mod win {
    pub(super) mod boards;
    mod checks;
    mod inbox;
    pub(super) mod preview;
    mod turn_diff;
    pub use checks::check;
    pub use inbox::inbox;
    use std::{
        cell::Cell,
        ptr::null_mut,
        sync::atomic::{AtomicBool, AtomicPtr, Ordering},
        time::{Duration, Instant},
    };
    pub use turn_diff::turn_diff;
    use windows_sys::{
        core::w,
        Win32::{
            Foundation::HWND,
            System::SystemServices::{SS_CENTER, SS_TYPEMASK},
            UI::{Controls::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
        },
    };

    thread_local! {
        static ORIGINAL_KEYS: Cell<Option<[u8; 256]>> = const { Cell::new(None) };
    }
    static SENT: AtomicBool = AtomicBool::new(false);
    static VOICE_EDITOR: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

    static FIND_VIEW: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

    static RECORD_VIEW: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

    pub fn schedule_record() {
        assert_ne!(
            // SAFETY: The timer runs in the fixture's input queue.
            unsafe { SetTimer(null_mut(), 0, 50, Some(press_record)) },
            0
        );
    }

    unsafe extern "system" fn press_record(_: HWND, _: u32, timer: usize, _: u32) {
        let button = RECORD_VIEW.load(Ordering::Acquire);
        if !button.is_null() {
            // SAFETY: The fixture keeps the recorder mounted until the timer restores the keyboard.
            unsafe { press_control(timer, button, VK_F6) };
        }
    }

    pub fn schedule_find() {
        // SAFETY: The timer only runs on this fixture's UI thread.
        assert_ne!(unsafe { SetTimer(null_mut(), 0, 50, Some(press_find)) }, 0);
    }

    unsafe extern "system" fn press_find(_: HWND, _: u32, timer: usize, _: u32) {
        let view = FIND_VIEW.load(Ordering::Acquire);
        if !view.is_null() {
            // SAFETY: The worker keeps this fixture's review open until
            // the UI thread restores the original keyboard state.
            unsafe {
                SetFocus(view);
                press_control(timer, view, VK_F);
            }
        }
    }

    pub fn schedule_shortcut(voice: bool) {
        let callback: TIMERPROC = if voice {
            Some(voice_press)
        } else {
            Some(press)
        };
        // SAFETY: This timer runs only in the test window's own message loop.
        assert_ne!(unsafe { SetTimer(null_mut(), 0, 50, callback) }, 0);
    }

    unsafe extern "system" fn voice_press(_: HWND, _: u32, timer: usize, _: u32) {
        let editor = VOICE_EDITOR.load(Ordering::Acquire);
        if editor.is_null() {
            return;
        }
        // SAFETY: Only the test window's UI thread changes its own keyboard
        // state. The worker keeps this editor alive through the second tick.
        unsafe {
            if ORIGINAL_KEYS.get().is_some() {
                press(null_mut(), 0, timer, 0);
                return;
            }
            SetFocus(editor);
            let mut keys = [0; 256];
            if GetKeyboardState(keys.as_mut_ptr()) == 0 {
                std::process::exit(1);
            }
            ORIGINAL_KEYS.set(Some(keys));
            let mut state = [0; 256];
            state[usize::from(VK_CONTROL)] = 0x80;
            state[usize::from(VK_MENU)] = 0x80;
            if SetKeyboardState(state.as_ptr()) == 0 {
                std::process::exit(1);
            }
            for (event, key, flags) in [
                (WM_KEYDOWN, VK_V, 1),
                (WM_KEYDOWN, VK_V, 1 | (1 << 30)),
                (WM_KEYUP, VK_C, 1),
                (WM_KEYUP, VK_V, 1),
            ] {
                if PostMessageW(editor, event, usize::from(key), flags) == 0 {
                    std::process::exit(1);
                }
            }
        }
    }

    unsafe extern "system" fn press(_: HWND, _: u32, timer: usize, _: u32) {
        // SAFETY: Target only the active window of the fixture's UI thread.
        unsafe { press_control(timer, GetActiveWindow(), VK_2) }
    }

    unsafe fn press_control(timer: usize, window: HWND, key: u16) {
        // SAFETY: SetKeyboardState only alters the calling thread's input
        // queue. Restore it on the following tick, after queued keys run.
        // No synthetic system-wide input is generated.
        unsafe {
            if let Some(state) = ORIGINAL_KEYS.take() {
                KillTimer(null_mut(), timer);
                if SetKeyboardState(state.as_ptr()) == 0 {
                    std::process::exit(1);
                }
                SENT.store(true, Ordering::Release);
                return;
            }
            if window.is_null() || IsWindowVisible(window) == 0 {
                return;
            }
            let mut keys = [0; 256];
            if GetKeyboardState(keys.as_mut_ptr()) == 0 {
                std::process::exit(1);
            }
            ORIGINAL_KEYS.set(Some(keys));
            let mut ctrl = [0; 256];
            ctrl[usize::from(VK_CONTROL)] = 0x80;
            if SetKeyboardState(ctrl.as_ptr()) == 0
                || PostMessageW(window, WM_KEYDOWN, usize::from(key), 1) == 0
            {
                std::process::exit(1);
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    fn parent(title: &str) -> HWND {
        let start = Instant::now();
        let name = wide(title);
        loop {
            // SAFETY: The test title includes this process ID. Verify ownership
            // and visibility before retrieving any child controls.
            unsafe {
                let hwnd = FindWindowW(w!("PeelRustWindow"), name.as_ptr());
                let mut pid = 0;
                if !hwnd.is_null()
                    && GetWindowThreadProcessId(hwnd, &mut pid) != 0
                    && pid == std::process::id()
                    && IsWindowVisible(hwnd) != 0
                {
                    return hwnd;
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "window was never presented"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    fn child(root: HWND, class: &str, label: Option<&str>, after: HWND) -> HWND {
        let name = label.map(wide);
        // SAFETY: Limit the search to direct children of this test's own window.
        let handle = unsafe {
            FindWindowExW(
                root,
                after,
                wide(class).as_ptr(),
                name.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            )
        };
        assert!(!handle.is_null(), "missing {class} {label:?}");
        handle
    }
    fn value(handle: HWND) -> String {
        let mut buffer = [0u16; 512];
        // SAFETY: Our controls copy no more than the supplied capacity.
        let n = unsafe {
            SendMessageW(
                handle,
                WM_GETTEXT,
                buffer.len(),
                buffer.as_mut_ptr() as isize,
            )
        };
        String::from_utf16_lossy(&buffer[..usize::try_from(n).expect("character count")])
    }
    fn type_text(handle: HWND, value: &str) {
        // SAFETY: The receiving window copies the buffer before returning.
        unsafe {
            SendMessageW(handle, WM_SETTEXT, 0, wide(value).as_ptr() as isize);
        }
    }
    fn fold(root: HWND, list: HWND, name: &str) {
        let prefix = wide(&format!("{name} ("));
        let notification = usize::try_from(LBN_SELCHANGE).expect("notification") << 16;
        // SAFETY: Select a header row of this fixture's own list, then deliver the
        // list's selection notification to its parent window synchronously.
        unsafe {
            let index = SendMessageW(list, LB_FINDSTRING, usize::MAX, prefix.as_ptr() as isize);
            let index = usize::try_from(index).expect("shelf header");
            SendMessageW(list, LB_SETCURSEL, index, 0);
            SendMessageW(root, WM_COMMAND, notification, list as isize);
        }
    }
    fn click(root: HWND, label: &str) {
        let button = child(root, "Button", Some(label), null_mut());
        // SAFETY: Dispatch a synchronous click to the test button.
        unsafe {
            SendMessageW(button, BM_CLICK, 0, 0);
        }
    }
    fn type_chars(draft: HWND, value: &str) {
        // SAFETY: WM_CHAR sends UTF-16 keystrokes to our own multiline
        // editor. WM_SETTEXT alone does not notify the parent of edits.
        unsafe {
            for ch in value.encode_utf16() {
                SendMessageW(draft, WM_CHAR, usize::from(ch), 0);
            }
        }
    }

    pub fn setup_copy(title: &str) {
        let root = parent(title);
        let filter = child(root, "Edit", None, null_mut());
        let draft = child(root, "Edit", None, filter);
        type_chars(draft, "Draft 🍊");
        child(root, "Static", Some("codex login"), null_mut());
        click(root, "Copy command");
        child(root, "Button", Some("Copied"), null_mut());
        // SAFETY: Paste the synthetic clipboard into our own edit control.
        unsafe {
            SendMessageW(filter, WM_PASTE, 0, 0);
        }
        assert_eq!(value(filter), "codex login");
        click(root, "+");
        let start = Instant::now();
        loop {
            // SAFETY: Only cancel the visible modal dialog owned by our test window.
            unsafe {
                let modal = GetLastActivePopup(root);
                if modal != root
                    && !modal.is_null()
                    && GetWindow(modal, GW_OWNER) == root
                    && IsWindowVisible(modal) != 0
                    && value(modal) == "Attach files"
                {
                    assert_ne!(PostMessageW(modal, WM_CLOSE, 0, 0), 0);
                    break;
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(15),
                "file dialog never opened"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
        // SAFETY: Wait until the common dialog reenables its owner.
        while unsafe { IsWindowEnabled(root) } == 0 {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "file dialog never closed"
            );
            std::thread::sleep(Duration::from_millis(30));
        }
        click(root, "Try sign-in again");
        assert_eq!(value(draft), "Draft 🍊");
        // SAFETY: Select the two UTF-16 units of the emoji in our test editor.
        unsafe {
            SendMessageW(draft, windows_sys::Win32::UI::Controls::EM_SETSEL, 6, 8);
        }
        click(root, "Dictate locally");
        click(root, "Stop and insert");
        assert_eq!(value(draft), "Draft spoken pear");
        println!("Win32 dictation replaced selected emoji");
        // SAFETY: Replace only our synthetic draft and select the emoji.
        unsafe {
            SendMessageW(draft, EM_SETSEL, 0, -1);
            SendMessageW(draft, EM_REPLACESEL, 0, w!("Draft 🍊") as isize);
            SendMessageW(draft, EM_SETSEL, 6, 8);
        }
        assert_eq!(value(draft), "Draft 🍊");
        VOICE_EDITOR.store(draft, Ordering::Release);
        let start = Instant::now();
        while !SENT.load(Ordering::Acquire) || value(draft) != "Draft spoken pear" {
            assert!(start.elapsed() < Duration::from_secs(5), "voice shortcut");
            std::thread::sleep(Duration::from_millis(15));
        }
        println!("Win32 dictation shortcut and key release replaced selected emoji");
        // SAFETY: Close only the test window.
        unsafe {
            PostMessageW(root, WM_CLOSE, 0, 0);
        }
    }

    pub fn question(title: &str) {
        let root = parent(title);
        let filter = child(root, "Edit", None, null_mut());
        let draft = child(root, "Edit", None, filter);
        type_chars(draft, "Release");
        click(root, "Send");
        type_chars(draft, "Later 🍊");
        let answer = child(root, "Edit", None, draft);
        type_chars(answer, "Build 🍊");
        let body = child(
            root,
            "RICHEDIT50W",
            None,
            child(root, "RICHEDIT50W", None, null_mut()),
        );
        assert!(value(body).contains("Which build"));
        let choice = child(root, "Button", Some("1. Stable"), null_mut());
        // SAFETY: Post a translated character to our read-only question view.
        unsafe {
            PostMessageW(body, WM_CHAR, usize::from(b'1'), 0);
        }
        let start = Instant::now();
        while !value(choice).contains('✓') {
            assert!(start.elapsed() < Duration::from_secs(4), "number shortcut");
            std::thread::sleep(Duration::from_millis(10));
        }
        click(root, "Next");
        click(root, "1. Drafts");
        click(root, "2. Selection");
        click(root, "Back");
        assert_eq!(value(child(root, "Edit", None, draft)), "Build 🍊");
        click(root, "Next");
        click(root, "Send answers");
        assert_eq!(value(draft), "Later 🍊");
        // SAFETY: Close only the test window.
        unsafe {
            PostMessageW(root, WM_CLOSE, 0, 0);
        }
    }

    fn focus(root: HWND) -> HWND {
        let mut info = GUITHREADINFO {
            cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).expect("thread info size"),
            ..Default::default()
        };
        // SAFETY: The fixture owns root and info has the required size.
        unsafe {
            assert_ne!(
                GetGUIThreadInfo(GetWindowThreadProcessId(root, null_mut()), &mut info),
                0
            );
        }
        info.hwndFocus
    }

    pub fn permission(title: &str) {
        let root = parent(title);
        let filter = child(root, "Edit", None, null_mut());
        let draft = child(root, "Edit", None, filter);
        type_chars(draft, "Review");
        click(root, "Send");
        assert_eq!(value(draft), "", "review submitted");
        let approve = || child(root, "Button", Some("Approve"), null_mut());
        let first = approve();
        type_chars(draft, "Draft 🍊");
        assert_eq!(first, approve());
        click(root, "Deny");
        assert_ne!(first, approve(), "retained button on request change");
        // SAFETY: Simulate a delayed notification to our own parent. The old
        // child handle is an opaque value only, never a message destination.
        unsafe {
            SendMessageW(root, WM_COMMAND, 0, first as isize);
        }
        click(root, "Approve");
        assert_eq!(value(draft), "Draft 🍊");
        // SAFETY: Close this process's test window.
        unsafe {
            PostMessageW(root, WM_CLOSE, 0, 0);
        }
    }

    pub fn terminal(title: &str) {
        let root = parent(title);
        let filter = child(root, "Edit", None, null_mut());
        let draft = child(root, "Edit", None, filter);
        type_chars(draft, "keep 🍊");
        click(root, "Toggle terminal");
        let screen = child(root, "RICHEDIT50W", None, null_mut());
        let read = |expected: &str| {
            let start = Instant::now();
            while value(screen) != expected {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "wanted {expected:?}, got {:?}",
                    value(screen)
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        // SAFETY: Post into the test window's real keyboard dispatch loop.
        unsafe {
            for ch in "x3🍊".encode_utf16() {
                assert_ne!(PostMessageW(screen, WM_CHAR, usize::from(ch), 1), 0);
            }
            for key in [VK_LEFT, VK_RETURN] {
                assert_ne!(PostMessageW(screen, WM_KEYDOWN, usize::from(key), 1), 0);
            }
        }
        read("x3🍊<left><enter>");
        click(root, "New terminal here");
        read("");
        // SAFETY: Same private Rich Edit control, now showing the second tab.
        unsafe {
            assert_ne!(PostMessageW(screen, WM_CHAR, usize::from(b'y'), 1), 0);
        }
        read("y");
        click(root, "Previous terminal");
        read("x3🍊<left><enter>");
        click(root, "Hide terminal");
        assert_eq!(value(draft), "keep 🍊");
        click(root, "Toggle right panel");
        let launcher = child(root, "Button", Some("Terminal"), null_mut());
        // SAFETY: Post only to this fixture's launcher. The native message
        // loop translates the shortcut before dispatch to the control.
        unsafe {
            assert_ne!(PostMessageW(launcher, WM_CHAR, usize::from(b's'), 1), 0);
        }
        let start = Instant::now();
        let docked = loop {
            // SAFETY: Search the private window for the asynchronously created terminal.
            let handle = unsafe {
                FindWindowExW(
                    root,
                    null_mut(),
                    wide("RICHEDIT50W").as_ptr(),
                    std::ptr::null(),
                )
            };
            if !handle.is_null() {
                break handle;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "launcher shortcut"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(value(docked), "x3🍊<left><enter>");
        let divider = child(root, "Static", Some("Resize right panel"), null_mut());
        // SAFETY: Exercise capture on this fixture's own control. The motion
        // message has a negative x outside the initial nine-pixel target.
        unsafe {
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(GetWindowRect(divider, &mut rect), 0);
            let before = rect.left;
            SendMessageW(divider, WM_LBUTTONDOWN, 1, 4);
            SendMessageW(divider, WM_MOUSEMOVE, 1, isize::from(-36_i16) & 0xffff);
            SendMessageW(divider, WM_MOUSEMOVE, 0, 18);
            SendMessageW(divider, WM_LBUTTONUP, 0, 4);
            assert_ne!(GetWindowRect(divider, &mut rect), 0);
            assert!(
                (before - rect.left - 40).abs() <= 1,
                "Win32 drag {before} to {}",
                rect.left
            );
        }
        assert_eq!(value(docked), "x3🍊<left><enter>");
        println!("Win32 divider capture and terminal contents passed");
        click(root, "Close panel");
        assert_eq!(value(draft), "keep 🍊");
        println!("Win32 side terminal and draft passed");
        // SAFETY: Close only this process's window.
        unsafe {
            PostMessageW(root, WM_CLOSE, 0, 0);
        }
    }

    pub fn chat(title: &str) {
        let root = parent(title);
        let filter = child(root, "Edit", None, null_mut());
        let draft = child(root, "Edit", None, filter);
        type_chars(draft, "Hi 🍊\r");
        assert_eq!(value(draft), "");
        let reply = child(root, "RICHEDIT50W", None, null_mut());
        let start = Instant::now();
        loop {
            let text = value(reply);
            if text.contains("Hi 🍊") && text.trim_end().ends_with("local reply") {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{text}");
            std::thread::sleep(Duration::from_millis(20));
        }
        let offset = |text: String| {
            let normalized = text.replace("\r\n", "\n");
            normalized[..normalized.find("local reply").expect("answer")]
                .encode_utf16()
                .count()
        };
        let at = offset(value(reply));
        // SAFETY: All messages are synchronous and confined to our own control.
        unsafe {
            SendMessageW(
                reply,
                EM_SETSEL,
                at,
                isize::try_from(at + 11).expect("selection end"),
            );
        }
        click(root, "Expand activity");
        let expanded = value(reply);
        assert!(expanded.contains("expanded 🍊"), "{expanded}");
        let expected = u32::try_from(offset(expanded)).expect("answer offset");
        let (mut left, mut right) = (0u32, 0u32);
        // SAFETY: Both outputs live for the entire synchronous call.
        unsafe {
            SendMessageW(
                reply,
                EM_GETSEL,
                (&raw mut left) as usize,
                (&raw mut right) as isize,
            );
        }
        assert_eq!(
            (left, right),
            (expected, expected + 11),
            "selected answer survives tool expansion"
        );
        type_chars(draft, "parent draft");
        let inline = || {
            // SAFETY: The labels live through this synchronous lookup in our own window.
            unsafe { !FindWindowExW(root, null_mut(), w!("Button"), w!("New side chat")).is_null() }
        };
        click(root, "Hide sidebar");
        assert!(inline());
        assert_eq!(value(child(root, "Edit", None, null_mut())), "parent draft");
        click(root, "Thread details");
        assert!(!inline());
        click(root, "Show sidebar");
        click(root, "Hide sidebar");
        assert!(!inline());
        click(root, "Thread details");
        assert!(inline());
        click(root, "Show sidebar");
        assert!(!inline());
        println!("Win32 inline details and draft passed");
        click(root, "Thread details");
        click(root, "New side chat");
        let editor = || child(root, "Edit", None, child(root, "Edit", None, null_mut()));
        assert_eq!(value(editor()), "");
        click(root, "Thread details");
        click(root, "Parent: New thread");
        assert_eq!(value(editor()), "parent draft");
        assert!(value(child(root, "RICHEDIT50W", None, null_mut())).contains("local reply"));
        println!("Win32 side chat and parent draft passed");
        // SAFETY: Close our test window after the local wakeup completed.
        unsafe {
            PostMessageW(root, WM_CLOSE, 0, 0);
        }
    }
}
