use super::*;

fn choose(ui: &mut Session<impl App>, paths: Vec<std::path::PathBuf>) {
    assert!(ui.input("attach", Input::Activate));
    let picker = ui.take_file_prompt().unwrap();
    assert!(ui.complete(picker.finish(Ok(paths)).unwrap()));
}

fn copy_next(ui: &mut Session<impl App>) {
    let mut jobs = work(ui);
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(jobs.pop().unwrap().run().unwrap()));
}

#[test]
fn archived_attachment_finishes_on_its_own_thread() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "hello").unwrap();
    let (mut ui, log) = window_with_store(Some(test_store()));
    choose(&mut ui, vec![path]);
    assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
    copy_next(&mut ui);
    assert!(ui.node("file-name").is_none());
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("settings-archived", Input::Activate));
    assert!(ui.input("archive-list", Input::ContextMenu(0, "restore")));
    assert!(ui.input("settings-close", Input::Activate));
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui.input("send", Input::Activate));
    assert!(log.borrow()[0]
        .borrow()
        .request
        .prompt
        .contains("private/a.txt"));
}

#[test]
fn attachments_follow_draft_across_threads_and_ignore_removed_uploads() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    std::fs::write(&path, "hello").unwrap();
    let (mut ui, log) = window_with_store(Some(test_store()));
    choose(&mut ui, vec![]);
    assert!(ui.node("file-name").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("attach", Input::Activate));
    let prompt = ui.take_file_prompt().unwrap();
    assert!(ui.input("new", Input::Activate));
    ui.take_focus();
    assert!(ui.complete(prompt.finish(Ok(vec![path.clone()])).unwrap()));
    assert_eq!(ui.take_focus(), None);
    assert!(ui.node("file-name").is_none());
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui
        .node("file-name")
        .unwrap()
        .control
        .name()
        .contains("a.txt"));
    assert!(ui.input("remove-file", Input::Activate));
    choose(&mut ui, vec![path]);
    copy_next(&mut ui);
    assert!(!ui.input("send", Input::Activate));
    copy_next(&mut ui);
    assert!(ui.input("send", Input::Activate));
    assert_eq!(
        log.borrow()[0].borrow().request.prompt,
        "Attached: a.txt\n\nRead these attached files\na.txt private/a.txt"
    );
    assert!(ui.node("file-name").is_none());
}

#[test]
fn attachments_failed_copy_retries_original_bytes_and_turn_reuses_receipt() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("sample.md");
    std::fs::write(&path, "orange").unwrap();
    let first = AtomicBool::new(true);
    let store = FileStore::new(
        move |name, bytes| {
            assert_eq!(bytes, b"orange");
            if first.swap(false, Ordering::Relaxed) {
                return Err(bruhs_models::logic::attachments::UPLOAD_DID_NOT_FINISH);
            }
            Ok(UploadedFile {
                name: name.into(),
                path: "private/receipt".into(),
            })
        },
        |p| p == "private/receipt",
    );
    let (mut ui, log) = window_with_store(Some(store));
    choose(&mut ui, vec![path.clone()]);
    assert!(ui.input("draft", Input::Edit("read it".into())));
    assert!(!ui.input("send", Input::Activate));
    copy_next(&mut ui);
    std::fs::remove_file(path).unwrap();
    assert!(!ui.input("send", Input::Activate));
    assert!(ui.input("retry-file", Input::Activate));
    copy_next(&mut ui);
    assert!(ui.input("send", Input::Activate));
    let expected =
        "read it\n\nAttached: sample.md\n\nRead these attached files\nsample.md private/receipt";
    assert_eq!(log.borrow()[0].borrow().request.prompt, expected);
    assert_eq!(reply(&ui).text().matches("sample.md").count(), 1);
    assert!(!reply(&ui).text().contains("private/"));
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Failed("failed".into()));
    ui.poll_local(|| {});
    assert!(ui.input("retry", Input::Activate));
    assert_eq!(log.borrow()[1].borrow().request.prompt, expected);
    assert_eq!(reply(&ui).text().matches("sample.md").count(), 1);
}

#[test]
fn attachments_queue_leaves_files_for_next_direct_send() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("a.md");
    std::fs::write(&path, "orange").unwrap();
    let (mut ui, log) = window_with_store(Some(test_store()));
    send(&mut ui, "first");
    choose(&mut ui, vec![path]);
    send(&mut ui, "second");
    copy_next(&mut ui);
    log.borrow()[0].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert_eq!(log.borrow()[1].borrow().request.prompt, "second");
    log.borrow()[1].borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    assert!(ui.input("send", Input::Activate));
    assert_eq!(
        log.borrow()[2].borrow().request.prompt,
        "Attached: a.md\n\nRead these attached files\na.md private/a.md"
    );
}

#[test]
fn attachments_invalid_batch_never_reaches_storage_or_provider() {
    use bruhs_models::logic::attachments::*;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let empty = dir.path().join("empty");
    let large = dir.path().join("large.png");
    std::fs::write(&empty, "").unwrap();
    std::fs::File::create(&large)
        .unwrap()
        .set_len(MAX_IMAGE_BYTES + 1)
        .unwrap();
    let (mut ui, log) = window_with_store(Some(FileStore::new(
        |_, _| panic!("invalid upload"),
        |_| false,
    )));
    choose(&mut ui, vec![empty, large, dir.path().to_owned()]);
    ui.resize(320., 640.);
    for _ in 0..3 {
        copy_next(&mut ui);
    }
    for expected in [COULD_NOT_READ, IMAGE_TOO_LARGE, EMPTY_FILE] {
        assert_eq!(ui.node("file-status").unwrap().control.name(), expected);
        assert!(!ui.input("send", Input::Activate));
        assert!(ui.input("remove-file", Input::Activate));
    }
    assert!(log.borrow().is_empty());
    assert!(ui.node("file-name").is_none());
}

fn file_control_fits(key: &str, window: f64, width: f64, height: f64) -> bool {
    match key {
        "stash" if cfg!(target_os = "macos") => {
            (width, height)
                == if window < bruhs_models::logic::layout::SM_BREAKPOINT {
                    (44., 44.)
                } else {
                    (30., 24.)
                }
        }
        "attach" | "capture" => {
            width == height
                && width
                    == if window < bruhs_models::logic::layout::SM_BREAKPOINT {
                        44.
                    } else {
                        32.
                    }
        }
        _ => width >= 31.,
    }
}

#[test]
fn attachments_fit_the_narrow_footer_while_idle_and_streaming() {
    let (mut ui, _log) = window_with_store(Some(test_store()));
    for streaming in [false, true] {
        if streaming {
            send(&mut ui, "hello");
        }
        for width in [320., 340., 350., 390., 420., 440., 680., 800., 1280.] {
            ui.resize(width, 640.);
            let mut edge = 0.;
            for key in ["attach", "stash", "model", "send"] {
                let rect = ui.node(key).unwrap().bounds;
                assert!(
                    rect.x >= edge
                        && file_control_fits(key, width, rect.width, rect.height)
                        && rect.x + rect.width <= width - 12.,
                    "{key} width {width} streaming {streaming} bounds {rect:?}"
                );
                edge = rect.x + rect.width;
            }
        }
    }
}

#[test]
fn attachments_retry_reports_a_missing_copy_and_keeps_the_failed_turn() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("source");
    let copy = dir.path().join("receipt");
    std::fs::write(&path, "sample").unwrap();
    let dest = copy.clone();
    let store = FileStore::new(
        move |name, bytes| {
            std::fs::write(&dest, bytes).unwrap();
            Ok(UploadedFile {
                name: name.into(),
                path: dest.to_str().unwrap().into(),
            })
        },
        |path| std::path::Path::new(path).is_file(),
    );
    let (mut ui, log) = window_with_store(Some(store));
    choose(&mut ui, vec![path]);
    copy_next(&mut ui);
    send(&mut ui, "first request");
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Failed("turn failed".into()));
    ui.poll_local(|| {});
    std::fs::remove_file(copy).unwrap();
    assert!(ui.input("draft", Input::Edit("unrelated draft".into())));
    assert!(ui.input("retry", Input::Activate));
    assert_eq!(log.borrow().len(), 1);
    assert!(reply(&ui).text().contains("turn failed"));
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="unrelated draft")
    );
    assert!(ui
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains("Attach the file again"));
    send(&mut ui, "next request");
    assert!(ui.node("notice").is_none());
}

fn captured() -> WindowCapture {
    WindowCapture {
        image: include_bytes!("../../../assets/camera@3x.png").to_vec(),
        text: Ok("selected window text 🍊".into()),
    }
}

#[test]
fn window_capture_is_exclusive_and_stays_on_the_original_thread() {
    let store = test_store().with_window_capture(
        || Ok(Some(captured())),
        |_| panic!("inactive thread feedback"),
    );
    let (mut ui, log) = window_with_store(Some(store));
    assert!(ui.input("draft", Input::Edit("Explain".into())));
    assert!(ui.input("capture", Input::Activate));
    assert!(!ui.input("capture", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("new", Input::Activate));
    assert!(ui.input("draft", Input::Edit("other".into())));
    ui.take_focus();
    for _ in 0..3 {
        copy_next(&mut ui);
    }
    assert_eq!(ui.take_focus(), None);
    assert!(ui.node("file-name").is_none());
    assert!(ui.input("threads", Input::Open(0)));
    assert!(ui
        .node("file-name")
        .unwrap()
        .control
        .name()
        .contains("window-text.txt"));
    assert!(ui.input("send", Input::Activate));
    let prompt = log.borrow()[0].borrow().request.prompt.clone();
    assert_eq!(
        prompt,
        "Explain\n\nAttached: window.png\nAttached: window-text.txt\n\n\
         Read these attached files\nwindow.png private/window.png\n\
         window-text.txt private/window-text.txt"
    );
    assert_eq!(reply(&ui).text().matches("window.png").count(), 1);
    assert!(!reply(&ui).text().contains("private/"));
}

#[test]
fn window_capture_cancel_error_then_text_failure_preserves_the_image_and_existing_draft() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static FEEDBACK: AtomicUsize = AtomicUsize::new(0);
    let attempt = AtomicUsize::new(0);
    let store = test_store().with_window_capture(
        move || match attempt.fetch_add(1, Ordering::Relaxed) {
            0 => Ok(None),
            1 => Err("Permission denied".into()),
            _ => Ok(Some(WindowCapture {
                text: Err("Text unavailable".into()),
                ..captured()
            })),
        },
        |image| {
            assert_eq!(image, captured().image);
            FEEDBACK.fetch_add(1, Ordering::Relaxed);
        },
    );
    let (mut ui, log) = window_with_store(Some(store));
    assert!(ui.input("draft", Input::Edit("explain".into())));
    for expected in [None, Some("Permission denied"), Some("Uploading…")] {
        assert!(ui.input("capture", Input::Activate));
        copy_next(&mut ui);
        assert_eq!(ui.node("file-status").map(|n| n.control.name()), expected);
        assert!(
            matches!(&ui.node("draft").unwrap().control, Control::Editor { value, .. } if value == "explain")
        );
    }
    assert_eq!(FEEDBACK.load(Ordering::Relaxed), 1);
    assert!(!ui.input("send", Input::Activate));
    copy_next(&mut ui);
    assert_eq!(
        ui.node("file-status").unwrap().control.name(),
        "Text unavailable"
    );
    assert!(ui.input("send", Input::Activate));
    assert_eq!(
        log.borrow()[0].borrow().request.prompt,
        "explain\n\nAttached: window.png\n\nRead these attached files\nwindow.png private/window.png"
    );
}

#[test]
fn window_capture_respects_an_in_flight_upload_and_discarded_result() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    std::fs::write(&path, "draft").unwrap();
    let store = test_store().with_window_capture(|| Ok(Some(captured())), |_| {});
    let (mut ui, log) = window_with_store(Some(store));
    choose(&mut ui, vec![path]);
    let original = ui.take_requests().pop().unwrap();
    assert!(ui.input("capture", Input::Activate));
    copy_next(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("remove-file", Input::Activate));
    assert!(ui.complete(original.run().unwrap()));
    copy_next(&mut ui);
    assert!(ui.input("send", Input::Activate));
    let prompt = log.borrow()[0].borrow().request.prompt.clone();
    assert!(prompt.ends_with("notes.md private/notes.md\nwindow.png private/window.png"));
    assert!(!prompt.contains("window-text"));
    assert!(ui.input("capture", Input::Activate));
    let request = ui.take_requests().pop().unwrap();
    drop(ui);
    assert!(request.run().is_none());
    let (plain, _) = window_with_store(Some(test_store()));
    assert!(plain.node("capture").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn window_capture_fits_beside_saved_prompts_during_queue_and_resume() {
    let store = test_store().with_window_capture(|| Ok(None), |_| {});
    let (mut ui, _log) = window_with_store(Some(store));
    for state in ["Send", "Interrupt", "Queue", "Resume", "Save"] {
        match state {
            "Save" => assert!(ui.input("queued", Input::Open(1))),
            "Interrupt" => send(&mut ui, "first"),
            "Queue" => assert!(ui.input("draft", Input::Edit("second".into()))),
            "Resume" => {
                assert!(ui.input("send", Input::Activate));
                assert!(ui.input("send", Input::Activate));
            }
            _ => {}
        }
        assert_eq!(ui.node("send").unwrap().control.name(), state);
        for width in [320., 340., 350., 390., 403., 404., 452., 680., 1280.] {
            ui.resize(width, 740.);
            let mut edge = 0.;
            for key in ["attach", "capture", "stash", "model", "send"] {
                let rect = ui.node(key).unwrap().bounds;
                assert!(
                    rect.x >= edge
                        && file_control_fits(key, width, rect.width, rect.height)
                        && rect.width >= rect.height
                        && rect.x + rect.width <= width - 12.,
                    "{state} {width} {key} {rect:?}"
                );
                edge = rect.x + rect.width;
            }
        }
    }
}

#[test]
fn sent_and_question_files_open_in_the_desktop_file_viewer() {
    fn upload(name: &str) -> String {
        std::env::temp_dir()
            .join("uploads")
            .join(name)
            .to_str()
            .unwrap()
            .into()
    }

    fn viewer() -> (Session<Sidebar>, Log) {
        let store = FileStore::new(
            |name, _| {
                Ok(UploadedFile {
                    name: name.into(),
                    path: upload(&format!("copy-{name}")),
                })
            },
            |path| std::path::Path::new(path).starts_with(std::env::temp_dir().join("uploads")),
        );
        let (mut model, log) = test_model(Some(store));
        model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
        (Session::new(model, 1280., 740.), log)
    }

    fn file_action(ui: &Session<Sidebar>, name: &str) -> (u64, Action) {
        let Control::Document { text, actions, .. } = &ui.node("reply").unwrap().control else {
            panic!("expected transcript")
        };
        let action = actions
            .iter()
            .find(|a| a.name == format!("Open {name}"))
            .expect("attachment name should open the file viewer");
        let units: Vec<_> = text.text().encode_utf16().collect();
        assert_eq!(
            String::from_utf16(&units[action.utf16.clone()]).unwrap(),
            name
        );
        (action.id(), action.action.clone())
    }

    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("notes.txt");
    std::fs::write(&path, "hello").unwrap();
    let (mut ui, log) = viewer();
    choose(&mut ui, vec![path]);
    copy_next(&mut ui);
    send(&mut ui, "🍊 Review this");
    let turn = log.borrow()[0].clone();
    turn.borrow_mut().send(Event::Text("Reading".into()));
    ui.poll_local(|| {});
    turn.borrow_mut().send(Event::Files(vec![UploadedFile {
        name: "answer🍊.html".into(),
        path: upload("answer.html"),
    }]));
    ui.poll_local(|| {});
    assert!(!reply(&ui).text().contains("uploads"));
    let (sent, _) = file_action(&ui, "notes.txt");
    let (question, _) = file_action(&ui, "answer🍊.html");
    assert!(ui.input("reply", Input::Open(sent)));
    assert_eq!(ui.node("panel-path").unwrap().control.name(), "notes.txt");
    let stale = work(&mut ui).pop().expect("pending file read");
    assert!(ui.input("reply", Input::Open(question)));
    assert!(stale.run().is_none());
    assert!(ui.node("panel-loading").is_some());
    assert_eq!(
        ui.node("panel-path").unwrap().control.name(),
        "answer🍊.html"
    );
    turn.borrow_mut().send(Event::Done);
    ui.poll_local(|| {});
    let (sent, _) = file_action(&ui, "notes.txt");
    assert!(ui.input("reply", Input::Open(sent)));
    assert!(ui.node("panel-loading").is_some());
    assert_eq!(ui.node("panel-path").unwrap().control.name(), "notes.txt");
    assert_eq!(log.borrow().len(), 1);
    let (_, stale) = file_action(&ui, "notes.txt");
    assert!(ui.input("draft", Input::Edit("/clear".into())));
    assert!(ui.input("draft", Input::Activate));
    assert!(ui.input("slash-confirm", Input::Activate));
    ui.dispatch(stale);
    assert!(ui.node("panel-path").is_none());
    assert!(ui.node("panel-content").is_none());
}

#[test]
fn attachment_actions_and_reads_do_not_follow_a_thread_switch() {
    let (mut model, log) = test_model(Some(test_store()));
    model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Question");
    log.borrow()[0]
        .borrow_mut()
        .send(Event::Files(vec![UploadedFile {
            name: "answer.txt".into(),
            path: "/uploads/answer.txt".into(),
        }]));
    ui.poll_local(|| {});
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("expected transcript")
    };
    let link = actions
        .iter()
        .find(|a| a.name == "Open answer.txt")
        .expect("missing question file action");
    let (id, action) = (link.id(), link.action.clone());
    assert!(ui.input("reply", Input::Open(id)));
    let stale = work(&mut ui).pop().expect("pending file read");
    assert!(ui.input("new", Input::Activate));
    assert!(stale.run().is_none());
    ui.dispatch(action);
    assert!(ui.node("panel-path").is_none());
    assert!(ui.node("panel-content").is_none());
    assert!(work(&mut ui).is_empty());
}

#[test]
fn question_files_never_read_unapproved_paths() {
    let (mut model, log) = test_model(Some(test_store()));
    model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Question");
    for (i, path) in [
        "https://example.org/a.txt",
        "file:///private/a.txt",
        "//host/a.txt",
        "../a.txt",
        "secret.txt",
        "/outside/a.txt",
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("file-{i}.txt");
        log.borrow()[0]
            .borrow_mut()
            .send(Event::Files(vec![UploadedFile {
                name: name.clone(),
                path: path.into(),
            }]));
        ui.poll_local(|| {});
        let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
            panic!("expected transcript")
        };
        let id = actions
            .iter()
            .find(|a| a.name == format!("Open {name}"))
            .expect("missing question file action")
            .id();
        assert!(ui.input("reply", Input::Open(id)));
        copy_next(&mut ui);
        assert!(ui.node("panel-error").is_some(), "{path}");
        assert!(ui.node("panel-content").is_none());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn composer_ready_attachment_previews_the_private_copy_and_removal_cancels_the_read() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("orchard.txt");
    std::fs::write(&file, "notes").unwrap();
    let store = FileStore::new(
        |name, _| {
            Ok(UploadedFile {
                name: name.into(),
                path: "/fixture/copy.txt".into(),
            })
        },
        |path| path == "/fixture/copy.txt",
    );
    let (mut model, log) = test_model(Some(store));
    model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
    let mut ui = Session::new(model, 1440., 820.);
    assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
    choose(&mut ui, vec![file]);
    assert!(!ui.input("file-name", Input::Activate));
    copy_next(&mut ui);
    assert!(
        ui.input("file-name", Input::Activate),
        "ready composer attachment should open the file panel"
    );
    assert_eq!(ui.node("panel-path").unwrap().control.name(), "orchard.txt");
    assert_eq!(ui.take_focus(), Some("panel-close"));
    let pending = work(&mut ui).pop().expect("upload read");
    assert!(ui.input("remove-file", Input::Activate));
    assert!(pending.run().is_none());
    assert!(ui.node("panel-path").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor { value, .. } if value == "keep 🍊")
    );
    assert!(log.borrow().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn composer_duplicate_attachment_buttons_do_not_retarget_the_next_copy_or_thread() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("orchard.txt");
    std::fs::write(&file, "same").unwrap();
    let store = FileStore::new(
        |name, _| {
            Ok(UploadedFile {
                name: name.into(),
                path: "/fixture/copy.txt".into(),
            })
        },
        |path| path == "/fixture/copy.txt",
    );
    let (mut model, log) = test_model(Some(store));
    model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
    let mut ui = Session::new(model, 1440., 820.);
    choose(&mut ui, vec![file.clone(), file]);
    copy_next(&mut ui);
    copy_next(&mut ui);
    let stale = |key| {
        let Control::Button { action, .. } = &ui.node(key).unwrap().control else {
            panic!("expected chip button")
        };
        action.clone()
    };
    let open = stale("file-name");
    let remove = stale("remove-file");
    let next = stale("file-name-2");
    assert!(ui.input("remove-file", Input::Activate));
    ui.dispatch(open);
    ui.dispatch(remove);
    assert!(ui.node("panel-path").is_none());
    assert!(ui.node("file-name-2").is_none());
    assert!(ui.input("file-name", Input::Activate));
    let read = work(&mut ui).pop().unwrap();
    assert!(ui.input("new", Input::Activate));
    ui.dispatch(next);
    assert!(ui.node("panel-path").is_none());
    assert!(ui.node("file-name").is_none());
    assert!(read.run().is_none());
    assert!(log.borrow().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn composer_revoked_draft_copy_cannot_fall_back_to_a_project_file() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static REVOKED: AtomicBool = AtomicBool::new(false);
    let dir = bruhs_os::temp::tempdir().unwrap();
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "notes").unwrap();
    let store = FileStore::new(
        |name, _| {
            Ok(UploadedFile {
                name: name.into(),
                path: "/fixture/notes.txt".into(),
            })
        },
        |_| !REVOKED.load(Ordering::SeqCst),
    );
    let (mut model, log) = test_model(Some(store));
    model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
    let mut ui = Session::new(model, 1280., 820.);
    choose(&mut ui, vec![file]);
    copy_next(&mut ui);
    assert!(ui.input("file-name", Input::Activate));
    REVOKED.store(true, Ordering::SeqCst);
    copy_next(&mut ui);
    assert!(ui
        .node("panel-error")
        .unwrap()
        .control
        .name()
        .contains("outside Bruhs storage"));
    assert!(ui.node("panel-content").is_none());
    assert!(log.borrow().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn composer_many_draft_files_wrap_switch_pages_and_remove_by_identity() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let paths = (0..24)
        .map(|index| {
            let path = dir.path().join(format!("file-{index}.txt"));
            std::fs::write(&path, "test").unwrap();
            path
        })
        .collect();
    let store = FileStore::new(
        |name, _| {
            Ok(UploadedFile {
                name: name.into(),
                path: format!("/fixture/{name}"),
            })
        },
        |path| path.starts_with("/fixture/"),
    );
    let (mut model, log) = test_model(Some(store));
    model.panel.service = Some(std::sync::Arc::new(crate::panel::tests::TestPanel));
    let mut ui = Session::new(model, 680., 520.);
    choose(&mut ui, paths);
    for _ in 0..24 {
        copy_next(&mut ui);
    }
    assert!(ui.input("file-next", Input::Activate));
    assert_eq!(ui.node("file-name").unwrap().control.name(), "file-0.txt");
    assert_eq!(ui.node("file-size").unwrap().control.name(), "4 B");
    assert!(ui.input("remove-file-2", Input::Activate));
    assert_eq!(ui.node("file-name").unwrap().control.name(), "file-0.txt");
    assert_eq!(ui.node("file-name-2").unwrap().control.name(), "file-2.txt");
    assert!(ui.input("file-prev", Input::Activate));
    assert!(ui
        .node("file-range")
        .unwrap()
        .control
        .name()
        .contains("of 23 files"));
    assert!(log.borrow().is_empty());
}
