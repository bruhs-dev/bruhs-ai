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
    pub(super) mod preview;
    use std::{
        cell::Cell,
        ptr::null_mut,
        sync::atomic::{AtomicBool, AtomicPtr, Ordering},
        time::{Duration, Instant},
    };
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
    fn hour_slot(root: HWND, labels: [&str; 2]) -> HWND {
        let mut item = null_mut();
        loop {
            item = child(root, "Button", None, item);
            let name = value(item);
            if name.starts_with("Create event on ")
                && labels.iter().any(|hour| name.ends_with(hour))
            {
                return item;
            }
        }
    }

    fn scroll_hours(root: HWND) -> HWND {
        let track = child(root, "Button", Some("Scroll calendar hours"), null_mut());
        let mut rect = windows_sys::Win32::Foundation::RECT::default();
        // SAFETY: Only send pointer events to our own fixture's scrollbar.
        unsafe {
            assert_ne!(GetClientRect(track, &mut rect), 0);
            let end = rect.bottom - 8;
            let drag = |from, to| {
                let at = |y| (isize::try_from(y).expect("scrollbar coordinate") << 16) | 8;
                SendMessageW(track, WM_MOUSEMOVE, 0, at(from));
                SendMessageW(track, WM_LBUTTONDOWN, 1, at(from));
                SendMessageW(track, WM_MOUSEMOVE, 1, at(to));
                SendMessageW(track, WM_LBUTTONUP, 0, at(to));
                SendMessageW(track, WM_MOUSELEAVE, 0, 0);
            };
            drag(8, end);
            hour_slot(root, [" at 11 PM", " at 23:00"]);
            drag(end, 8);
        }
        let midnight = hour_slot(root, [" at 12 AM", " at 00:00"]);
        println!("Win32 calendar scrollbar reached both ends without creating an event");
        midnight
    }

    fn check_times(root: HWND, start: &str, end: &str) {
        let mut times = Vec::new();
        let mut field = null_mut();
        while times.len() < 2 {
            field = child(root, "Edit", None, field);
            let text = value(field);
            if let Some((date, time)) = text.split_once('T') {
                if date.len() == 10 && time.len() == 5 {
                    times.push(text);
                }
            }
        }
        times.sort();
        let date = times[0].strip_suffix(start).expect("event start");
        assert_eq!(times[1], format!("{date}{end}"));
    }

    fn drag_board_task(root: HWND) {
        use windows_sys::Win32::{
            Foundation::{POINT, RECT},
            Graphics::Gdi::ScreenToClient,
        };
        click(root, "Board");
        // SAFETY: Only enumerate this fixture's child lists and send synchronous
        // pointer messages to its one occupied column, with signed client points.
        unsafe {
            let mut lists = Vec::new();
            let mut handle = null_mut();
            loop {
                handle = FindWindowExW(root, handle, w!("ListBox"), std::ptr::null());
                if handle.is_null() {
                    break;
                }
                if IsWindowVisible(handle) == 0 {
                    continue;
                }
                let mut r = RECT::default();
                assert_ne!(GetWindowRect(handle, &raw mut r), 0);
                lists.push((handle, r));
            }
            assert_eq!(lists.len(), 4);
            lists.sort_by_key(|(_, r)| (r.top / 100, r.left));
            let source = lists
                .iter()
                .find(|(h, _)| SendMessageW(*h, LB_GETCOUNT, 0, 0) == 1)
                .expect("todo")
                .0;
            let (target, r) = lists
                .iter()
                .find(|(h, _)| *h != source)
                .expect("empty column");
            let mut end = POINT {
                x: r.left + 20,
                y: r.top + 8,
            };
            assert_ne!(ScreenToClient(source, &raw mut end), 0);
            let location = (isize::try_from(end.y).expect("y") << 16)
                | (isize::try_from(end.x).expect("x") & 0xffff);
            SendMessageW(source, WM_LBUTTONDOWN, 1, (8 << 16) | 52);
            SendMessageW(source, WM_MOUSEMOVE, 1, location);
            assert_eq!(SendMessageW(source, LB_GETCOUNT, 0, 0), 1);
            let preview = child(root, "Static", Some("Review"), null_mut());
            assert_ne!(IsWindowVisible(preview), 0);
            SendMessageW(source, WM_LBUTTONUP, 0, location);
            assert_eq!(IsWindow(preview), 0);
            assert_eq!(SendMessageW(*target, LB_GETCOUNT, 0, 0), 1);
            assert_eq!(SendMessageW(source, LB_GETCOUNT, 0, 0), 0);
        }
        click(root, "List");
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

    pub fn inbox(title: &str) {
        let root = parent(title);
        click(root, "Settings");
        let wait = |label: &str| {
            let started = Instant::now();
            let name = wide(label);
            loop {
                // SAFETY: Only look up the fixture's own button using a terminated label.
                let button =
                    unsafe { FindWindowExW(root, null_mut(), w!("Button"), name.as_ptr()) };
                if !button.is_null() {
                    return button;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(6),
                    "missing {label}"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let focus = || focus(root);
        let appearance = wait("Appearance");
        let keyboard = wait("Keyboard shortcuts");
        let inbox = wait("Inbox");
        click(root, "Appearance");
        assert_eq!(focus(), appearance);
        assert_ne!(
            // SAFETY: Only send the key to the focused button owned by this fixture.
            unsafe { PostMessageW(appearance, WM_KEYDOWN, usize::from(VK_DOWN), 1) },
            0
        );
        let start = Instant::now();
        while focus() != keyboard {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "keyboard section focus"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        click(root, "Keyboard shortcuts");
        wait("Add shortcut");
        let mut bindings = null_mut();
        loop {
            bindings = child(root, "ListBox", None, bindings);
            // SAFETY: The list belongs to this fixture and receives only navigation keys.
            unsafe {
                if IsWindowVisible(bindings) != 0 && SendMessageW(bindings, LB_GETCOUNT, 0, 0) > 30
                {
                    SendMessageW(bindings, WM_KEYDOWN, usize::from(VK_HOME), 0);
                    SendMessageW(bindings, WM_KEYDOWN, usize::from(VK_RETURN), 0);
                    break;
                }
            }
        }
        wait("Record");
        let mut binding = null_mut();
        loop {
            binding = child(root, "Edit", None, binding);
            if value(binding) == "mod+k" {
                break;
            }
        }
        click(root, "Record");
        RECORD_VIEW.store(wait("Stop recording"), Ordering::Release);
        let start = Instant::now();
        while !SENT.swap(false, Ordering::AcqRel) {
            assert!(start.elapsed() < Duration::from_secs(5), "Ctrl+F6");
            std::thread::sleep(Duration::from_millis(10));
        }
        wait("Record");
        assert_eq!(value(binding), "mod+f6");
        click(root, "Cancel");
        wait("Add shortcut");
        println!("Win32 keyboard navigation, recording and cancellation passed");
        click(root, "Keyboard shortcuts");
        assert_ne!(
            // SAFETY: The fixture owns the keyboard settings button.
            unsafe { PostMessageW(keyboard, WM_KEYDOWN, usize::from(VK_DOWN), 1) },
            0
        );
        let start = Instant::now();
        while focus() != inbox {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "Inbox button focus"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut search = null_mut();
        loop {
            search = child(root, "Edit", None, search);
            // SAFETY: Only use a visible edit control belonging to this fixture.
            if unsafe { IsWindowVisible(search) } != 0 {
                break;
            }
        }
        assert_ne!(
            // SAFETY: The fixture owns the destination and receives only the slash character.
            unsafe { PostMessageW(inbox, WM_CHAR, usize::from(b'/'), 1) },
            0
        );
        let start = Instant::now();
        while focus() != search {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "settings search focus"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        type_text(search, "zzz");
        wait("Clear search");
        FIND_VIEW.store(search, Ordering::Release);
        let start = Instant::now();
        while !SENT.load(Ordering::Acquire) {
            assert!(
                start.elapsed() < Duration::from_secs(6),
                "Ctrl+F in Settings"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: The field belongs to this fixture. EM_GETSEL returns both offsets for this short value.
        assert_eq!(unsafe { SendMessageW(search, EM_GETSEL, 0, 0) }, 3 << 16);
        type_text(search, "gmail");
        // SAFETY: The field belongs to the test window and handles the key synchronously.
        unsafe {
            SendMessageW(search, WM_KEYDOWN, usize::from(VK_RETURN), 0);
        }
        println!("Win32 Settings search and Inbox selection passed");
        wait("Add account");
        let mut accounts = null_mut();
        loop {
            accounts = child(root, "ListBox", None, accounts);
            // SAFETY: Query a list belonging to this fixture without passing pointers.
            if unsafe {
                IsWindowVisible(accounts) != 0 && SendMessageW(accounts, LB_GETCOUNT, 0, 0) == 10
            } {
                break;
            }
        }
        // SAFETY: Send ordinary navigation keys to this fixture's account list.
        unsafe {
            SendMessageW(accounts, WM_KEYDOWN, usize::from(VK_HOME), 0);
            SendMessageW(accounts, WM_KEYDOWN, usize::from(VK_RETURN), 0);
        }
        let summary = "Bruhs with access: None";
        wait(summary);
        click(root, summary);
        let mut list = null_mut();
        loop {
            list = child(root, "ListBox", None, list);
            // SAFETY: The dialog hides the fixture's underlying thread list until it closes.
            if unsafe { IsWindowVisible(list) } != 0 {
                break;
            }
        }
        assert_eq!(focus(), list);
        let started = Instant::now();
        // SAFETY: The fixture list handles these keyboard and selection messages synchronously.
        unsafe {
            SendMessageW(list, WM_KEYDOWN, usize::from(VK_SPACE), 0);
            while SendMessageW(list, LB_GETCURSEL, 0, 0) != 1 {
                assert!(
                    started.elapsed() < Duration::from_secs(6),
                    "grant focus lost"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        assert_eq!(focus(), list);
        click(root, "Close");
        let granted = wait("Bruhs with access: ash");
        assert_eq!(focus(), granted);
        // SAFETY: Only close this fixture window.
        unsafe {
            PostMessageW(root, WM_CLOSE, 0, 0);
        }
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

    fn check_wrap(root: HWND, view: HWND, draft: HWND, text: &str) {
        let index = |s: &str| {
            text[..text.find(s).expect("long line")]
                .encode_utf16()
                .count()
        };
        let first = index("+fn changed");
        let last = index("THE_LINE_END");
        let end = isize::try_from(last + "THE_LINE_END".len()).expect("end offset");
        // SAFETY: Synchronous messages only to this fixture's Rich Edit.
        unsafe {
            let pos = |at| SendMessageW(view, EM_POSFROMCHAR, at, 0);
            let selection = || SendMessageW(view, EM_GETSEL, 0, 0);
            let gap = pos(index("12 unmodified lines")) & 0xffff;
            assert!(
                gap > (pos(first) & 0xffff) + 30,
                "Rich Edit divider starts at {gap}"
            );
            assert!(pos(last) >> 16 > pos(first) >> 16);
            SendMessageW(view, EM_SETSEL, last, end);
            let selected = selection();
            assert_eq!(selected >> 16, end);
            click(root, "Unwrap");
            assert_eq!(selection(), selected);
            assert_eq!(pos(last) >> 16, pos(first) >> 16);
            let mut rect = std::mem::zeroed();
            assert_ne!(GetClientRect(view, &mut rect), 0);
            let width = isize::try_from(rect.right).expect("client width");
            SendMessageW(view, WM_HSCROLL, usize::try_from(SB_LEFT).expect("left"), 0);
            let x = pos(last) & 0xffff;
            assert!(x > width, "unwrapped x={x}, width={width}");
            SendMessageW(
                view,
                WM_HSCROLL,
                usize::try_from(SB_RIGHT).expect("right"),
                0,
            );
            let x = pos(last) & 0xffff;
            assert!((0..width).contains(&x), "scrolled x={x}, width={width}");
            click(root, "Wrap");
            assert_eq!(selection(), selected);
            assert!(pos(last) >> 16 > pos(first) >> 16);
            assert_eq!(value(view).replace("\r\n", "\n"), text);
            click(root, "Unwrap");
            SendMessageW(
                view,
                EM_SETSEL,
                first,
                isize::try_from(first + 3).expect("selection"),
            );
            let original = selection();
            FIND_VIEW.store(view, Ordering::Release);
            let start = Instant::now();
            while !SENT.load(Ordering::Acquire) {
                assert!(start.elapsed() < Duration::from_secs(10), "Ctrl+F");
                std::thread::sleep(Duration::from_millis(10));
            }
            let query = child(root, "Edit", None, draft);
            type_chars(query, "the_line_end");
            assert_eq!(selection(), selected);
            let x = pos(last) & 0xffff;
            assert!((0..width).contains(&x), "match x={x}, width={width}");
            click(root, "×");
            assert_eq!(selection(), original);
            click(root, "Wrap");
            println!("Win32 diff find, UTF-16 selection and scrolling passed");
        }
        println!("Win32 diff wrap, selection and horizontal scroll passed");
    }

    fn check_columns(view: HWND, text: &str) {
        use windows_sys::Win32::Graphics::Gdi::*;
        // SAFETY: Render only this fixture's Rich Edit into a private bitmap.
        // The destination stays live through synchronous WM_PRINTCLIENT.
        unsafe {
            let pos = |row| SendMessageW(view, EM_POSFROMCHAR, row, 0);
            let x = pos(0) & 0xffff;
            assert!((80..150).contains(&x), "unexpected line number width {x}");
            let column = i32::try_from(x / 2).expect("column width");
            let screen = GetDC(view);
            let dc = CreateCompatibleDC(screen);
            let image = CreateCompatibleBitmap(screen, 2 * column, 400);
            ReleaseDC(view, screen);
            assert!(!image.is_null() && !dc.is_null());
            let old = SelectObject(dc, image);
            PatBlt(dc, 0, 0, 2 * column, 400, BLACKNESS);
            SendMessageW(view, WM_PRINTCLIENT, dc as usize, PRF_CLIENT as isize);
            let mut offset = 0;
            let mut edits = Vec::new();
            for row in text.lines() {
                let y = i32::try_from(pos(offset) >> 16).expect("row position");
                offset += row.encode_utf16().count() + 1;
                if !row.starts_with("-old")
                    && !row.starts_with("+historical")
                    && !row.starts_with("-fn original")
                    && !row.starts_with("+fn changed")
                {
                    continue;
                }
                let bottom = i32::try_from(pos(offset) >> 16).expect("row position");
                let ink = |edge| {
                    (y..bottom).any(|yy| {
                        (edge - 20..edge).any(|xx| {
                            let color = GetPixel(dc, xx, yy);
                            color != u32::MAX && color.to_le_bytes()[..3].iter().all(|c| *c > 75)
                        })
                    })
                };
                edits.push((ink(column), ink(2 * column)));
            }
            SelectObject(dc, old);
            DeleteObject(image);
            DeleteDC(dc);
            assert_eq!(
                edits,
                [(true, false), (false, true)],
                "Rich Edit number columns"
            );
        }
    }

    pub fn turn_diff(title: &str) {
        let root = parent(title);
        let filter = child(root, "Edit", None, null_mut());
        let draft = child(root, "Edit", None, filter);
        let threads = child(root, "ListBox", None, null_mut());
        type_chars(draft, "Review\r");
        let reply = child(root, "RICHEDIT50W", None, null_mut());
        let start = Instant::now();
        let code = super::chat::SELECTED_CODE;
        let index = |text: &str| {
            text[..text.find(code).expect("selected code")]
                .encode_utf16()
                .count()
        };
        loop {
            let text = value(reply).replace("\r\n", "\n");
            // SAFETY: Synchronous selection messages to our own Rich Edit.
            unsafe {
                if text.contains("Tail Done") {
                    let at = index(&text);
                    let selected =
                        usize::try_from(SendMessageW(reply, EM_GETSEL, 0, 0)).expect("selection");
                    assert_eq!((selected & 0xffff, selected >> 16), (at, at + code.len()));
                    println!("Win32 code selection survived edit output and completion");
                    break;
                }
                if text.contains(code) && text.contains("Editing") {
                    if let Some(wake) = super::chat::pending_edit() {
                        assert!(!text.contains("Open diff"));
                        let at = index(&text);
                        SendMessageW(
                            reply,
                            EM_SETSEL,
                            at,
                            (at + code.len()).try_into().expect("code offset"),
                        );
                        wake.wake();
                    }
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "waiting for recorded edit"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        type_chars(draft, "keep 🍊");
        let link = |label: &str, drag: bool| {
            let doc = value(reply).replace("\r\n", "\n");
            let at = doc[..doc.rfind(label).expect("inline action")]
                .encode_utf16()
                .count();
            // SAFETY: Synchronous mouse input on our private read-only document.
            unsafe {
                let pos = SendMessageW(reply, EM_POSFROMCHAR, at, 0) + (2 << 16) + 1;
                SendMessageW(reply, WM_LBUTTONDOWN, 1, pos);
                SendMessageW(reply, WM_LBUTTONUP, 0, if drag { 0 } else { pos });
            }
        };
        link("changed file", true);
        assert!(value(reply).contains("⌄"));
        link("file  +", false);
        assert!(value(reply).contains("›"));
        link("changed file", false);
        assert!(value(reply).contains("⌄"));
        link("Open diff", false);
        for step in 0..3 {
            let git = step == 1;
            let start = Instant::now();
            let text = loop {
                // SAFETY: Only inspect direct children in the private test process.
                let view =
                    unsafe { FindWindowExW(root, reply, w!("RICHEDIT50W"), std::ptr::null()) };
                if !view.is_null() {
                    let text = value(view);
                    if !text.is_empty() {
                        let doc = text.replace("\r\n", "\n");
                        assert!(
                            doc.contains(if git {
                                "-fn original()"
                            } else {
                                "-old\n+historical"
                            }),
                            "{text:?}"
                        );
                        check_columns(view, &doc);
                        if git {
                            super::chat::check_git_review(&doc);
                            check_wrap(root, view, draft, &doc);
                        }
                        break text;
                    }
                }
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "missing patch {step}"
                );
                std::thread::sleep(Duration::from_millis(20));
            };
            assert_eq!(text.contains("+historical 🍊"), !git, "{text}");
            assert_eq!(text.contains("+fn changed()"), git, "{text}");
            let files = child(root, "ListBox", None, threads);
            if step == 0 {
                click(root, "Code");
                let press = |start: isize, end: isize| {
                    // SAFETY: Use client coordinates in the fixture's only file row.
                    unsafe {
                        SendMessageW(files, WM_LBUTTONDOWN, 1, (4 << 16) | start);
                        SendMessageW(files, WM_LBUTTONUP, 0, (4 << 16) | end);
                    }
                };
                let key = |code| {
                    // SAFETY: Send keyboard input only to the fixture's single file.
                    unsafe {
                        assert_eq!(SendMessageW(files, LB_GETCOUNT, 0, 0), 1);
                        SendMessageW(files, WM_KEYDOWN, usize::from(code), 0);
                    }
                };
                press(120, 4);
                child(root, "Static", Some("0 of 1 viewed"), null_mut());
                child(root, "Button", Some("Collapse all"), null_mut());
                press(120, 120);
                child(root, "Static", Some("0 of 1 viewed"), null_mut());
                child(root, "Button", Some("Expand all"), null_mut());
                key(VK_RETURN);
                child(root, "Button", Some("Collapse all"), null_mut());
                press(4, 4);
                child(root, "Static", Some("1 of 1 viewed"), null_mut());
                child(root, "Button", Some("Expand all"), null_mut());
                key(VK_SPACE);
                child(root, "Static", Some("0 of 1 viewed"), null_mut());
                child(root, "Button", Some("Collapse all"), null_mut());
                click(root, "All");
                println!("Win32 review filters, marking and folding passed");
            }
            if step < 2 {
                click(root, "Open");
                let wait_child = |class: &str, label: Option<&str>, after: HWND| {
                    let class_name = wide(class);
                    let name = label.map(wide);
                    let start = Instant::now();
                    loop {
                        // SAFETY: Poll only direct children of our own fixture.
                        let handle = unsafe {
                            FindWindowExW(
                                root,
                                after,
                                class_name.as_ptr(),
                                name.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
                            )
                        };
                        if !handle.is_null() {
                            break handle;
                        }
                        assert!(
                            start.elapsed() < Duration::from_secs(10),
                            "waiting for {class} {label:?}"
                        );
                        std::thread::sleep(Duration::from_millis(20));
                    }
                };
                if !git {
                    wait_child("Static", Some("Open with…"), null_mut());
                    let choices = wait_child("ListBox", None, files);
                    // SAFETY: This list contains only the fixture editor.
                    unsafe {
                        assert_eq!(SendMessageW(choices, LB_GETCOUNT, 0, 0), 1);
                        SendMessageW(choices, WM_KEYDOWN, usize::from(VK_RETURN), 0);
                    }
                }
                let message = if git {
                    "Opened in fixture Git"
                } else {
                    "Opened in fixture turn"
                };
                wait_child("Static", Some(message), null_mut());
                println!("Win32 editor intent passed, {message}");
                click(
                    root,
                    if git {
                        "Uncommitted, 1 file"
                    } else {
                        "Turn: Review"
                    },
                );
                let scopes = child(root, "ListBox", None, files);
                // SAFETY: Route arrow and Return only to the fixture's list.
                unsafe {
                    assert_eq!(SendMessageW(scopes, LB_GETCOUNT, 0, 0), 2);
                    assert_eq!(SendMessageW(scopes, LB_GETCURSEL, 0, 0), isize::from(!git));
                    let key = if git { VK_DOWN } else { VK_UP };
                    SendMessageW(scopes, WM_KEYDOWN, usize::from(key), 0);
                    SendMessageW(scopes, WM_KEYDOWN, usize::from(VK_RETURN), 0);
                }
            }
        }
        click(root, "Close panel");
        assert_eq!(value(draft), "keep 🍊");
        println!("Win32 recorded turn, working tree and draft passed");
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
    pub fn check(title: &str) {
        let root = parent(title);
        let start = Instant::now();
        while !SENT.load(Ordering::Acquire) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "shortcut timed out"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        child(
            root,
            "Static",
            Some("Saved thread 100: café 👩🏽‍💻"),
            null_mut(),
        );
        let list = child(root, "ListBox", None, null_mut());
        let filter = child(root, "Edit", None, null_mut());
        let draft = || child(root, "Edit", None, filter);
        // SAFETY: This list belongs to this process and LB_GETCOUNT takes no pointers.
        let count = || unsafe { SendMessageW(list, LB_GETCOUNT, 0, 0) };
        assert_eq!(count(), 514);
        click(root, "Command palette");
        let query = child(root, "Edit", None, draft());
        type_text(query, "pin thread");
        // SAFETY: Activate the only result and inspect our own list selection.
        unsafe {
            SendMessageW(query, WM_KEYDOWN, 13, 0);
            assert_eq!(SendMessageW(list, LB_GETCURSEL, 0, 0), 127);
        }
        click(root, "Undo");
        // SAFETY: Read the restored selection from our list box.
        unsafe {
            assert_eq!(SendMessageW(list, LB_GETCURSEL, 0, 0), 1);
        }
        println!("Win32 unpin and undo kept the same active thread");
        click(root, "Previous thread");
        click(root, "Previous thread");
        // SAFETY: Both messages read integer state from our list box.
        unsafe {
            assert_eq!(SendMessageW(list, LB_GETCURSEL, 0, 0), 513);
            assert_eq!(SendMessageW(list, LB_GETTOPINDEX, 0, 0), 0);
        }
        click(root, "Next thread");
        click(root, "Next thread");
        fold(root, list, "Settled");
        assert_eq!(count(), 386);
        for operation in ["settle", "snooze", "archive"] {
            let snooze = operation == "snooze";
            if snooze {
                fold(root, list, "Snoozed");
                assert_eq!(count(), 258);
            }
            // SAFETY: The handles belong to the test window. The list remains
            // mounted until the worker closes it at the end of this check.
            unsafe {
                let mut rect = windows_sys::Win32::Foundation::RECT::default();
                assert_ne!(GetWindowRect(list, &mut rect), 0);
                let x = i16::try_from(rect.left + 10)
                    .expect("screen x")
                    .cast_unsigned();
                let y = i16::try_from(rect.top + 8)
                    .expect("screen y")
                    .cast_unsigned();
                let point = (u32::from(x) | (u32::from(y) << 16)).cast_signed() as isize;
                assert_ne!(PostMessageW(list, WM_CONTEXTMENU, list as usize, point), 0);
                let keys: &[u16] = if operation == "archive" {
                    &[VK_END, VK_RETURN]
                } else if snooze {
                    &[VK_END, VK_UP, VK_UP, VK_RETURN]
                } else {
                    &[VK_END, VK_UP, VK_UP, VK_UP, VK_RETURN]
                };
                for &key in keys {
                    assert_ne!(PostMessageW(list, WM_KEYDOWN, usize::from(key), 1), 0);
                }
            }
            let start = Instant::now();
            if snooze {
                // SAFETY: The dialog covers our own list. Find its second list,
                // then choose the highlighted hour without sending system-wide keys.
                unsafe {
                    let options = loop {
                        let options =
                            FindWindowExW(root, list, wide("ListBox").as_ptr(), std::ptr::null());
                        if !options.is_null() && SendMessageW(options, LB_GETCOUNT, 0, 0) == 5 {
                            break options;
                        }
                        assert!(
                            start.elapsed() < Duration::from_secs(5),
                            "missing wake times"
                        );
                        std::thread::sleep(Duration::from_millis(10));
                    };
                    assert_eq!(SendMessageW(options, LB_GETCURSEL, 0, 0), 0);
                    SendMessageW(options, WM_KEYDOWN, usize::from(VK_RETURN), 0);
                }
            }
            while count() != if snooze { 257 } else { 385 } {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "context menu action timed out"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            // SAFETY: Read the selected row of this process's list box.
            assert_eq!(unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) }, 0);
            child(
                root,
                "Static",
                Some("Saved thread 100: café 👩🏽‍💻"),
                null_mut(),
            );
            if operation == "archive" {
                click(root, "Settings");
                click(root, "Archive");
                let open = || {
                    let archived = child(root, "ListBox", None, list);
                    // SAFETY: The fixture owns this list. The messages use integer parameters only.
                    unsafe {
                        assert_eq!(SendMessageW(archived, LB_GETCOUNT, 0, 0), 1);
                        SendMessageW(archived, WM_KEYDOWN, usize::from(VK_DOWN), 0);
                        SendMessageW(archived, WM_KEYDOWN, usize::from(VK_RETURN), 0);
                    }
                };
                open();
                click(root, "Delete archived thread");
                click(root, "Cancel");
                open();
                click(root, "Restore");
                click(root, "Close");
                assert_eq!(count(), 386);
                println!("Win32 archived, canceled deletion and restored a thread");
                continue;
            }
            click(root, "Undo");
            if snooze {
                assert_eq!(count(), 258);
                fold(root, list, "Snoozed");
                println!("Win32 context menu snoozed another row and restored it");
            } else {
                println!("Win32 context menu settled another row and restored it");
            }
            assert_eq!(count(), 386);
        }
        // SAFETY: This is the selected row of the same test window.
        unsafe {
            SendMessageW(list, WM_KEYDOWN, usize::from(VK_F2), 0);
        }
        let title = child(root, "Edit", None, draft());
        let old = value(title);
        assert_eq!(old, "Saved thread 100: café 👩🏽‍💻");
        let (mut start, mut end) = (0u32, 0u32);
        // SAFETY: Both outputs remain live for the synchronous read.
        unsafe {
            SendMessageW(
                title,
                EM_GETSEL,
                (&raw mut start) as usize,
                (&raw mut end) as isize,
            );
        }
        assert_eq!((start, end as usize), (0, old.encode_utf16().count()));
        type_text(title, "  Renamed 🍊  ");
        // SAFETY: Return commits via the real edit subclass.
        unsafe {
            SendMessageW(title, WM_KEYDOWN, usize::from(VK_RETURN), 0);
        }
        child(root, "Static", Some("Renamed 🍊"), null_mut());
        println!("Win32 F2 and Return updated the active thread title");
        type_text(filter, "no-native-title-matches-this-query");
        assert_eq!(count(), 0);
        let missing = child(root, "Static", Some("No threads match."), null_mut());
        // SAFETY: Read the static control type of our own window's label.
        let style = unsafe { GetWindowLongW(missing, GWL_STYLE) }.cast_unsigned();
        assert_eq!(style & SS_TYPEMASK, SS_CENTER);
        type_text(filter, "101: CAFÉ");
        assert_eq!(count(), 1);
        // SAFETY: Read the selection from our list box.
        assert_eq!(unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) }, -1);
        // SAFETY: Only local key and selection messages on our own controls.
        unsafe {
            SendMessageW(filter, WM_KEYDOWN, 13, 0);
        }
        child(
            root,
            "Static",
            Some("Saved thread 101: café 👩🏽‍💻"),
            null_mut(),
        );
        type_text(draft(), "- Test 🍊 日本語");
        let end = value(draft()).encode_utf16().count();
        // SAFETY: Select the end of this edit and request a line break.
        unsafe {
            SendMessageW(
                draft(),
                EM_SETSEL,
                end,
                isize::try_from(end).expect("caret offset"),
            );
            SendMessageW(draft(), WM_CHAR, 13, 0);
        }
        assert_eq!(value(draft()), "- Test 🍊 日本語\r\n- ");
        let original = draft();
        click(root, "Sonnet 4.6");
        let model_query = child(root, "Edit", None, original);
        type_text(model_query, "openai 5.4");
        // SAFETY: Deliver Return to the local model picker.
        unsafe {
            SendMessageW(model_query, WM_KEYDOWN, 13, 0);
        }
        click(root, "Done");
        child(root, "Button", Some("GPT-5.4"), null_mut());
        click(root, "Low");
        click(root, "Done");
        assert_eq!(value(original), "- Test 🍊 日本語\r\n- ");
        click(root, "Add project");
        child(root, "Static", Some("Choose project folder"), null_mut());
        click(root, "Cancel");
        assert_eq!(draft(), original);
        assert_eq!(value(original), "- Test 🍊 日本語\r\n- ");
        click(root, "Command palette");
        child(root, "Static", Some("Command palette"), null_mut());
        click(root, "Close");
        assert_eq!(draft(), original);
        assert_eq!(value(original), "- Test 🍊 日本語\r\n- ");
        type_text(filter, "");
        fold(root, list, "Settled");
        assert_eq!(count(), 514);
        click(root, "Next thread");
        assert_eq!(value(draft()), "");
        click(root, "Previous thread");
        assert_eq!(value(draft()), "- Test 🍊 日本語\r\n- ");
        let reply = child(root, "RICHEDIT50W", None, null_mut());
        assert!(value(reply).contains("with Markdown, café and 日本語."));
        click(root, "Saved prompts (0)");
        click(root, "Save current prompt");
        assert_eq!(value(draft()), "- Test 🍊 日本語\r\n- ");
        // SAFETY: Select and type into our local multiline editor. WM_SETTEXT
        // alone does not notify the parent of edits for a multiline control.
        unsafe {
            SendMessageW(draft(), EM_SETSEL, 0, -1);
            for byte in b"First" {
                SendMessageW(draft(), WM_CHAR, usize::from(*byte), 0);
            }
        }
        assert_eq!(value(draft()), "First");
        click(root, "Saved prompts (1)");
        click(root, "Save current prompt");
        click(root, "Hide sidebar");
        click(root, "Saved prompts (2)");
        let prompts = child(root, "ListBox", None, null_mut());
        // SAFETY: Only the local prompt list is mounted in this test window.
        unsafe {
            assert_eq!(SendMessageW(prompts, LB_GETCOUNT, 0, 0), 2);
            SendMessageW(prompts, WM_KEYDOWN, usize::from(VK_DOWN), 0);
            assert_eq!(SendMessageW(prompts, LB_GETCURSEL, 0, 0), 1);
            assert_eq!(value(child(root, "Edit", None, null_mut())), "First");
            SendMessageW(prompts, WM_KEYDOWN, 13, 0);
        }
        let restored_draft = child(root, "Edit", None, null_mut());
        assert_eq!(value(restored_draft), "First\r\n- Test 🍊 日本語\r\n- ");
        click(root, "Show sidebar");
        let restored = child(root, "ListBox", None, null_mut());
        // SAFETY: Set and query the selection in the same test window.
        unsafe {
            SendMessageW(restored_draft, EM_SETSEL, 14, 16);
        }
        click(root, "Chat");
        let apps = child(root, "ListBox", None, restored);
        // SAFETY: Navigate the transient Apps list owned by this window.
        unsafe {
            assert_eq!(SendMessageW(apps, LB_GETCOUNT, 0, 0), 4);
            SendMessageW(apps, WM_KEYDOWN, usize::from(VK_DOWN), 0);
            SendMessageW(apps, WM_KEYDOWN, 13, 0);
            assert_eq!(IsWindowVisible(restored_draft), 0);
        }
        click(root, "Choose project folder…");
        click(root, "Cancel");
        let new_task = |name: &str| {
            click(root, "+ New task");
            // SAFETY: Query only the thread owning this fixture's window.
            let title = unsafe {
                let mut focus = GUITHREADINFO {
                    cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).expect("size"),
                    ..Default::default()
                };
                let thread = GetWindowThreadProcessId(root, null_mut());
                assert_ne!(thread, 0);
                assert_ne!(GetGUIThreadInfo(thread, &mut focus), 0);
                assert_eq!(GetParent(focus.hwndFocus), root);
                focus.hwndFocus
            };
            type_text(title, name);
            // SAFETY: Submit through the fixture's focused title field.
            unsafe {
                SendMessageW(title, WM_KEYDOWN, usize::from(VK_RETURN), 0);
            }
        };
        new_task("Review");
        drag_board_task(root);
        let tasks = child(root, "ListBox", None, null_mut());
        // SAFETY: The fixture has one task and no projects.
        unsafe {
            assert_eq!(SendMessageW(tasks, LB_GETCOUNT, 0, 0), 1);
            SendMessageW(tasks, WM_KEYDOWN, usize::from(VK_DOWN), 0);
            SendMessageW(tasks, WM_KEYDOWN, 13, 0);
        }
        let mut field = null_mut();
        let mut values = Vec::new();
        loop {
            // SAFETY: Enumerate only edit fields in the synthetic window.
            field = unsafe { FindWindowExW(root, field, w!("Edit"), std::ptr::null()) };
            assert!(!field.is_null(), "expected task title in {values:?}");
            let text = value(field);
            if text == "Review" {
                break;
            }
            values.push(text);
        }
        type_text(field, "Edited 🍊");
        click(root, "Task due date");
        click(root, "Next");
        click(root, "12");
        child(root, "Button", Some("Task due date"), null_mut());
        click(root, "High");
        click(root, "In Progress");
        assert_eq!(value(field), "Edited 🍊");
        click(root, "Delete task");
        child(
            root,
            "Static",
            Some("Delete task \"Edited 🍊\"?"),
            null_mut(),
        );
        click(root, "Cancel");
        click(root, "Close");
        new_task("Write the brief");
        click(root, "New project");
        click(root, "Chat");
        let restored = child(root, "ListBox", None, null_mut());
        click(root, "Chat");
        let apps = child(root, "ListBox", None, restored);
        // SAFETY: Navigate to Agenda in this fixture window.
        unsafe {
            SendMessageW(apps, WM_KEYDOWN, usize::from(VK_UP), 0);
            assert_eq!(
                SendMessageW(apps, LB_GETCURSEL, 0, 0),
                3,
                "Apps should wrap to Meetings"
            );
            SendMessageW(apps, WM_KEYDOWN, usize::from(VK_UP), 0);
            assert_eq!(SendMessageW(apps, LB_GETCURSEL, 0, 0), 2);
            SendMessageW(apps, WM_KEYDOWN, 13, 0);
        }
        click(root, "Plan my day");
        child(root, "Button", Some("Apply plan"), null_mut());
        click(root, "Cancel");
        let slot = scroll_hours(root);
        let hour = value(slot);
        // SAFETY: The slot and Create button are our fixture's own controls.
        unsafe {
            SendMessageW(slot, BM_CLICK, 0, 0);
            assert_eq!(
                IsWindowEnabled(child(root, "Button", Some("Create"), null_mut())),
                0
            );
        }
        click(root, "More options");
        click(root, "Cancel");
        let slot = child(root, "Button", Some(&hour), null_mut());
        // SAFETY: All messages go to our fixture's slot in client pixels.
        unsafe {
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(GetClientRect(slot, &mut rect), 0);
            let y = isize::try_from((rect.bottom + 1) * 3 / 2).expect("range height");
            SendMessageW(slot, WM_LBUTTONDOWN, 1, (4 << 16) | 10);
            SendMessageW(slot, WM_MOUSEMOVE, 1, (y << 16) | 10);
            SendMessageW(slot, WM_LBUTTONUP, 0, (y << 16) | 10);
        }
        click(root, "More options");
        check_times(root, "T00:00", "T01:30");
        click(root, "Cancel");
        let source = child(root, "Button", Some("Write the brief"), null_mut());
        let target = child(root, "Button", Some(&hour), null_mut());
        // SAFETY: Route the fixture task into its own calendar slot.
        unsafe {
            use windows_sys::Win32::{
                Foundation::{POINT, RECT},
                Graphics::Gdi::ScreenToClient,
            };
            let mut rect = RECT::default();
            assert_ne!(GetWindowRect(target, &mut rect), 0);
            let mut end = POINT {
                x: rect.left + 12,
                y: rect.top + 2,
            };
            assert_ne!(ScreenToClient(source, &raw mut end), 0);
            let point = (isize::try_from(end.y).expect("drop y coordinate") << 16)
                | (isize::try_from(end.x).expect("drop x coordinate") & 0xffff);
            SendMessageW(source, WM_LBUTTONDOWN, 1, (6 << 16) | 12);
            SendMessageW(source, WM_MOUSEMOVE, 1, point);
            SendMessageW(source, WM_LBUTTONUP, 0, point);
        }
        let block = || child(root, "Button", Some("Focus: Write the brief"), null_mut());
        // SAFETY: The fixture owns this window. Reacquire its event button
        // after each drop because committing replaces the original control.
        unsafe {
            let mut rect = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(GetWindowRect(block(), &mut rect), 0);
            let top = rect.top;
            let hour = rect.bottom - top + 1;
            for (from, to) in [(6, 6 + hour), (hour - 4, 3 * hour / 2)] {
                let source = block();
                let point = |y| (isize::try_from(y).expect("event drag coordinate") << 16) | 12;
                SendMessageW(source, WM_LBUTTONDOWN, 1, point(from));
                SendMessageW(source, WM_MOUSEMOVE, 1, point(to));
                SendMessageW(source, WM_LBUTTONUP, 0, point(to));
                assert_ne!(GetWindowRect(block(), &mut rect), 0);
                assert_eq!(rect.top, top + hour);
            }
            assert_eq!(rect.bottom - rect.top, 3 * hour / 2 - 1);
        }
        click(root, "Focus: Write the brief");
        check_times(root, "T01:00", "T02:30");
        click(root, "Cancel");
        println!("Win32 calendar range, task drop, move and resize passed");
        click(root, "Connect Google Calendar");
        child(
            root,
            "Static",
            Some("Account connections are unavailable in this window."),
            null_mut(),
        );
        click(root, "Close");
        let connect = child(root, "Button", Some("Connect Google Calendar"), null_mut());
        let mut info = GUITHREADINFO {
            cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).expect("size"),
            ..Default::default()
        };
        // SAFETY: The fixture window is live and info is initialized with the required size.
        unsafe {
            assert_ne!(
                GetGUIThreadInfo(GetWindowThreadProcessId(root, null_mut()), &mut info),
                0
            );
        }
        assert_eq!(info.hwndFocus, connect);
        println!("Win32 Calendar Inbox focus passed");
        click(root, "Month");
        let planning = child(root, "Button", Some("Planning"), null_mut());
        click(root, "Planning");
        click(root, "Start +30m");
        click(root, "Protected");
        assert_eq!(value(planning), "Unscheduled tasks");
        // SAFETY: This is still the fixture's mounted Planning button.
        unsafe {
            SendMessageW(planning, BM_CLICK, 0, 0);
        }
        let task = child(root, "Button", Some("Edited 🍊"), null_mut());
        // SAFETY: Read only the bounds of controls in the fixture window
        // and send one synchronous click to the matching row.
        unsafe {
            let mut row = windows_sys::Win32::Foundation::RECT::default();
            assert_ne!(GetWindowRect(task, &mut row), 0);
            let mut find = null_mut();
            loop {
                find = child(root, "Button", Some("Find time"), find);
                let mut bounds = windows_sys::Win32::Foundation::RECT::default();
                assert_ne!(GetWindowRect(find, &mut bounds), 0);
                if IsWindowVisible(find) != 0 && bounds.top < row.bottom && bounds.bottom > row.top
                {
                    assert_ne!(IsWindowEnabled(find), 0);
                    SendMessageW(find, BM_CLICK, 0, 0);
                    break;
                }
            }
        }
        child(
            root,
            "Static",
            Some("Every open task has time on the calendar."),
            null_mut(),
        );
        click(root, "Week");
        click(root, "Scheduling links");
        // SAFETY: Only inspect the focus of the window owned by this test.
        let link = unsafe {
            let mut info = GUITHREADINFO {
                cbSize: u32::try_from(std::mem::size_of::<GUITHREADINFO>()).expect("size"),
                ..Default::default()
            };
            assert_ne!(
                GetGUIThreadInfo(GetWindowThreadProcessId(root, null_mut()), &mut info),
                0
            );
            assert_eq!(GetParent(info.hwndFocus), root);
            info.hwndFocus
        };
        type_text(link, "Local demo");
        click(root, "Create link");
        let mut links = null_mut();
        loop {
            links = child(root, "ListBox", None, links);
            // SAFETY: This standard list belongs to this process. The
            // terminated search string remains alive for the synchronous call.
            let found = unsafe {
                SendMessageW(
                    links,
                    windows_sys::Win32::UI::WindowsAndMessaging::LB_FINDSTRING,
                    usize::MAX,
                    w!("Local demo, 30 min") as isize,
                )
            };
            if found == 0 {
                break;
            }
        }
        // SAFETY: Select the first synthetic link in this test window.
        unsafe {
            SendMessageW(links, WM_KEYDOWN, usize::from(VK_DOWN), 0);
            SendMessageW(links, WM_KEYDOWN, 13, 0);
        }
        click(root, "← Back to calendar");
        click(root, "Meetings");
        click(root, "New note");
        click(root, "Cancel");
        click(root, "Chat");
        // SAFETY: The draft must be visible again with the emoji selected.
        unsafe {
            assert_ne!(IsWindowVisible(restored_draft), 0);
            assert_eq!(
                SendMessageW(restored_draft, EM_GETSEL, 0, 0),
                14 | (16 << 16)
            );
        }
        let restored = child(root, "ListBox", None, null_mut());
        // SAFETY: Verify the remounted list in this fixture window.
        unsafe {
            assert_eq!(SendMessageW(restored, LB_GETCOUNT, 0, 0), 514);
        }
        click(root, "Chat");
        let apps = child(root, "ListBox", None, restored);
        // SAFETY: Navigate our fixture window's Apps list to Agenda.
        unsafe {
            SendMessageW(apps, WM_KEYDOWN, usize::from(VK_UP), 0);
            SendMessageW(apps, WM_KEYDOWN, usize::from(VK_UP), 0);
            SendMessageW(apps, WM_KEYDOWN, 13, 0);
        }
        click(root, "Ask agent to plan");
        assert!(value(restored_draft).starts_with("Help me plan"));
        // SAFETY: Verify the insertion point in our own draft, then close this window.
        unsafe {
            let units = SendMessageW(
                restored_draft,
                windows_sys::Win32::UI::WindowsAndMessaging::WM_GETTEXTLENGTH,
                0,
                0,
            );
            assert_eq!(
                SendMessageW(restored_draft, EM_GETSEL, 0, 0),
                units | (units << 16),
                "planning draft caret"
            );
            PostMessageW(root, WM_CLOSE, 0, 0);
        }
    }
}
