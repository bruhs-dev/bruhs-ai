use super::*;

fn seed_general(data: &std::path::Path, model: impl peel::App) -> std::io::Result<()> {
    let mut session = peel::Session::new(model, 1280., 900.);
    assert!(session.input("draft", peel::Input::Edit("seed".into())));
    drop(session);
    let path = std::fs::read_dir(data.join("peel"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "json"))
        .expect("private general chat checkpoint");
    let mut state: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
    let mut thread = state["threads"][0].take();
    assert_eq!(thread["project_name"], "");
    thread["peel_draft"] = "".into();
    thread["updated_at_ms"] = 4_102_444_800_000_i64.into();
    thread["pinned"] = true.into();
    let threads = (0..512)
        .map(|index| {
            let mut row = thread.clone();
            row["id"] = format!("00000000-0000-4000-8000-{index:012}").into();
            row["title"] = if index == 511 {
                format!("Native quartz café 👩🏽‍💻 {index}")
            } else {
                format!("Native saved thread café {index}")
            }
            .into();
            row
        })
        .collect::<Vec<_>>();
    state["active_thread_id"] = threads[0]["id"].clone();
    state["threads"] = threads.into();
    std::fs::write(path, serde_json::to_vec(&state)?)
}

pub enum Setup {
    Project,
    Files,
    General,
    Inline,
    Conversation,
}

pub fn setup(
    mode: Setup,
    path: Option<std::path::PathBuf>,
    extra: Option<std::path::PathBuf>,
) -> std::io::Result<()> {
    use bruhs_models::logic::cli_login::CliSetupStep;
    use bruhs_peel::chat::{
        desktop_with_files, Account, AccountOperation, AccountStatus, FileStore,
    };
    let root = bruhs_os::temp::tempdir()?;
    let files = matches!(mode, Setup::Files);
    let general = matches!(mode, Setup::General | Setup::Inline | Setup::Conversation);
    let inline = matches!(mode, Setup::Inline);
    let mut appearance = None;
    let (store, narrow) = if matches!(mode, Setup::Conversation) {
        let snapshot = extra.expect("conversation workspace");
        if !std::fs::symlink_metadata(&snapshot)?.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Expected a workspace file",
            ));
        }
        let copy = root.path().join("desktop-state.json");
        let bytes = std::fs::read(snapshot)?;
        let mut state: serde_json::Value = serde_json::from_slice(&bytes)?;
        appearance = state.get_mut("appearance").map(serde_json::Value::take);
        std::fs::write(&copy, bytes)?;
        (Some(copy), None)
    } else {
        (None, extra)
    };
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let open = || {
        let logged_in_once = std::cell::Cell::new(false);
        let account = Account::new(move |_, op| {
            std::future::ready(match op {
                AccountOperation::Login if !logged_in_once.replace(true) => {
                    AccountStatus::Needs(CliSetupStep::SignInIncomplete)
                }
                AccountOperation::Login => AccountStatus::Ready,
                _ => AccountStatus::Needs(CliSetupStep::SignIn),
            })
        });
        let services = crate::chat::with_tools(bruhs_peel::chat::DesktopServices::new(
            FileStore::new(
                |name, bytes| {
                    assert_eq!(name, "window.png");
                    assert_eq!(bytes, include_bytes!("../../../assets/camera@3x.png"));
                    Ok(bruhs_models::logic::attachments::UploadedFile {
                        name: name.into(),
                        path: "synthetic/window.png".into(),
                    })
                },
                |path| path == "synthetic/window.png",
            )
            .with_window_capture(
                || {
                    assert!(
                        MainThreadMarker::new().is_none(),
                        "capture must run off the main thread"
                    );
                    Ok(Some(bruhs_peel::chat::WindowCapture {
                        image: include_bytes!("../../../assets/camera@3x.png").to_vec(),
                        text: Ok(String::new()),
                    }))
                },
                |_| {
                    MainThreadMarker::new().expect("capture feedback on main thread");
                },
            ),
            crate::chat::dictation(),
        ))
        .with_shortcuts(crate::chat::voice_shortcuts())
        .with_voice(crate::chat::hold_to_talk())
        .with_resource_sampler(|_, _| panic!("measurement without user input"));
        let services = match &appearance {
            Some(saved) => services.with_appearance(saved),
            None => services,
        };
        let services = match &store {
            Some(copy) => services.with_live_store(copy.clone()),
            None => services,
        };
        desktop_with_files(
            general.then_some(root.path()),
            (!general).then_some(project.as_path()),
            "claude-sonnet-4-6".into(),
            |_| panic!("unexpected catalog request"),
            Some(account),
            services,
            |_| panic!("unexpected submission"),
        )
    };
    if general && store.is_none() {
        seed_general(root.path(), open()?)?;
    }
    let model = open()?;
    if store.is_some() {
        let directory = path.expect("capture directory");
        let bars = appearance
            .as_ref()
            .is_some_and(|saved| saved["effort_label"] == false);
        schedule_driver(true, move || {
            if bars {
                let window = test_window();
                let effort = control(&window, "effort")
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("effort button");
                assert!(effort.title().is_empty());
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*effort)
                        .expect("effort name")
                        .to_string(),
                    "Change reasoning effort, High"
                );
                assert!(effort.isEnabled());
                crate::composer::check_button_hover(&window, "effort");
                println!("AppKit effort indicator has a name and reversible hover");
            }
            conversation(directory, 0);
        });
        return peel::run("Peel checks", 1280, 900, model);
    }
    schedule_driver(path.is_some() || narrow.is_some(), move || {
        let result = std::panic::catch_unwind(|| {
            let window = test_window();
            let label = |key| {
                control(&window, key)
                    .downcast::<NSTextField>()
                    .expect("setup label")
                    .stringValue()
                    .to_string()
            };
            assert_eq!(label("setup-title"), "Sign in to Claude Code");
            check_send(&window, false);
            for key in ["setup-login", "setup-check", "model"] {
                crate::composer::check_button_hover(&window, key);
            }
            if general {
                assert_eq!(label("hero"), bruhs_ui::tokens::CHAT_HERO_GENERAL);
                press(&window, "choose");
                assert_eq!(label("project-title"), "Choose project folder");
                press(&window, "cancel-project");
                assert!(window.firstResponder().as_deref() == Some(&*draft(&window)));
                let folder = path.as_deref().expect("capture directory");
                if inline {
                    window.setContentSize(objc2_foundation::NSSize::new(1720., 900.));
                    let editor = draft(&window);
                    let frame = editor.convertRect_toView(editor.bounds(), None);
                    assert!(find_control(&window, "detail-new-side-chat").is_some());
                    let toggle = control(&window, "details-toggle");
                    assert!(window.makeFirstResponder(Some(&toggle)));
                    assert!(window.firstResponder().as_deref() == Some(&*toggle));
                    save_window(&window, &folder.join("show-sidebar.png"));
                    press(&window, "details-toggle");
                    assert!(find_control(&window, "detail-new-side-chat").is_none());
                    assert_eq!(frame, editor.convertRect_toView(editor.bounds(), None));
                    assert!(window.firstResponder().as_deref() == Some(&*toggle));
                    save_window(&window, &folder.join("inline-hidden.png"));
                } else {
                    capture(folder);
                }
                return;
            }
            if let Some(path) = &path {
                focus_workspace(&window);
                save_window(&window, path);
            }
            let project = control(&window, "hero-project")
                .downcast::<NSButton>()
                .expect("project button");
            assert_eq!(project.title().to_string(), "Orchard");
            let center = |view: &NSView| {
                let frame = view.frame();
                frame.origin.y + frame.size.height * 0.5
            };
            let button_y = center(&project);
            for key in ["hero", "hero-suffix"] {
                let label_y = center(&control(&window, key));
                assert!(
                    (label_y - button_y).abs() <= 1.,
                    "{key} center {label_y} differs from {button_y}"
                );
            }
            let brand = control(&window, "sidebar")
                .downcast::<NSTextField>()
                .expect("brand");
            let default_label = NSTextField::labelWithString(
                &brand.stringValue(),
                MainThreadMarker::new().expect("AppKit thread"),
            );
            assert_eq!(
                brand.lineBreakMode(),
                default_label.lineBreakMode(),
                "untouched labels keep native layout"
            );
            let detail = control(&window, "setup-detail")
                .downcast::<NSTextField>()
                .expect("setup detail");
            assert_eq!(
                detail.font().expect("setup font").pointSize(),
                12.,
                "setup detail style"
            );
            let editor = focus_draft(&window);
            // SAFETY: The fixture starts empty. The selected range spans the emoji in UTF-16.
            unsafe {
                editor.insertText_replacementRange(
                    &NSString::from_str("Draft 🍊"),
                    NSRange::new(0, 0),
                );
            }
            let text: &NSText = &editor;
            let selection = NSRange::new(6, 2);
            text.setSelectedRange(selection);
            press(&window, "setup-check");
            assert_eq!(
                label("setup-detail"),
                "Connect your account to start chatting."
            );
            assert!(label("setup-note").contains("still signed out"));
            press(&window, "setup-login");
            assert_eq!(label("setup-command"), "claude auth login");
            for width in [320., 340.] {
                window.setContentSize(objc2_foundation::NSSize::new(width, 640.));
                let title = control(&window, "title")
                    .downcast::<NSTextField>()
                    .expect("thread title");
                assert_eq!(title.stringValue().to_string(), "New thread");
                let needed = title.intrinsicContentSize().width;
                let actual = title.frame().size.width;
                assert!(needed <= actual, "New thread clipped: {needed} in {actual}");
            }
            if let Some(path) = &narrow {
                save_window(&window, path);
            }
            let guidance = control(&window, "setup-detail")
                .downcast::<NSTextField>()
                .expect("setup instructions");
            let frame = guidance.frame().size;
            assert_eq!(guidance.lineBreakMode(), NSLineBreakMode::ByWordWrapping);
            assert!(frame.width <= 340., "resize must reach the setup panel");
            let measuring = NSTextField::wrappingLabelWithString(
                &guidance.stringValue(),
                MainThreadMarker::new().expect("AppKit main thread"),
            );
            measuring.setFont(guidance.font().as_deref());
            measuring.setPreferredMaxLayoutWidth(frame.width);
            let required = measuring.intrinsicContentSize();
            assert!(
                required.height > 18. && required.height <= frame.height,
                "setup instructions clipped: {required:?} in {frame:?}"
            );
            window.setContentSize(objc2_foundation::NSSize::new(1280., 900.));
            let copy = control(&window, "setup-copy")
                .downcast::<NSButton>()
                .expect("copy command button");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*copy)
                    .expect("copy command label")
                    .to_string(),
                "Copy command"
            );
            check_send(&window, false);
            press(&window, "setup-login");
            assert_eq!(label("notice"), "In memory");
            assert!(find_control(&window, "access-mode").is_none());
            let model = control(&window, "model");
            assert!(NSAccessibility::accessibilityLabel(&*model)
                .expect("model name")
                .to_string()
                .contains("Sonnet"));
            check_send(&window, true);
            assert!(window.firstResponder().as_deref() == Some(&*editor));
            assert_eq!(editor.string().to_string(), "Draft 🍊");
            assert_eq!(text.selectedRange(), selection);
            println!("AppKit sign-in, recheck, draft, focus and selection passed");
            if files {
                let attach = control(&window, "attach")
                    .downcast::<NSButton>()
                    .expect("attach");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*attach)
                        .expect("attachment button label")
                        .to_string(),
                    "Attach files"
                );
                assert!(attach.image().is_some(), "paperclip");
                let stash = control(&window, "stash")
                    .downcast::<NSButton>()
                    .expect("stash");
                assert_eq!(stash.image().expect("bookmark").size().width, 12.);
                assert_eq!(
                    stash.frame().size,
                    objc2_foundation::NSSize::new(30., 24.),
                    "saved prompt chip"
                );
                let camera = control(&window, "capture")
                    .downcast::<NSButton>()
                    .expect("camera button");
                assert_eq!(
                    NSAccessibility::accessibilityLabel(&*camera)
                        .expect("camera label")
                        .to_string(),
                    "Capture a window"
                );
                assert_eq!(camera.image().expect("camera icon").size().width, 16.);
                for (left, right) in [(&attach, &camera), (&camera, &stash)] {
                    let gap =
                        right.frame().origin.x - left.frame().origin.x - left.frame().size.width;
                    assert_eq!(gap, 4.);
                }
                press(&window, "attach");
                check_picker(0, false);
            }
        });
        if general && result.is_ok() {
            stop_capture(&test_window());
        } else if !files || result.is_err() {
            std::process::exit(i32::from(result.is_err()));
        }
    });
    peel::run("Peel checks", 1280, 900, model)
}

fn check_picker(step: usize, cancelled: bool) {
    use dispatch2::{DispatchQueue, DispatchTime};
    DispatchQueue::main().after(DispatchTime::try_from(std::time::Duration::from_millis(50)).expect("delay"),move || {
        let result = std::panic::catch_unwind(||{
            assert!(step < 120, "file picker did not open or close");
            let window = test_window();
            match (window.attachedSheet(), cancelled) {
                (Some(sheet), false) => {
                    let picker = sheet.downcast::<objc2_app_kit::NSOpenPanel>().expect("file picker sheet");
                    assert!(picker.allowsMultipleSelection());
                    assert!(picker.canChooseFiles() && !picker.canChooseDirectories());
                    // SAFETY: This sheet is attached to our test window. The sender is optional.
                    unsafe { picker.cancel(None) };
                    check_picker(step + 1, true);
                }
                (None, true) => {
                    let editor = control(&window,"draft").downcast::<NSTextView>().expect("draft");
                    let text: &NSText = &editor;
                    assert_eq!(editor.string().to_string(), "Draft 🍊");
                    assert_eq!(text.selectedRange(), NSRange::new(6,2));
                    assert!(window.firstResponder().as_deref() == Some(&*editor));
                    check_send(&window, true);
                    println!("AppKit file picker cancelled with draft, selection and focus intact");
                    press(&window, "capture");
                    check_capture(0);
                }
                _ => check_picker(step+1,cancelled),
            }
        });
        if result.is_err() {std::process::exit(1);}
    }).expect("schedule picker check");
}

fn check_capture(step: usize) {
    use dispatch2::{DispatchQueue, DispatchTime};
    DispatchQueue::main().after(
        DispatchTime::try_from(std::time::Duration::from_millis(50)).expect("delay"),
        move || {
            let result=std::panic::catch_unwind(|| {
                assert!(step<120,"synthetic capture did not complete");
                let window=test_window();
                let capture=control(&window,"capture").downcast::<NSButton>().expect("capture button");
                if !capture.isEnabled() {
                    check_capture(step+1);
                    return;
                }
                let label=|key|control(&window,key).downcast::<NSTextField>().expect("attachment label").stringValue().to_string();
                if label("file-status")=="Uploading…" {
                    check_send(&window,false);
                    check_capture(step+1);
                    return;
                }
                assert_eq!(label("file-status"),"Ready");
                assert_eq!(label("file-name"),"window.png");
                check_send(&window,true);
                let editor = control(&window,"draft").downcast::<NSTextView>().expect("draft");
                let text: &NSText = &editor;
                assert_eq!(editor.string().to_string(), "Draft 🍊");
                assert_eq!(text.selectedRange(), NSRange::new(6,2));
                assert!(window.firstResponder().as_deref() == Some(&*editor));
                press(&window,"remove-file");
                assert_eq!(text.selectedRange(), NSRange::new(6,2));
                println!("AppKit capture button, temporary upload, removal, selection and focus passed");
                check_dictation(&window, &editor);
            });
            if result.is_err() {std::process::exit(1);}
        }
    ).expect("schedule capture check");
}

fn check_dictation(window: &NSWindow, editor: &NSTextView) {
    let mic = control(window, "dictate")
        .downcast::<NSButton>()
        .expect("dictation");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*mic)
            .expect("microphone label")
            .to_string(),
        "Dictate locally"
    );
    assert_eq!(mic.image().expect("microphone").size().width, 16.);
    let send = control(window, "send");
    assert_eq!(
        send.frame().origin.x - mic.frame().origin.x - mic.frame().size.width,
        6.,
        "GPUI trailing action gap"
    );
    let text: &NSText = editor;
    let before = editor.frame();
    press(window, "dictate");
    press(window, "dictation-dismiss");
    assert_eq!(text.selectedRange(), NSRange::new(6, 2));
    assert!(window.firstResponder().as_deref() == Some(editor));

    let plain = NSEventModifierFlags::empty();
    press(window, "dictate");
    send_key(window, "\u{19}", 48, NSEventModifierFlags::Shift);
    assert!(window.firstResponder().as_deref() == Some(&*control(window, "dictation-stop")));
    send_key(window, "\u{1b}", 53, plain);
    assert_eq!(text.selectedRange(), NSRange::new(6, 2));
    assert!(window.firstResponder().as_deref() == Some(editor));

    press(window, "dictate");
    assert_eq!(editor.frame(), before);
    let dismiss = control(window, "dictation-dismiss");
    assert!(
        window.firstResponder().as_deref() == Some(&*dismiss),
        "Cancel should have initial focus"
    );
    dispatch2::DispatchQueue::main().exec_async(|| {
        let result = std::panic::catch_unwind(|| check_preview(&test_window()));
        std::process::exit(i32::from(result.is_err()));
    });
}

fn check_preview(window: &NSWindow) {
    let preview = control(window, "dictation-preview")
        .downcast::<NSTextView>()
        .expect("preview document");
    assert_eq!(preview.string().to_string(), "partial 🍐");
    assert!(!preview.isEditable());
    send_key(window, "\t", 48, NSEventModifierFlags::empty());
    let stop = control(window, "dictation-stop");
    assert!(
        window.firstResponder().as_deref() == Some(&*stop),
        "Tab should focus Stop and insert"
    );
    enter(window);
    let skip = control(window, "dictation-skip");
    send_key(window, "\t", 48, NSEventModifierFlags::empty());
    assert!(window.firstResponder().as_deref() == Some(&*skip));
    enter(window);
    let editor = control(window, "draft")
        .downcast::<NSTextView>()
        .expect("draft");
    assert_eq!(editor.string().to_string(), "Draft spoken pear");
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    let text: &NSText = &editor;
    // SAFETY: Replace only the previous synthetic transcript in this editor.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("🍊"), NSRange::new(6, 11));
    }
    text.setSelectedRange(NSRange::new(6, 2));
    assert_eq!(editor.string().to_string(), "Draft 🍊");
    let flags = NSEventModifierFlags::Command | NSEventModifierFlags::Option;
    let chars = NSString::from_str("v");
    let key = |kind, repeated, code| {
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            kind, objc2_foundation::NSPoint::new(0., 0.), flags,
            0., window.windowNumber(), None, &chars, &chars, repeated, code,
        ).expect("local voice shortcut")
    };
    assert!(window.performKeyEquivalent(&key(NSEventType::KeyDown, false, 9)));
    assert!(window.performKeyEquivalent(&key(NSEventType::KeyDown, true, 9)));
    window.sendEvent(&key(NSEventType::KeyUp, false, 8));
    control(window, "dictation-stop");
    window.sendEvent(&key(NSEventType::KeyUp, false, 9));
    press(window, "dictation-skip");
    assert_eq!(editor.string().to_string(), "Draft spoken pear");
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    println!("AppKit dictation shortcut, repeat, unrelated key up, release and focus passed");
    println!(
        "AppKit microphone, cancel, preview, Tab, Return, skip cleanup, selection replacement and draft focus passed"
    );
}
