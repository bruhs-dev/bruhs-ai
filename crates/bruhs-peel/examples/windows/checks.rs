use super::*;

fn hour_slot(root: HWND, labels: [&str; 2]) -> HWND {
    let mut item = null_mut();
    loop {
        item = child(root, "Button", None, item);
        let name = value(item);
        if name.starts_with("Create event on ") && labels.iter().any(|hour| name.ends_with(hour)) {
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
            if IsWindowVisible(find) != 0 && bounds.top < row.bottom && bounds.bottom > row.top {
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
