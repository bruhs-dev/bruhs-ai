use super::*;

pub fn inbox(title: &str) {
    let root = parent(title);
    click(root, "Settings");
    let wait = |label: &str| {
        let started = Instant::now();
        let name = wide(label);
        loop {
            // SAFETY: Only look up the fixture's own button using a terminated label.
            let button = unsafe { FindWindowExW(root, null_mut(), w!("Button"), name.as_ptr()) };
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
            if IsWindowVisible(bindings) != 0 && SendMessageW(bindings, LB_GETCOUNT, 0, 0) > 30 {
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
