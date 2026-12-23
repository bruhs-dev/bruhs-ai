use peel::{edit, App, Control, Input, Request, Session};
use std::time::{Duration, Instant};

pub(super) fn take_work<M: App>(ui: &mut Session<M>) -> Vec<Request<M::Action>> {
    let (background, rest): (Vec<_>, Vec<_>) = ui.take_requests().into_iter().partition(|read| {
        matches!(
            read.key(),
            Some(
                "workspace-trust"
                    | "worktree-repo-defaults"
                    | "folder-editors"
                    | "setup-ready-agents"
                    | "git-summary"
                    | "sidebar-project-icons"
            )
        )
    });
    for read in background {
        if let Some(done) = read.run() {
            ui.complete(done);
        }
    }
    rest
}

pub(super) fn wait_for(ui: &mut Session<impl App>, ready: impl Fn(&str, &str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        ui.poll_local(|| {});
        let title = ui.node("send").expect("send button").control.name();
        let text = super::reply(ui);
        if ready(title, &text) {
            return text;
        }
        assert!(Instant::now() < deadline, "{title}: {text}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn wait_setup(ui: &mut Session<impl App>, expected: Option<&str>) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        ui.poll_local(|| {});
        let label = ui.node("setup-title").map(|n| n.control.name());
        if label == expected
            && !ui
                .node("setup-check")
                .is_some_and(|n| matches!(&n.control, Control::Button { enabled: false, .. }))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "found {label:?}, expected {expected:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[track_caller]
pub(super) fn submit(ui: &mut Session<impl App>, case: &str) {
    let text = format!("FIXTURE_CASE={case}");
    let end = text.len();
    assert!(ui.input("draft", Input::Edit(text)));
    assert!(ui
        .editor_command("draft", end..end, edit::Command::Enter)
        .is_some());
}

#[track_caller]
pub(super) fn complete_folder_read(ui: &mut Session<impl App>) {
    let mut reads = take_work(ui);
    assert_eq!(reads.len(), 1);
    let read = reads.pop().expect("folder read request");
    assert!(ui.complete(read.run().expect("folder read was cancelled")));
}

#[test]
fn peel_question_uploads_preview_locally_and_revalidate_on_refresh() {
    use super::{chat, panel, Event, Turn};
    use std::{fs, task};

    struct Recorded(std::vec::IntoIter<Event>);
    impl Turn for Recorded {
        fn poll_event(&mut self, _: &mut task::Context<'_>) -> task::Poll<Event> {
            task::Poll::Ready(self.0.next().expect("fixture event"))
        }
    }

    super::isolated_window(
        "tests::reads::peel_question_uploads_preview_locally_and_revalidate_on_refresh",
        |home, runtime, app| {
            let html = "<script>throw 'never run'</script><h1>Answer</h1>";
            let page = bruhs_core::write_upload("answer.html", html.as_bytes()).unwrap();
            let image = bruhs_core::write_upload(
                "chart.png",
                include_bytes!("../../../assets/search-engines/bing.png"),
            )
            .unwrap();
            let services = chat::DesktopServices::from(chat::FileStore::new(
                bruhs_core::write_upload,
                bruhs_core::is_upload_path,
            ))
            .with_panel(panel::Tools(runtime.handle().clone(), app));
            let files = vec![page.clone(), image];
            let model = chat::desktop_with_files(
                None,
                None,
                "codex/fixture".into(),
                |_| unreachable!(),
                None,
                services,
                move |_| {
                    Box::new(Recorded(
                        vec![Event::Files(files.clone()), Event::Done].into_iter(),
                    ))
                },
            )
            .unwrap();
            let mut ui = Session::new(model, 1280., 740.);
            assert!(ui.input("draft", Input::Edit("Show the files".into())));
            assert!(ui.input("send", Input::Activate));
            for _ in 0..2 {
                ui.poll_local(|| {});
            }
            let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
                panic!("expected transcript")
            };
            let link = |name: &str| {
                actions
                    .iter()
                    .find(|a| a.name == name)
                    .expect("question upload should have a file viewer action")
                    .id()
            };
            let chart = link("Open chart.png");
            let answer = link("Open answer.html");
            assert!(ui.input("reply", Input::Open(chart)));
            complete_folder_read(&mut ui);
            assert!(ui.node("panel-image").is_some());
            assert!(ui.input("reply", Input::Open(answer)));
            complete_folder_read(&mut ui);
            assert!(ui.node("panel-image").is_none());
            let Control::Document { text, .. } = &ui.node("panel-content").unwrap().control else {
                panic!("expected HTML source")
            };
            assert_eq!(text.text(), html);
            assert!(ui
                .node("panel-note")
                .unwrap()
                .control
                .name()
                .contains("Scripts"));
            let outside = home.join("private.html");
            fs::write(&outside, "private").unwrap();
            fs::remove_file(&page.path).unwrap();
            std::os::unix::fs::symlink(outside, &page.path).unwrap();
            assert!(ui.input("panel-refresh", Input::Activate));
            complete_folder_read(&mut ui);
            assert!(ui.node("panel-error").is_some());
            assert!(ui.node("panel-content").is_none());
        },
    );
}

pub(super) fn cancel_folder_change(ui: &mut Session<impl App>) {
    complete_folder_read(ui);
    if cfg!(target_os = "macos") {
        assert_eq!(ui.node("folders").expect("folder list").selected, None);
        assert!(ui.input("project-path", Input::Down));
    }
    let old_folder = ui
        .node("folders")
        .expect("folder list")
        .selected
        .expect("highlighted folder");
    assert!(ui.input("project-path", Input::Edit("~/other".into())));
    assert!(ui.take_requests().is_empty(), "refilter in memory");
    if cfg!(target_os = "macos") {
        assert!(ui.input("project-path", Input::Down));
    }
    assert!(ui.input("project-path", Input::Activate));
    complete_folder_read(ui);
    assert!(!ui.input("folders", Input::Open(old_folder)));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("use-folder", Input::Activate));
    let stale = ui
        .take_requests()
        .pop()
        .expect("choose folder")
        .run()
        .expect("pending folder selection");
    assert!(ui.input("project-path", Input::Cancel));
    assert!(!ui.complete(stale));
}
