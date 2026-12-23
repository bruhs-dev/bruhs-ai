use super::mac::{
    control, draft, enter, find_control, press, save_view, schedule_driver, send_key, shortcut,
    test_window,
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore, InboxService};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSTextField, NSTextInputClient, NSTextView, NSWindow};
use objc2_foundation::{NSRange, NSSize, NSString};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const TOPIC: &str = "Orchard inspection";
const BODY: &str = "Will the greenhouse be open on Thursday?";
const REPLY: &str = "Yes, we should arrive by noon.";

pub(super) fn write(editor: &NSTextView, text: &str) {
    // SAFETY: This main-thread fixture owns the focused editor and replaces its full UTF-16 range.
    unsafe {
        editor.insertText_replacementRange(
            &NSString::from_str(text),
            NSRange::new(0, editor.string().length()),
        );
    }
}

pub(super) fn type_field(window: &NSWindow, key: &str, text: &str) {
    let field = control(window, key)
        .downcast::<NSTextField>()
        .expect("input");
    assert!(window.makeFirstResponder(Some(&field)));
    let editor = field
        .currentEditor()
        .expect("focused field")
        .downcast::<NSTextView>()
        .expect("text input");
    write(&editor, text);
}

fn resize_composing_reply(window: &NSWindow, editor: &NSTextView, capture: impl Fn(&str)) {
    // SAFETY: The focused fixture starts with a single ASCII Y in the first UTF-16 unit.
    unsafe {
        editor.setMarkedText_selectedRange_replacementRange(
            &NSString::from_str("あ"),
            NSRange::new(1, 0),
            NSRange::new(0, 1),
        );
    }
    let marked = editor.string().to_string();
    assert!(marked.starts_with('あ'));
    assert!(NSTextInputClient::hasMarkedText(editor));
    let selection = editor.selectedRange();
    for (width, height) in [(1280., 900.), (1160., 510.), (760., 360.)] {
        window.setContentSize(NSSize::new(width, height));
        assert!(window.firstResponder().as_deref() == Some(editor));
        assert!(
            NSTextInputClient::hasMarkedText(editor),
            "Resize committed marked text"
        );
        assert_eq!(editor.string().to_string(), marked);
        assert_eq!(editor.selectedRange(), selection);
        let log = control(window, "local-log");
        assert!(
            log.visibleRect().size.height >= 31.,
            "Reply actions clipped at {width}×{height}, visible {:?}",
            log.visibleRect()
        );
        assert!(editor.visibleRect().size.height >= 70.);
    }
    capture("marked");
    let title = control(window, "local-subject-title");
    title.scrollRectToVisible(title.bounds());
    assert!(title.visibleRect().size.height >= 26.);
    let log = control(window, "local-log");
    assert!(log.visibleRect().size.height < 1.);
    window.setContentSize(NSSize::new(760., 370.));
    assert!(title.visibleRect().size.height >= 26.);
    assert!(
        log.visibleRect().size.height < 1.,
        "Resize undid manual scroll"
    );
    assert!(NSTextInputClient::hasMarkedText(editor));
    NSTextInputClient::unmarkText(editor);
    write(editor, REPLY);
    println!("AppKit preserved composition, reply controls and manual scrolling during resize");
}

fn advance(step: usize, dir: &Path, path: &Path) -> Option<usize> {
    let window = test_window();
    let w = &*window;
    let capture = |name: &str| {
        save_view(
            &w.contentView().expect("content"),
            &dir.join(format!("{name}.png")),
        )
    };
    let ready = [
        "draft",
        "local-from",
        "local-reply",
        "local-search",
        "local-empty",
        "local-neighbours",
        "people-profile",
        "local-open-person",
        "local-threads",
        "search-results",
        "local-reply",
        "local-reply",
        "local-threads",
    ];
    if find_control(w, ready[step]).is_none() {
        assert!(
            find_control(w, "local-error").is_none(),
            "could not save conversation"
        );
        return Some(step);
    }
    let disk = || {
        serde_json::from_slice::<serde_json::Value>(
            &fs::read(path).expect("read local Inbox fixture"),
        )
        .expect("decode conversation snapshot")
    };
    match step {
        0 => {
            let chat = draft(w);
            assert!(w.makeFirstResponder(Some(&chat)));
            write(&chat, "Keep this chat draft");
            assert!(shortcut(w, "k", 40, false));
            type_field(w, "command-query", "Import conversation");
            enter(w);
        }
        1 => {
            assert!(control(w, "local-from")
                .downcast::<NSTextField>()
                .expect("sender field")
                .currentEditor()
                .is_some());
            type_field(w, "local-from", "Avery");
            type_field(w, "local-address", "avery@example.test");
            type_field(w, "local-subject", TOPIC);
            let editor = control(w, "local-body")
                .downcast::<NSTextView>()
                .expect("import body");
            assert!(w.makeFirstResponder(Some(&editor)));
            write(&editor, BODY);
            capture("import");
            press(w, "local-import-save");
        }
        2 => {
            let editor = control(w, "local-reply")
                .downcast::<NSTextView>()
                .expect("reply editor");
            assert!(w.makeFirstResponder(Some(&editor)));
            write(&editor, REPLY);
            let frame = |key| {
                let view = control(w, key);
                view.convertRect_toView(view.bounds(), None)
            };
            let folders = frame("local-unread");
            let search = frame("local-search");
            let reader = frame("local-reply");
            assert!(folders.origin.x + folders.size.width < search.origin.x);
            assert!(search.origin.x + search.size.width < reader.origin.x);
            assert!(search.size.width >= 180. && reader.size.width >= 540.);
            let import = control(w, "local-import")
                .downcast::<objc2_app_kit::NSButton>()
                .expect("import conversation");
            assert_eq!(
                objc2_app_kit::NSAccessibility::accessibilityLabel(&*import)
                    .expect("accessible import")
                    .to_string(),
                "Import conversation"
            );
            assert!(find_control(w, "local-connected").is_some());
            capture("reply");
            let visible = editor.selectedRange();
            w.setContentSize(NSSize::new(760., 380.));
            assert_eq!(editor.selectedRange(), visible);
            assert_eq!(editor.string().to_string(), REPLY);
            assert!(w.firstResponder().as_deref() == Some(&*editor));
            let region = frame("local-reply");
            assert!(
                region.origin.y >= 0. && region.origin.y + region.size.height <= 380.,
                "Focused reply is clipped {region:?}"
            );
            let action = frame("local-log");
            assert!(
                action.origin.y >= 0. && action.origin.y + action.size.height <= 380.,
                "Focused reply actions are clipped {action:?}"
            );
            capture("short");
            resize_composing_reply(w, &editor, capture);
            w.setContentSize(NSSize::new(1280., 900.));
            assert!(
                w.firstResponder().as_deref() == Some(&*editor),
                "Resize lost the reply focus"
            );
            assert!(disk()["inbox_conversations"][0]["messages"][1].is_null());
            type_field(w, "local-search", "greenhouse");
        }
        3 => {
            let saved = disk();
            let messages = saved["inbox_conversations"][0]["messages"]
                .as_array()
                .expect("messages");
            if messages.len() == 1 {
                assert!(find_control(w, "local-error").is_none());
                return Some(step);
            }
            assert_eq!(messages.len(), 2);
            assert_eq!(messages[1]["send_state"], "draft");
            assert_eq!(messages[1]["body"], REPLY);
            assert!(messages[1]["external_id"].is_null());
            let search = control(w, "local-search")
                .downcast::<NSTextField>()
                .expect("active search field");
            assert!(search.currentEditor().is_some());
            assert_eq!(search.stringValue().to_string(), "greenhouse");
            capture("autosaved");
            println!("AppKit saved the local draft on blur and left focus in conversation search");
            let log = control(w, "local-log");
            assert!(w.makeFirstResponder(Some(&log)));
            for (width, height) in [(760., 380.), (1160., 510.), (760., 360.), (1280., 900.)] {
                w.setContentSize(NSSize::new(width, height));
                assert!(
                    w.firstResponder().as_deref() == Some(&*log),
                    "Resize lost the focused log action at {width}×{height}"
                );
                let region = log.convertRect_toView(log.bounds(), None);
                assert!(
                    region.origin.y >= 0. && region.origin.y + region.size.height <= height,
                    "Focused log action is clipped at {width}×{height} {region:?}"
                );
            }
            println!(
                "AppKit preserved local Inbox reply and log action focus in both resize directions"
            );
            let unread = control(w, "local-unread");
            assert!(w.makeFirstResponder(Some(&unread)));
            send_key(w, " ", 49, objc2_app_kit::NSEventModifierFlags::empty());
        }
        4 => {
            let editor = control(w, "local-reply")
                .downcast::<NSTextView>()
                .expect("retained reply");
            assert_eq!(editor.string().to_string(), REPLY);
            assert_eq!(
                disk()["inbox_conversations"][0]["messages"][1]["send_state"],
                "draft"
            );
            capture("unread");
            press(w, "local-empty-clear");
            assert!(control(w, "local-search")
                .downcast::<NSTextField>()
                .expect("search field")
                .currentEditor()
                .is_some());
            press(w, "local-empty-all");
            type_field(w, "local-search", "greenhouse");
        }
        5 => {
            assert!(find_control(w, "local-accounts").is_some());
            assert_eq!(
                control(w, "local-search")
                    .downcast::<NSTextField>()
                    .expect("conversation search")
                    .stringValue()
                    .to_string(),
                "greenhouse"
            );
            println!("AppKit local Inbox kept search, accounts and the saved reply across keyboard and pointer filtering");
            let open = control(w, "local-open-person")
                .downcast::<objc2_app_kit::NSButton>()
                .expect("open linked person");
            assert_eq!(
                objc2_app_kit::NSAccessibility::accessibilityLabel(&*open)
                    .expect("accessible link")
                    .to_string(),
                "Open Avery in People"
            );
            assert!(w.makeFirstResponder(Some(&open)));
            send_key(w, " ", 49, objc2_app_kit::NSEventModifierFlags::empty());
        }
        6 => {
            let profile = control(w, "people-profile")
                .downcast::<NSTextView>()
                .expect("linked profile");
            assert!(profile.string().to_string().contains("Avery"));
            assert!(w.firstResponder().as_deref() == Some(&*profile));
            let record = disk();
            assert_eq!(
                record["inbox_conversations"][0]["messages"][1]["send_state"],
                "draft"
            );
            capture("profile");
            send_key(
                w,
                "\u{1b}",
                53,
                objc2_app_kit::NSEventModifierFlags::empty(),
            );
        }
        7 => {
            let editor = control(w, "local-reply")
                .downcast::<NSTextView>()
                .expect("restored draft");
            assert_eq!(editor.string().to_string(), REPLY);
            assert!(w.firstResponder().as_deref() == Some(&*control(w, "local-open-person")));
            capture("returned");
            println!("AppKit linked conversation opened People and restored the saved reply and keyboard focus");
            press(w, "local-back");
        }
        8 => {
            let saved = disk();
            let msg = &saved["inbox_conversations"][0]["messages"][1];
            assert_eq!(msg["body"], REPLY);
            assert_eq!(msg["send_state"], "draft");
            capture("list");
            assert!(shortcut(w, "f", 3, true));
            type_field(w, "search-query", "greenhouse");
        }
        9 => {
            enter(w);
        }
        10 => {
            let editor = control(w, "local-reply")
                .downcast::<NSTextView>()
                .expect("saved reply");
            assert_eq!(editor.string().to_string(), REPLY);
            assert!(w.firstResponder().as_deref() == Some(&*editor));
            assert!(shortcut(w, "\r", 36, false));
        }
        11 => {
            let disk = disk();
            let row = &disk["inbox_conversations"][0];
            assert_eq!(
                row["messages"]
                    .as_array()
                    .expect("conversation messages")
                    .len(),
                2
            );
            assert_eq!(row["messages"][1]["send_state"], "sent");
            assert!(row["messages"][1]["external_id"].is_null());
            capture("logged");
            let transcript = || {
                control(w, "local-transcript")
                    .downcast::<NSTextView>()
                    .expect("selectable messages")
            };
            let doc = transcript();
            let messages = doc.string();
            assert!(messages.to_string().contains("Logged locally"));
            assert!(messages.to_string().contains(REPLY));
            assert!(messages.to_string().contains(BODY));
            assert_eq!(
                objc2_app_kit::NSAccessibility::accessibilityLabel(&*doc)
                    .expect("named transcript")
                    .to_string(),
                "Conversation messages"
            );
            assert!(w.makeFirstResponder(Some(&doc)));
            let selected = NSRange::new(0, messages.length());
            doc.setSelectedRange(selected);
            w.setContentSize(NSSize::new(940., 760.));
            assert_eq!(transcript().selectedRange(), selected);
            w.setContentSize(NSSize::new(1280., 900.));
            assert_eq!(transcript().selectedRange(), selected);
            capture("selection");
            println!("AppKit retained the focused draft in a short window and native message selection through resize");
            press(w, "local-back");
        }
        12 => {
            press(w, "local-chat");
            assert_eq!(draft(w).string().to_string(), "Keep this chat draft");
            return None;
        }
        _ => unreachable!(),
    }
    Some(step + 1)
}

fn drive(root: bruhs_os::temp::TempDir, dir: PathBuf, step: usize, deadline: Instant) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "local Inbox stalled at {step}");
        advance(step, &dir, &root.path().join("desktop.json"))
    });
    if let Ok(Some(next)) = result {
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_millis(100)).expect("short dispatch delay"),
                move || drive(root, dir, next, deadline),
            )
            .expect("schedule local Inbox step");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit local Inbox passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    let person = bruhs_models::PersonProfile {
        id: "avery".into(),
        ..bruhs_models::PersonProfile::new("Avery")
    };
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({"threads":[],"people_cache":{"records":[person]}}))?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path.clone())
        .with_live_store(path)
        .with_inbox(InboxService::new(|_| async {
            panic!("Unexpected mailbox request")
        }));
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        drive(root, dir, 0, Instant::now() + Duration::from_secs(14))
    });
    peel::run("Peel checks", 1280, 900, model)
}
