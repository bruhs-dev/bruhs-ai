use super::*;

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
    let code = crate::chat::SELECTED_CODE;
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
                if let Some(wake) = crate::chat::pending_edit() {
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
            let view = unsafe { FindWindowExW(root, reply, w!("RICHEDIT50W"), std::ptr::null()) };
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
                        crate::chat::check_git_review(&doc);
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
