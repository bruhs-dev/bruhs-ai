use super::*;

pub fn inbox(captures: Option<std::path::PathBuf>) -> std::io::Result<()> {
    let model = crate::chat::inbox()?;
    crate::mac::schedule_driver(captures.is_some(), move || inbox_step(0, captures));
    peel::run("Peel checks", 1280, 900, model)
}

fn fill_editor(editor: &NSTextView, value: &str) {
    // SAFETY: This empty fixture editor is on the main thread.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str(value), NSRange::new(0, 0));
    }
}

fn inbox_step(step: usize, captures: Option<std::path::PathBuf>) {
    let delay = DispatchTime::try_from(std::time::Duration::from_millis(150)).expect("Inbox delay");
    DispatchQueue::main()
        .after(delay, move || {
            let ok = std::panic::catch_unwind(|| {
                let window = test_window();
                let save = |name: &str| {
                    if let Some(folder) = &captures {
                        crate::mac::save_window(&window, &folder.join(name));
                    }
                };
                match step {
                    0 => {
                        assert!(crate::mac::shortcut(&window, ",", 43, false));
                        press(&window, "settings-inbox");
                    }
                    1 => {
                        let rows = |key| {
                            let table = control(&window, key)
                                .downcast::<objc2_app_kit::NSTableView>()
                                .expect("list");
                            assert!(table.frame().size.height >= 30., "{key} clipped");
                            table
                        };
                        let warning = control(&window, "inbox-error")
                            .downcast::<NSTextField>()
                            .expect("calendar warning");
                        assert!(warning.stringValue().to_string().contains("out of date"));
                        assert!(warning.frame().size.height >= warning.fittingSize().height);
                        let overview = rows("inbox-overview");
                        assert_eq!(overview.numberOfRows(), 10);
                        let check = |row| overview.viewAtColumn_row_makeIfNecessary(0, row, true)
                            .expect("visible account row").subviews().iter()
                            .find_map(|v| v.downcast::<objc2_app_kit::NSButton>().ok())
                            .expect("account checkbox");
                        let status = overview.viewAtColumn_row_makeIfNecessary(0, 8, true)
                            .expect("visible calendar row").subviews().objectAtIndex(2)
                            .downcast::<NSTextField>().expect("calendar status field");
                        let visible = overview.visibleRect();
                        let last = overview.rectOfRow(9);
                        assert!(
                            visible.origin.y + visible.size.height >= last.origin.y + last.size.height
                                && status.frame().size.width >= status.intrinsicContentSize().width,
                            "clipped overview: {visible:?} {last:?} {:?} {:?}",
                            status.frame(), status.intrinsicContentSize()
                        );
                        let mail = check(1);
                        let calendar = check(8);
                        let name = |button: &objc2_app_kit::NSButton| {
                            objc2_app_kit::NSAccessibility::accessibilityLabel(button)
                                .expect("account checkbox accessibility label").to_string()
                        };
                        assert_eq!(name(&mail), "Mail: a@example.test");
                        assert_eq!(name(&calendar), "Calendar: b@example.test");
                        assert_eq!(name(&check(9)), "b: b@example.test");
                        assert_eq!(calendar.frame().size.width, 36.);
                        assert_eq!(calendar.state(), objc2_app_kit::NSControlStateValueOn);
                        assert!(calendar.frame().origin.x > overview.bounds().size.width / 2.);
                        assert!(check(9).frame().origin.x < 100.);
                        assert!(window.makeFirstResponder(Some(&overview)));
                        overview.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(2), false);
                        enter(&window);
                        let expanded = rows("inbox-overview");
                        assert_eq!(expanded.numberOfRows(), 12);
                        assert_eq!(expanded.selectedRow(), 2);
                        assert_eq!(name(&check(3)), "ash: a@example.test");
                        assert!(window.firstResponder().as_deref() == Some(&*expanded));
                        enter(&window);
                        let overview = rows("inbox-overview");
                        assert_eq!(overview.numberOfRows(), 10);
                        assert_eq!(overview.selectedRow(), 2);
                        overview.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(0), false);
                        send_key(&window, "\u{f729}", 115, Mod::Function);
                        enter(&window);
                        println!("AppKit grouped accounts, native switches and accessibility labels passed");
                        let accounts = rows("inbox-accounts");
                        assert_eq!(accounts.numberOfRows(), 2);
                        let visible = accounts.visibleRect();
                        let second = accounts.rectOfRow(1);
                        assert!(
                            visible.origin.y <= accounts.rectOfRow(0).origin.y
                                && visible.origin.y + visible.size.height
                                    >= second.origin.y + second.size.height,
                            "account rows clipped with sync warning: {visible:?}, {second:?}"
                        );
                        let calendars = rows("inbox-calendars");
                        assert_eq!(calendars.numberOfRows(), 1);
                        let height = calendars.rowHeight();
                        assert!(window.makeFirstResponder(Some(&accounts)));
                        send_key(&window, "\u{f701}", 125, Mod::Function);
                        enter(&window);
                        let address = control(&window, "inbox-address")
                            .downcast::<NSTextField>()
                            .expect("address");
                        assert_eq!(address.stringValue().to_string(), "b@example.test");
                        press(&window, "inbox-access");
                        let list = control(&window, "inbox-bruhs")
                            .downcast::<objc2_app_kit::NSTableView>()
                            .expect("mailbox access control");
                        assert_eq!(list.numberOfRows(), 2);
                        assert_eq!(list.rowHeight(), height, "inconsistent checkbox rows");
                        assert!(window.firstResponder().as_deref() == Some(&*list));
                        send_key(&window, " ", 49, Mod::empty());
                    }
                    2 => {
                        let list = control(&window, "inbox-bruhs")
                            .downcast::<objc2_app_kit::NSTableView>()
                            .expect("mailbox access control");
                        assert!(window.firstResponder().as_deref() == Some(&*list));
                        assert_eq!(list.selectedRow(), 1);
                        let checkbox = list
                            .viewAtColumn_row_makeIfNecessary(0, 1, true)
                            .expect("agent row")
                            .subviews()
                            .iter()
                            .find_map(|v| v.downcast::<objc2_app_kit::NSButton>().ok())
                            .expect("access checkbox");
                        assert_eq!(checkbox.state(), objc2_app_kit::NSControlStateValueOn);
                        assert_eq!(
                            objc2_app_kit::NSAccessibility::accessibilityLabel(&*checkbox)
                                .expect("access label")
                                .to_string(),
                            "ash"
                        );
                        press(&window, "settings-close");
                        let summary = control(&window, "inbox-access")
                            .downcast::<objc2_app_kit::NSButton>()
                            .expect("mailbox access control");
                        assert!(window.firstResponder().as_deref() == Some(&*summary));
                        assert_eq!(summary.title().to_string(), "Bruhs with access: ash");
                        press(&window, "inbox-calendar");
                    }
                    3 => {
                        assert!(find_control(&window, "inbox-calendars").is_none());
                        let button = control(&window, "inbox-calendar")
                            .downcast::<objc2_app_kit::NSButton>()
                            .expect("resume");
                        assert_eq!(button.title().to_string(), "Resume Calendar");
                        press(&window, "inbox-disconnect");
                        let keep = control(&window, "inbox-keep");
                        assert!(window.firstResponder().as_deref() == Some(&*keep));
                        press(&window, "inbox-keep");
                        press(&window, "settings-close");
                        println!("AppKit Inbox, mailbox grant, focus, pause and Keep passed");
                        press(&window, "settings-close");
                        let editor = draft(&window);
                        assert!(window.makeFirstResponder(Some(&editor)));
                        fill_editor(&editor, "keep 🍊");
                        let text: &NSText = &editor;
                        text.setSelectedRange(NSRange::new(5, 2));
                        press(&window, "apps");
                        let apps=control(&window,"apps-list").downcast::<objc2_app_kit::NSTableView>().expect("Apps");
                        let index=(0..apps.numberOfRows()).find(|row|{
                            apps.viewAtColumn_row_makeIfNecessary(0,*row,true)
                                .expect("Apps row").subviews().iter().any(|view|
                                    view.downcast_ref::<NSTextField>().is_some_and(|text|text.stringValue().to_string()=="Inbox"))
                        }).expect("Inbox in Apps");
                        for _ in 0..index {
                            send_key(&window, "\u{f701}", 125, Mod::Function);
                        }
                        enter(&window);
                    }
                    4 => {
                        let list = control(&window, "mail-threads")
                            .downcast::<objc2_app_kit::NSTableView>()
                            .expect("saved conversations");
                        assert_eq!(list.numberOfRows(), 2);
                        assert!(window.makeFirstResponder(Some(&list)));
                        list.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(1), false);
                        save("saved-mail.png");
                        enter(&window);
                    }
                    5 => {
                        let body = || control(&window, "mail-body")
                            .downcast::<NSTextView>().expect("selectable mail body");
                        assert!(window.firstResponder().as_deref() == Some(&*control(&window, "mail-threads")));
                        assert!(!body().isEditable());
                        assert!(body().string().to_string().ends_with("Newest body <script>not HTML</script>"));
                        save("message.png");
                        press(&window, "mail-older");
                        assert!(body().string().to_string().ends_with("Older saved body"));
                        press(&window, "mail-sync");
                    }
                    6 => {
                        let notice = control(&window, "mail-notice")
                            .downcast::<NSTextField>().expect("sync status");
                        assert_eq!(notice.stringValue().to_string(), "Gmail sync finished. 2 threads updated.");
                        let body = control(&window, "mail-body")
                            .downcast::<NSTextView>().expect("restored reader");
                        assert!(body.string().to_string().ends_with("Older saved body"));
                        save("saved-after-sync.png");
                        println!("AppKit synthetic sync preserved the selected message");
                        press(&window,"mail-reply-all");
                        let editor=control(&window,"mail-write-body").downcast::<NSTextView>().expect("reply editor");
                        assert!(window.firstResponder().as_deref()==Some(&*editor));
                        let recipient=control(&window,"mail-write-to").downcast::<NSTextField>().expect("recipient");
                        assert_eq!(recipient.stringValue().to_string(),"second@example.test");
                        assert!(find_control(&window,"mail-send").is_none());
                        fill_editor(&editor,"Tuesday works for me.");
                    }
                    7 => {
                        let reply = control(&window, "mail-write-body").downcast::<NSTextView>().expect("open reply");
                        assert!(window.firstResponder().as_deref() == Some(&*reply));
                        assert_eq!(reply.string().to_string(), "Tuesday works for me.");
                        save("reply.png");
                        verify_reply(&window, &reply, save);
                        send_key(&window, "\r", 36, Mod::Control);
                    }
                    8 => {
                        let preview=control(&window,"mail-preview").downcast::<NSTextView>().expect("reviewed draft");
                        assert!(preview.string().to_string().contains("To: second@example.test"));
                        assert!(preview.string().to_string().ends_with("Tuesday works for me."));
                        assert!(window.firstResponder().as_deref()==Some(&*control(&window,"mail-edit-review")));
                        assert!(find_control(&window,"mail-send").is_some());
                        save("review.png");
                        verify_preview(&window);
                        send_key(&window, "\u{1b}", 53, Mod::empty());
                        let reply = control(&window, "mail-write-body").downcast::<NSTextView>().expect("reply focus");
                        assert!(window.firstResponder().as_deref() == Some(&*reply));
                        assert!(crate::mac::shortcut(&window, "\r",36,false));
                    }
                    9 => {
                        assert!(find_control(&window,"mail-send").is_some());
                        println!("AppKit protected IME input, compact reply, and separate Control and Command Return reviews");
                        press(&window,"mail-edit-review");
                        assert!(find_control(&window,"mail-send").is_none());
                        press(&window,"mail-write-back");
                        let body=control(&window,"mail-body").downcast::<NSTextView>().expect("reply origin");
                        assert!(body.string().to_string().ends_with("Older saved body"));
                        let position = control(&window, "mail-position").downcast::<NSTextField>().expect("message position");
                        assert_eq!(position.stringValue().to_string(), "Message 1 of 3");
                        assert!(window.firstResponder().as_deref() == Some(&*control(&window,"mail-reply-all")));
                        save("reconnected.png");
                        press(&window, "mail-newer");
                        press(&window, "mail-newer");
                        let updated = control(&window, "mail-body").downcast::<NSTextView>().expect("new message");
                        assert!(updated.string().to_string().ends_with("New mail after reconnect"));
                        println!("AppKit reconnected mid-reply and preserved text, focus and the original message");
                        println!("AppKit saved a synthetic reply and returned from review without sending");
                        press(&window, "mail-back");
                        let list = control(&window, "mail-threads")
                            .downcast::<objc2_app_kit::NSTableView>().expect("restored mail list");
                        assert!(window.firstResponder().as_deref() == Some(&*list));
                        assert_eq!(list.selectedRow(), 1);
                        press(&window,"mail-drafts");
                    }
                    10|13|16|19 => {
                        let list=control(&window,"mail-draft-list").downcast::<objc2_app_kit::NSTableView>().expect("saved drafts");
                        assert_eq!(list.numberOfRows(),4);
                        assert!(window.firstResponder().as_deref()==Some(&*list));
                        let index=(step-10)/3;
                        list.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(index),false);
                        enter(&window);
                    }
                    11|14 => {
                        assert!(find_control(&window,"mail-send").is_none());
                        assert!(find_control(&window,"mail-attach").is_none());
                        let name=control(&window,"mail-file-name").downcast::<NSTextField>().expect("attachment");
                        assert!(name.stringValue().to_string().contains("sample.txt"));
                        check_file(&window,false,true);
                        save(if step==11 {"queued.png"}else{"uncertain.png"});
                        press(&window,if step==11 {"mail-cancel-send"}else{"mail-check-sent"});
                    }
                    12|15 => {
                        let message=control(&window,"mail-write-status").downcast::<NSTextField>().expect("recovery status");
                        assert!(message.stringValue().to_string().contains(if step==12 {"cancelled"}else{"accepted"}));
                        assert_eq!(find_control(&window,"mail-attach").is_some(),step==12);
                        let target=if step==12 {"mail-write-body"} else {"mail-write-back"};
                        assert!(window.firstResponder().as_deref()==Some(&*control(&window,target)));
                        if step==15 {
                            save("accepted.png");
                        }
                        press(&window,"mail-write-back");
                    }
                    17 => {
                        assert!(window.firstResponder().as_deref()==Some(&*control(&window,"mail-check-send")));
                        for key in ["mail-write-body","mail-send","mail-check-sent","mail-cancel-send"] {
                            assert!(find_control(&window,key).is_none());
                        }
                        let error=control(&window,"mail-write-error").downcast::<NSTextField>().expect("unconfirmed warning");
                        assert!(error.stringValue().to_string().contains("Nothing will be resent"));
                        save("interrupted.png");
                        window.setContentSize(objc2_foundation::NSSize::new(510., 440.));
                        save("interrupted-compact.png");
                        send_key(&window, " ", 49, Mod::empty());
                    }
                    18 => {
                        verify_recovered(&window, save);
                        send_key(&window, "\u{1b}", 53, Mod::empty());
                    }
                    20 => {
                        check_mixed_files(&window,save);
                        send_key(&window," ",49,Mod::empty());
                    }
                    21 => {
                        assert!(find_control(&window,"mail-file-name-2").is_none());
                        assert!(find_control(&window,"mail-save").is_none());
                        assert!(window.firstResponder().as_deref()==Some(&*control(&window,"mail-attach")));
                        check_file(&window,false,false);
                        window.setContentSize(objc2_foundation::NSSize::new(1280.,900.));
                        save("attachment-removed.png");
                        let body=control(&window,"mail-write-body").downcast::<NSTextView>().expect("edited body");
                        assert!(window.makeFirstResponder(Some(&body)));
                        crate::creation::replace(&body,"Keep the latest plan for Wednesday.");
                        println!("AppKit mixed attachment states, compact names, Tab and targeted Space removal passed");
                    }
                    22..=25 => resume_unsaved(&window,step,save),
                    _ => {
                        press(&window,"mail-write-back");
                        println!("AppKit synthetic queued cancellation, Sent check and attachment state passed");
                        press(&window, "mail-chat");
                        let editor = draft(&window);
                        assert!(window.firstResponder().as_deref() == Some(&*editor));
                        assert_eq!(editor.string().to_string(), "keep 🍊");
                        let text: &NSText = &editor;
                        assert_eq!(text.selectedRange(), NSRange::new(5, 2));
                        println!("AppKit saved Inbox passed with row and draft selection restored");
                    }
                }
            })
            .is_ok();
            if !ok || step == 26 {
                std::process::exit(i32::from(!ok));
            }
            inbox_step(step + 1, captures);
        })
        .expect("schedule inbox");
}

pub(super) fn check_notifications(window: &objc2_app_kit::NSWindow) {
    use objc2_app_kit::{NSAccessibility, NSButton, NSTableView};
    let label = |key: &str| {
        let view = control(window, key);
        let name = if view.downcast_ref::<NSButton>().is_some() {
            view.accessibilityLabel()
        } else {
            crate::mac::drawn_button(&view).accessibilityLabel()
        };
        name.expect("notification control label").to_string()
    };
    let focused = |key: &str| window.firstResponder().as_deref() == Some(&*control(window, key));
    let mode = "settings-thread-notifications";
    let modes = "settings-thread-notification-modes";
    let in_app = "settings-in-app-notifications";
    press(window, "settings-notifications");
    assert_eq!(label(mode), "Desktop alerts, Off");
    assert_eq!(label(in_app), "In-app alerts, off");
    press(window, mode);
    let list = control(window, modes)
        .downcast::<NSTableView>()
        .expect("desktop alert modes");
    assert_eq!(list.numberOfRows(), 4);
    assert_eq!(list.selectedRow(), 0);
    assert!(focused(modes));
    for _ in 0..3 {
        send_key(window, "\u{f701}", 125, Mod::Function);
    }
    enter(window);
    assert!(find_control(window, modes).is_none());
    assert_eq!(label(mode), "Desktop alerts, Notifications and sound");
    assert!(focused(mode));
    press(window, mode);
    assert!(focused(modes));
    send_key(window, "\u{1b}", 53, Mod::empty());
    assert!(find_control(window, modes).is_none());
    assert!(find_control(window, "settings-close").is_some());
    assert!(focused(mode));
    send_key(window, "\t", 48, Mod::empty());
    assert!(focused(in_app), "Tab must reach the In-app alerts switch");
    press(window, in_app);
    assert_eq!(label(in_app), "In-app alerts, on");
    assert!(focused(in_app));
    press(window, "settings-restore-device");
    assert!(focused("settings-restore-device-cancel"));
    press(window, "settings-restore-device-confirm");
    assert_eq!(label(mode), "Desktop alerts, Off");
    assert_eq!(label(in_app), "In-app alerts, off");
    let responder = window.firstResponder();
    assert!(
        focused("settings-notifications"),
        "restore focus went to {:?}",
        responder
            .as_deref()
            .and_then(|r| r.downcast_ref::<objc2_app_kit::NSView>())
            .and_then(NSAccessibility::accessibilityIdentifier)
    );
    println!("AppKit notification modes, switch, Tab and restore passed");
}

fn verify_reply(window: &objc2_app_kit::NSWindow, reply: &NSTextView, save: impl Fn(&str)) {
    use objc2_app_kit::{NSAccessibility, NSButton};
    use objc2_foundation::NSSize;
    let field = control(window, "mail-write-subject")
        .downcast::<NSTextField>()
        .expect("reply subject");
    assert!(!field.isEnabled());
    assert_eq!(field.stringValue().to_string(), "Native mail fixture");
    let review = control(window, "mail-review")
        .downcast::<NSButton>()
        .expect("review");
    assert!(review.isEnabled());
    assert!(NSAccessibility::accessibilityLabel(&*review)
        .expect("review label")
        .to_string()
        .contains("Control Return"));
    assert!(find_control(window, "mail-folder-inbox").is_some());
    // SAFETY: The focused fixture begins with one ASCII T. Matching ranges belong to this AppKit thread.
    unsafe {
        reply.setMarkedText_selectedRange_replacementRange(
            &NSString::from_str("T"),
            NSRange::new(1, 0),
            NSRange::new(0, 1),
        );
        assert!(NSTextInputClient::hasMarkedText(reply));
        assert!(!crate::mac::shortcut(window, "\r", 36, false));
        assert!(find_control(window, "mail-send").is_none());
        NSTextInputClient::unmarkText(reply);
    }
    assert_eq!(reply.string().to_string(), "Tuesday works for me.");
    window.setContentSize(NSSize::new(510., 410.));
    let recipient = control(window, "mail-write-to");
    assert!(window.makeFirstResponder(Some(&recipient)));
    assert!(window.makeFirstResponder(Some(reply)));
    assert!(
        reply.visibleRect().size.height > 80.,
        "Compact reply is clipped"
    );
    let button = control(window, "mail-review");
    assert!(button.visibleRect().size.height >= 24.);
    save("reply-compact.png");
    window.setContentSize(NSSize::new(1280., 900.));
}

fn verify_preview(window: &objc2_app_kit::NSWindow) {
    use objc2_app_kit::{NSAccessibility, NSButton, NSEvent, NSEventType};
    let send = control(window, "mail-send")
        .downcast::<NSButton>()
        .expect("send");
    assert!(NSAccessibility::accessibilityLabel(&*send)
        .expect("send label")
        .to_string()
        .contains("Control Return"));
    let chars = NSString::from_str("\r");
    let held=NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(NSEventType::KeyDown,objc2_foundation::NSPoint::new(0.,0.),Mod::Control,0.,window.windowNumber(),None,&chars,&chars,true,36).expect("held Return");
    window.sendEvent(&held);
    assert!(find_control(window, "mail-send").is_some());
}

fn verify_recovered(window: &objc2_app_kit::NSWindow, save: impl Fn(&str)) {
    use objc2_app_kit::{NSAccessibility, NSButton};
    use objc2_foundation::NSSize;
    let body = control(window, "mail-write-body")
        .downcast::<NSTextView>()
        .expect("newer draft body");
    assert!(window.firstResponder().as_deref() == Some(&*body));
    assert_eq!(body.string().to_string(), "Tuesday works for me.");
    assert!(body.isEditable());
    let name = control(window, "mail-file-name")
        .downcast::<NSTextField>()
        .expect("attachment");
    assert!(name.stringValue().to_string().contains("sample.txt"));
    let review = control(window, "mail-review")
        .downcast::<NSButton>()
        .expect("review");
    assert!(!review.isEnabled());
    for key in ["mail-check-send", "mail-write-error", "mail-send"] {
        assert!(find_control(window, key).is_none());
    }
    let status = control(window, "mail-write-status")
        .downcast::<NSTextField>()
        .expect("acceptance status");
    let text = status.stringValue().to_string();
    assert!(
        text.contains("Newer edits remain a draft") && text.contains("delivery is not confirmed")
    );
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*status)
            .expect("status label")
            .to_string(),
        format!("Draft status, {text}")
    );
    save("newer-compact.png");
    assert!(status.visibleRect().size.height >= status.fittingSize().height);
    assert!(control(window, "mail-save").visibleRect().size.height >= 24.);
    assert!(body.visibleRect().size.height >= 50.);
    window.setContentSize(NSSize::new(1280., 900.));
    save("newer.png");
    println!("AppKit interrupted send checked from keyboard, accepted version identified and newer edits preserved");
}

fn check_file(window: &objc2_app_kit::NSWindow, second: bool, locked: bool) {
    use objc2_app_kit::{NSAccessibility, NSButton};
    let (name, status, remove, metadata) = if second {
        (
            "mail-file-name-2",
            "mail-file-status-2",
            "mail-file-remove-2",
            "1 byte  Waiting to upload",
        )
    } else {
        (
            "mail-file-name",
            "mail-file-status",
            "mail-file-remove",
            "12 bytes  Uploaded",
        )
    };
    let title = control(window, name)
        .downcast::<NSTextField>()
        .expect("attachment name");
    let value = title.stringValue().to_string();
    assert_eq!(
        value,
        if second {
            "Résumé and supporting notes for the Wednesday planning meeting.txt"
        } else {
            "sample.txt"
        }
    );
    let detail = control(window, status)
        .downcast::<NSTextField>()
        .expect("attachment details");
    assert_eq!(detail.stringValue().to_string(), metadata);
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*detail)
            .expect("accessible file state")
            .to_string(),
        metadata
    );
    let button = control(window, remove)
        .downcast::<NSButton>()
        .expect("attachment removal");
    assert_eq!(button.isEnabled(), !locked);
    let spoken = NSAccessibility::accessibilityLabel(&*button)
        .expect("accessible file removal")
        .to_string();
    assert!(spoken.contains(&value));
    assert!(spoken.contains(if second { "2 of 2" } else { "1 of " }));
}

fn check_mixed_files(window: &objc2_app_kit::NSWindow, save: impl Fn(&str)) {
    use objc2_foundation::NSSize;
    check_file(window, false, false);
    check_file(window, true, false);
    let review = control(window, "mail-review")
        .downcast::<objc2_app_kit::NSButton>()
        .expect("review");
    assert!(!review.isEnabled());
    assert!(find_control(window, "mail-send").is_none());
    save("attachments.png");
    window.setContentSize(NSSize::new(408., 520.));
    let first = control(window, "mail-file-remove");
    assert!(window.makeFirstResponder(Some(&*first)));
    send_key(window, "\t", 48, Mod::empty());
    let button = control(window, "mail-file-remove-2");
    assert!(
        window.firstResponder().as_deref() == Some(&*button),
        "Tab skipped the second attached file"
    );
    send_key(window, "\u{19}", 48, Mod::Shift);
    assert!(
        window.firstResponder().as_deref() == Some(&*first),
        "Shift-Tab skipped the first attached file"
    );
    send_key(window, "\t", 48, Mod::empty());
    assert!(window.firstResponder().as_deref() == Some(&*button));
    assert!(button.visibleRect().size.height >= 28.);
    check_file(window, true, false);
    let title = control(window, "mail-file-name-2")
        .downcast::<NSTextField>()
        .expect("long filename");
    assert!(title.frame().size.height >= title.fittingSize().height);
    assert!(title.visibleRect().size.height >= title.frame().size.height - 1.);
    save("attachments-compact.png");
    let status = control(window, "mail-file-status-2");
    assert!(
        status.visibleRect().size.height >= status.frame().size.height - 1.,
        "Tab revealed Remove but hid the local attachment upload state"
    );
}

fn resume_unsaved(w: &objc2_app_kit::NSWindow, step: usize, save: impl Fn(&str)) {
    use objc2_app_kit::{NSAccessibility, NSTableView};
    let text = "Keep the latest plan for Wednesday.";
    let status = || {
        let view = control(w, "mail-write-status");
        NSAccessibility::accessibilityLabel(&*view)
            .expect("draft status")
            .to_string()
    };
    let body = || {
        control(w, "mail-write-body")
            .downcast::<NSTextView>()
            .expect("unsent message")
    };
    match step {
        22 => {
            assert!(status().contains("Unsaved"));
            assert_eq!(body().string().to_string(), text);
            assert!(find_control(w, "mail-send").is_none());
            save("failed.png");
            send_key(w, "\u{1b}", 53, Mod::empty());
        }
        23 => {
            let list = control(w, "mail-draft-list")
                .downcast::<NSTableView>()
                .expect("saved and unsaved drafts");
            assert_eq!(list.numberOfRows(), 4);
            assert!(w.firstResponder().as_deref() == Some(&*list));
            let row = list
                .viewAtColumn_row_makeIfNecessary(0, 0, true)
                .expect("unsaved row");
            assert!(row
                .subviews()
                .iter()
                .filter_map(|v| v.downcast::<NSTextField>().ok())
                .any(|v| v.stringValue().to_string().contains("Unsaved")));
            save("held.png");
            list.selectRowIndexes_byExtendingSelection(
                &objc2_foundation::NSIndexSet::indexSetWithIndex(0),
                false,
            );
            enter(w);
        }
        24 => {
            let restored = body();
            assert!(w.firstResponder().as_deref() == Some(&*restored));
            assert_eq!(restored.string().to_string(), text);
            assert!(status().contains("Unsaved"));
            assert!(find_control(w, "mail-send").is_none());
            let file = control(w, "mail-file-name")
                .downcast::<NSTextField>()
                .expect("retained attachment");
            assert_eq!(file.stringValue().to_string(), "sample.txt");
            save("resumed.png");
            w.setContentSize(objc2_foundation::NSSize::new(510., 440.));
            save("resumed-compact.png");
            assert!(w.firstResponder().as_deref() == Some(&*restored));
            assert!(
                restored.visibleRect().size.height >= 80.,
                "The focused compact message body is hidden"
            );
            assert_eq!(restored.string().to_string(), text);
            let retry = control(w, "mail-save");
            assert!(retry.visibleRect().size.height >= 24.);
            assert!(w.makeFirstResponder(Some(&retry)));
            send_key(w, " ", 49, Mod::empty());
        }
        25 => {
            assert_eq!(body().string().to_string(), text);
            assert!(status().contains("mail server"));
            assert!(find_control(w, "mail-save").is_none());
            assert!(find_control(w, "mail-send").is_none());
            w.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
            save("retried.png");
            press(w, "mail-write-back");
            println!("AppKit retained unsaved draft, attachment, accessible status and keyboard retry passed");
        }
        _ => unreachable!(),
    }
}
