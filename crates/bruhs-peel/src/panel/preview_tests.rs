use super::*;
use peel::{Completion, Control, Input, Key, Session, Shortcut};
use std::sync::Mutex;

const DISPLAY_CONTROLS: [Key; 5] = [
    "preview-zoom-in",
    "preview-zoom-out",
    "preview-zoom-reset",
    "preview-appearance",
    "preview-viewport",
];

#[derive(Default)]
struct Preview {
    listeners: Mutex<Vec<Server>>,
    pulls: Mutex<Vec<String>>,
    opened: Mutex<Vec<String>>,
}

impl Backend for Preview {
    fn preview_servers(&self) -> Vec<Server> {
        self.listeners.lock().unwrap().clone()
    }

    fn view_pull(&self, target: &PullTarget) -> Result<crate::chat::PullRequest, String> {
        self.pulls.lock().unwrap().push(target.address().to_owned());
        if target.address().ends_with("/43") {
            return Err("Offline".into());
        }
        Ok(crate::chat::PullRequest {
            number: 42,
            title: "Restore the selected thread".into(),
            url: "https://untrusted.invalid/redirect".into(),
            state: "merged".into(),
        })
    }

    fn open_mail(&self, url: &str) -> Result<(), String> {
        assert!(url.starts_with("mailto:"));
        self.opened.lock().unwrap().push(url.to_owned());
        Ok(())
    }

    fn open_preview(&self, url: &str) -> Result<(), String> {
        assert!(url.starts_with("https://") || url.starts_with("http://"));
        self.opened.lock().unwrap().push(url.to_owned());
        if url == "https://fixture.test/fails" {
            Err("Synthetic browser failure".into())
        } else {
            Ok(())
        }
    }

    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        panic!("preview must not read project files")
    }

    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        panic!("preview must not start a task watcher")
    }

    fn stop(&self, _: &str) -> Result<(), String> {
        panic!("unexpected stop")
    }

    fn dismiss(&self, _: &str) -> Result<(), String> {
        panic!("unexpected dismissal")
    }
}

fn window() -> (Session<Sidebar>, Arc<Preview>) {
    window_with(|_| {})
}

fn window_with(configure: impl FnOnce(&mut Panel)) -> (Session<Sidebar>, Arc<Preview>) {
    let service = Arc::new(Preview::default());
    let mut app = Sidebar::fixture();
    app.panel.service = Some(service.clone());
    configure(&mut app.panel);
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui
        .take_requests()
        .iter()
        .all(|request| request.delay().is_some()));
    (ui, service)
}

fn press(ui: &mut Session<Sidebar>, key: Key) {
    assert!(ui.input(key, Input::Activate), "{key}");
}

fn toggle(ui: &mut Session<Sidebar>, focus: Key) {
    assert!(ui.shortcut(Shortcut::character('j', true, false), Some(focus)));
}

fn ready(ui: &mut Session<Sidebar>) -> Completion<Action> {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1, "expected one preview request");
    let request = requests.pop().unwrap();
    assert!(request.delay().is_none(), "preview must not poll");
    request.run().unwrap()
}

fn finish(ui: &mut Session<Sidebar>) {
    let result = ready(ui);
    assert!(ui.complete(result));
    assert!(ui.take_requests().is_empty());
}

fn address(ui: &Session<Sidebar>) -> &str {
    let Control::Field { value, .. } = &ui.node("preview-url").unwrap().control else {
        panic!("missing preview address")
    };
    value
}

fn enter(ui: &mut Session<Sidebar>, url: &str) {
    assert!(ui.input("preview-url", Input::Edit(url.into())));
    press(ui, "preview-url");
}

#[cfg(target_os = "macos")]
fn page(ui: &Session<Sidebar>, expected: &str) -> (u64, peel::WebOptions) {
    let Control::WebView {
        url,
        revision,
        session,
        ..
    } = &ui.node("preview-page").unwrap().control
    else {
        panic!("missing preview page")
    };
    assert_eq!(url, expected);
    (*revision, *session.options())
}

fn assert_display_controls(ui: &Session<Sidebar>, visible: bool) {
    for key in DISPLAY_CONTROLS {
        assert_eq!(ui.node(key).is_some(), visible, "{key}");
    }
}

fn assert_current(ui: &Session<Sidebar>, expected: &str) {
    assert_eq!(address(ui), expected);
    assert!(ui.node("preview-external").is_some());
    assert!(ui.node("preview-clear").is_some());
    assert!(ui.node("preview-servers").is_none());
    assert_display_controls(ui, cfg!(target_os = "macos"));
    #[cfg(target_os = "macos")]
    page(ui, expected);
    #[cfg(not(target_os = "macos"))]
    {
        assert!(ui.node("preview-page").is_none());
        assert!(ui.node("preview-reload").is_none());
    }
}

fn server(port: u16) -> Server {
    Server {
        port,
        command: "fixture".into(),
        pid: u32::from(port),
    }
}

#[test]
fn panel_preview_launcher_and_shortcut_keep_the_page_until_clear() {
    let (mut ui, service) = window();
    press(&mut ui, "panel-toggle");
    let focus = ui.take_focus();
    assert!(ui.node("panel-preview").is_some());
    assert!(ui.character('p', focus));
    assert_eq!(ui.take_focus(), Some("preview-url"));
    finish(&mut ui);
    assert_display_controls(&ui, false);
    enter(&mut ui, " 5173 ");
    let expected = "http://localhost:5173";
    assert_current(&ui, expected);
    #[cfg(target_os = "macos")]
    {
        let (previous, _) = page(&ui, expected);
        press(&mut ui, "preview-reload");
        assert_ne!(page(&ui, expected).0, previous);
    }
    toggle(&mut ui, "preview-url");
    assert!(ui.node("preview-url").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    toggle(&mut ui, "draft");
    assert_eq!(ui.take_focus(), Some("preview-url"));
    assert_current(&ui, expected);
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "preview-clear");
    assert_eq!(ui.take_focus(), Some("preview-url"));
    assert_eq!(address(&ui), "");
    assert!(ui.node("preview-page").is_none());
    assert!(ui.node("preview-clear").is_none());
    assert_display_controls(&ui, false);
    finish(&mut ui);
    assert!(ui.node("preview-refresh").is_some());
    assert!(service.opened.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
mod display {
    use super::*;
    use peel::{WebAppearance, WebOptions};

    const URL: &str = "https://fixture.test/inspect?q=1#target";
    const DRAFT: &str = "localhost:8080/unsent";

    fn loaded(saved: &str) -> (Session<Sidebar>, u64) {
        let (mut ui, _) = window_with(|panel| {
            panel.restore_browser(Some(serde_json::from_str(saved).unwrap()));
        });
        toggle(&mut ui, "draft");
        finish(&mut ui);
        enter(&mut ui, URL);
        let (revision, _) = page(&ui, URL);
        assert!(ui.input("preview-url", Input::Edit(DRAFT.into())));
        (ui, revision)
    }

    fn assert_display(ui: &Session<Sidebar>, revision: u64, options: WebOptions) {
        assert_eq!(page(ui, URL), (revision, options));
        assert_eq!(address(ui), DRAFT);
    }

    #[test]
    fn panel_preview_zoom_clamps_and_disables_only_the_reached_limit() {
        for (saved, key, limit, reverse, step) in [
            (
                r#"{"zoom_percent":55}"#,
                "preview-zoom-out",
                50,
                "preview-zoom-in",
                60,
            ),
            (
                r#"{"zoom_percent":195}"#,
                "preview-zoom-in",
                200,
                "preview-zoom-out",
                190,
            ),
        ] {
            let (mut ui, revision) = loaded(saved);
            press(&mut ui, key);
            let mut expected = WebOptions {
                zoom_percent: limit,
                ..Default::default()
            };
            assert_display(&ui, revision, expected);
            assert!(matches!(
                &ui.node(key).unwrap().control,
                Control::Button { enabled: false, .. }
            ));
            assert!(!ui.input(key, Input::Activate));
            assert_display(&ui, revision, expected);
            press(&mut ui, reverse);
            expected.zoom_percent = step;
            assert_display(&ui, revision, expected);
            press(&mut ui, "preview-zoom-reset");
            assert_display(&ui, revision, WebOptions::default());
        }
    }

    #[test]
    fn panel_preview_display_changes_survive_hiding_without_navigation_or_draft_loss() {
        let (mut ui, revision) = loaded("{}");
        let mut expected = WebOptions::default();
        assert_display(&ui, revision, expected);
        press(&mut ui, "preview-zoom-in");
        expected.zoom_percent = 110;
        assert_display(&ui, revision, expected);
        press(&mut ui, "preview-viewport");
        expected.viewport = Some((390, 844));
        assert_display(&ui, revision, expected);
        for appearance in [
            WebAppearance::Light,
            WebAppearance::Dark,
            WebAppearance::System,
        ] {
            press(&mut ui, "preview-appearance");
            expected.appearance = appearance;
            assert_display(&ui, revision, expected);
            if appearance == WebAppearance::Dark {
                toggle(&mut ui, "preview-url");
                assert!(ui.node("preview-page").is_none());
                assert_display_controls(&ui, false);
                toggle(&mut ui, "draft");
                assert_display(&ui, revision, expected);
            }
        }
        press(&mut ui, "preview-viewport");
        expected.viewport = None;
        assert_display(&ui, revision, expected);
        assert!(ui.take_requests().is_empty());
    }

    #[test]
    fn panel_preview_viewport_restores_saved_dimensions_after_fill() {
        let (mut ui, revision) = loaded(
            r#"{"viewport":{"mode":"responsive","width":844,"height":390},"zoom_percent":125}"#,
        );
        let mut expected = WebOptions {
            zoom_percent: 125,
            viewport: Some((844, 390)),
            ..Default::default()
        };
        assert_display(&ui, revision, expected);
        press(&mut ui, "preview-viewport");
        expected.viewport = None;
        assert_display(&ui, revision, expected);
        press(&mut ui, "preview-viewport");
        expected.viewport = Some((844, 390));
        assert_display(&ui, revision, expected);
        press(&mut ui, "preview-zoom-out");
        expected.zoom_percent = 115;
        assert_display(&ui, revision, expected);
        press(&mut ui, "preview-zoom-reset");
        expected.zoom_percent = 100;
        assert_display(&ui, revision, expected);
    }

    #[test]
    fn panel_preview_display_controls_stay_hidden_for_pending_and_blocked_settings() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let (mut ui, _) = window_with(|panel| panel.browser_source(dir.path().to_owned()));
        toggle(&mut ui, "draft");
        enter(&mut ui, URL);
        assert!(ui.node("preview-wait").is_some());
        assert_display_controls(&ui, false);
        finish(&mut ui);
        assert!(ui.node("preview-error").is_some());
        assert_display_controls(&ui, false);
    }
}

#[test]
fn panel_preview_rejects_stale_scans_and_listener_clicks() {
    let (mut ui, service) = window();
    *service.listeners.lock().unwrap() = vec![server(4100)];
    toggle(&mut ui, "draft");
    let superseded = ready(&mut ui);
    *service.listeners.lock().unwrap() = vec![server(4101)];
    press(&mut ui, "preview-refresh");
    finish(&mut ui);
    assert!(!ui.complete(superseded));
    let Control::List { rows, activate, .. } = &ui.node("preview-servers").unwrap().control else {
        panic!("missing preview listeners")
    };
    let old = &rows.items()[0];
    assert!(old.label.contains("localhost:4101"));
    let delayed = activate(old.id);
    *service.listeners.lock().unwrap() = vec![server(4102)];
    press(&mut ui, "preview-refresh");
    finish(&mut ui);
    ui.dispatch(delayed);
    assert_eq!(address(&ui), "");
    press(&mut ui, "preview-servers");
    assert_current(&ui, "http://localhost:4102");
    press(&mut ui, "preview-clear");
    let pending = ready(&mut ui);
    assert!(ui.input("preview-url", Input::Edit("localhost:6600".into())));
    press(&mut ui, "preview-go");
    assert!(!ui.complete(pending));
    assert_current(&ui, "http://localhost:6600");
    assert!(service.opened.lock().unwrap().is_empty());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn panel_preview_switching_tabs_or_closing_cancels_scans_and_removal_resets_the_page() {
    let (mut ui, service) = window();
    *service.listeners.lock().unwrap() = vec![server(3000)];
    toggle(&mut ui, "draft");
    let first = ready(&mut ui);
    press(&mut ui, "panel-close");
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(!ui.complete(first));
    assert!(ui.take_focus().is_none());
    press(&mut ui, "panel-toggle");
    let second = ready(&mut ui);
    press(&mut ui, "panel-add");
    press(&mut ui, "panel-files");
    assert_eq!(ui.take_focus(), Some("panel-close"));
    assert!(!ui.complete(second));
    assert!(ui.take_focus().is_none());
    assert!(ui.node("preview-url").is_none());
    press(&mut ui, "panel-preview");
    finish(&mut ui);
    let url = "https://fixture.test/inspect?q=1#target";
    enter(&mut ui, url);
    press(&mut ui, "panel-files");
    press(&mut ui, "panel-preview");
    assert_current(&ui, url);
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "panel-remove");
    assert!(ui.node("preview-url").is_none());
    press(&mut ui, "panel-add");
    press(&mut ui, "panel-preview");
    assert_eq!(address(&ui), "");
    assert!(ui.node("preview-page").is_none());
    finish(&mut ui);
    assert!(service.opened.lock().unwrap().is_empty());
}

#[test]
fn panel_preview_unsafe_targets_never_navigate_or_launch_an_external_application() {
    let (mut ui, service) = window();
    toggle(&mut ui, "draft");
    finish(&mut ui);
    for target in [
        "file:///private/notes",
        "javascript:alert(1)",
        "data:text/plain,fixture",
        "ftp://fixture.test/",
        "//fixture.test",
        "https://alice:secret@fixture.test",
        "http://name@localhost:8080",
        "https://fixture.test/\tpath",
        "http://",
        "localhost:0",
        "65536",
    ] {
        enter(&mut ui, target);
        let error = ui
            .node("preview-error")
            .unwrap_or_else(|| panic!("accepted {target}"));
        assert!(!error.control.name().contains("secret"));
        assert!(ui.node("preview-page").is_none());
        assert!(ui.node("preview-clear").is_none());
        assert!(ui.take_requests().is_empty());
    }
    assert!(service.opened.lock().unwrap().is_empty());
}

#[test]
fn panel_preview_opens_only_the_committed_address_and_rejects_stale_browser_failures() {
    let (mut ui, service) = window();
    toggle(&mut ui, "draft");
    finish(&mut ui);
    let fails = "https://fixture.test/fails";
    let next = "https://fixture.test/ok";
    enter(&mut ui, fails);
    assert!(ui.input("preview-url", Input::Edit(next.into())));
    press(&mut ui, "preview-external");
    ui.input("preview-external", Input::Activate);
    assert!(service.opened.lock().unwrap().is_empty());
    finish(&mut ui);
    assert_eq!(*service.opened.lock().unwrap(), [fails]);
    assert!(ui.node("preview-error").is_some());
    press(&mut ui, "preview-external");
    let pending = ready(&mut ui);
    assert_eq!(address(&ui), next);
    press(&mut ui, "preview-url");
    ui.complete(pending);
    assert!(ui.node("preview-error").is_none());
    assert_current(&ui, next);
    press(&mut ui, "preview-external");
    finish(&mut ui);
    assert_eq!(*service.opened.lock().unwrap(), [fails, fails, next]);
}

#[test]
fn panel_preview_narrow_overlay_keeps_controls_visible_and_restores_draft_focus() {
    let (mut ui, _) = window();
    assert!(ui.input("threads", Input::Open(0)));
    toggle(&mut ui, "draft");
    finish(&mut ui);
    enter(&mut ui, "3000");
    for width in [640., 390., 320.] {
        ui.resize(width, 560.);
        let overlay = ui.dialog_bounds().expect("narrow preview overlay");
        assert!(!ui.input("draft", Input::Edit("covered".into())));
        let controls = [
            "preview-url",
            "preview-go",
            "preview-external",
            "preview-clear",
            "panel-close",
        ]
        .into_iter();
        #[cfg(target_os = "macos")]
        let controls = controls
            .chain(DISPLAY_CONTROLS)
            .chain(["preview-reload", "preview-page"]);
        for key in controls {
            let item = ui.node(key).unwrap().bounds;
            assert!(item.width > 0. && item.height > 0., "{key}");
            assert!(
                item.x >= overlay.x && item.x + item.width <= overlay.x + overlay.width,
                "{key}"
            );
            assert!(
                item.y >= overlay.y && item.y + item.height <= overlay.y + overlay.height,
                "{key}"
            );
        }
        assert_current(&ui, "http://localhost:3000");
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.node("draft").is_some());
}

#[test]
fn panel_files_rejects_a_project_listing_after_switching_to_its_worktree() {
    struct Files;
    impl Backend for Files {
        fn read(&self, root: &str, request: Read) -> Result<Page, String> {
            assert_eq!(root, "/project");
            assert!(matches!(request, Read::Folder(path) if path.is_empty()));
            Ok(Page::Folder(vec![Entry {
                name: "main.rs".into(),
                path: "main.rs".into(),
                directory: false,
            }]))
        }

        fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
            unreachable!()
        }

        fn stop(&self, _: &str) -> Result<(), String> {
            unreachable!()
        }

        fn dismiss(&self, _: &str) -> Result<(), String> {
            unreachable!()
        }
    }

    let mut app = crate::chat::build(
        "Project".into(),
        Some("/project".into()),
        "codex/test".into(),
        Box::new(|_| unreachable!()),
    );
    app.panel.service = Some(Arc::new(Files));
    let thread = app.threads.get_mut(&app.current).unwrap();
    thread
        .reply
        .place_on("/worktree".into(), Some("feature".into()));
    let key = thread.key;
    let mut ui = Session::new(app, 1280., 740.);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    ui.dispatch(Action::Panel(Event::Open(Tool::Files)));
    let listing = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(READ))
        .unwrap()
        .run()
        .unwrap();
    assert!(ui.input("threads", Input::Open(key)));
    assert!(
        !ui.complete(listing),
        "the project file listing crossed into an isolated worktree"
    );
    assert!(ui.node("panel-files-list").is_none());
    let read = ui
        .take_requests()
        .into_iter()
        .find(|job| job.key() == Some(READ))
        .unwrap();
    assert!(ui.complete(read.run().unwrap()));
    assert!(ui.node("panel-error").is_some());
}

fn linked_reply(
    text: &str,
    configure: impl FnOnce(&mut Panel),
) -> (Session<Sidebar>, Arc<Preview>) {
    let mut app = crate::chat::build(
        "Project".into(),
        Some("/project".into()),
        "codex/test".into(),
        Box::new(|_| unreachable!()),
    );
    let host = Arc::new(Preview::default());
    app.panel.service = Some(host.clone());
    configure(&mut app.panel);
    let history = &mut app.threads.get_mut(&app.current).unwrap().reply;
    history.begin("🍊 Show links".into(), vec![]);
    history.apply(crate::chat::Event::Text(text.into()));
    history.finish(false, None);
    let mut ui = Session::new(app, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("keep this draft".into())));
    assert!(ui.take_requests().iter().all(|r| r.delay().is_some()));
    (ui, host)
}

fn link_action(ui: &Session<Sidebar>, caption: &str) -> (u64, Action) {
    let Control::Document { text, actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("expected reply");
    };
    let units: Vec<_> = text.text().encode_utf16().collect();
    let link = actions
        .iter()
        .find(|action| String::from_utf16(&units[action.utf16.clone()]).unwrap() == caption)
        .expect("safe Markdown links must be actionable across styled text");
    (link.id(), link.action.clone())
}

#[test]
fn reply_links_open_only_on_explicit_activation_and_preserve_the_draft() {
    let (mut ui, host) = linked_reply(
        "日本語 👩‍💻 [read **this** report](https://fixture.test/report?item=123#top) and [another](https://fixture.test/two).",
        |_| {},
    );
    let (first, stale) = link_action(&ui, "read this report");
    let (second, _) = link_action(&ui, "another");
    assert_ne!(first, second);
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(ui.input("reply", Input::Open(first)));
    finish(&mut ui);
    assert_eq!(
        &*host.opened.lock().unwrap(),
        &["https://fixture.test/report?item=123#top"]
    );
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "keep this draft"
    );
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    ui.dispatch(stale);
    assert!(ui.take_requests().iter().all(|r| r.delay().is_some()));
    assert_eq!(host.opened.lock().unwrap().len(), 1);
}

#[test]
fn reply_links_never_hand_launchers_credentials_or_literal_code_to_the_host() {
    let (mut ui, host) = linked_reply(
        "[shell](file:///tmp/test.command) [app](vscode://file/x) [js](javascript:alert) [relative](./a) [pass](https://user:pass@fixture.test/) [bad](https://host.test:0) [empty](mailto:) `[code](https://fake.invalid)`\n\n> [write](mailto:bo@example.test?subject=Report)",
        |_| {},
    );
    let Control::Document { actions, .. } = &ui.node("reply").unwrap().control else {
        panic!("reply");
    };
    assert_eq!(
        actions
            .iter()
            .filter(|a| a.name.starts_with("Open "))
            .count(),
        1
    );
    let (mail, _) = link_action(&ui, "write");
    assert!(ui.input("reply", Input::Open(mail)));
    finish(&mut ui);
    assert_eq!(
        &*host.opened.lock().unwrap(),
        &["mailto:bo@example.test?subject=Report"]
    );
}

#[test]
fn reply_links_follow_the_stream_across_new_paragraphs_and_completion() {
    use crate::chat::Event::Text;
    let mut app = Sidebar::fixture();
    let thread = app.threads.get_mut(&app.current).unwrap();
    let history = &mut thread.reply;
    let owner = Some(thread.key);
    history.begin("hello".into(), vec![]);
    history.apply(Text("Start".into()));
    history.snapshot(owner);
    history.apply(Text("\n\n<https://fixture.test/a>".into()));
    history.snapshot(owner);
    assert!(history
        .actions()
        .iter()
        .any(|a| a.name == "Open https://fixture.test/a"));
    history.apply(Text("\n\n- [extra](https://fixture.test/b)".into()));
    history.snapshot(owner);
    for completed in [false, true] {
        if completed {
            history.finish(false, None);
        }
        let text = history.snapshot(owner).text();
        let units = text.encode_utf16().collect::<Vec<_>>();
        let links = history
            .actions()
            .iter()
            .filter(|a| a.name.starts_with("Open https://"))
            .map(|link| String::from_utf16(&units[link.utf16.clone()]).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(links, ["https://fixture.test/a", "extra"]);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn reply_links_use_the_saved_preview_session_and_ignore_stale_setting_reads() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let saved = root.path().join("workspace.json");
    std::fs::write(
        &saved,
        br#"{"browser_preferences":{"open_links_in_app":true,"zoom_percent":125}}"#,
    )
    .unwrap();
    let (mut ui, host) = linked_reply("[report](https://fixture.test/report)", |panel| {
        panel.browser_source(saved.clone())
    });
    let (id, _) = link_action(&ui, "report");
    assert!(ui.input("reply", Input::Open(id)));
    let loaded = ready(&mut ui);
    assert!(ui.node("preview-url").is_none());
    assert!(ui.complete(loaded));
    assert_eq!(page(&ui, "https://fixture.test/report").1.zoom_percent, 125);
    assert_eq!(ui.take_focus(), Some("preview-url"));
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "panel-close");
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "keep this draft"
    );
    let (mut ui, host) = linked_reply("[report](https://fixture.test/report)", |panel| {
        panel.browser_source(saved)
    });
    let (id, _) = link_action(&ui, "report");
    assert!(ui.input("reply", Input::Open(id)));
    let loaded = ready(&mut ui);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    ui.complete(loaded);
    assert!(ui.node("preview-url").is_none());
    assert!(host.opened.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn reply_links_fail_closed_when_saved_profile_is_invalid() {
    let (mut ui, host) = linked_reply("[report](https://fixture.test/report)", |panel| {
        panel.restore_browser(Some(
            serde_json::from_str(r#"{"open_links_in_app":true,"default_profile":"bad"}"#).unwrap(),
        ));
    });
    let (id, _) = link_action(&ui, "report");
    assert!(ui.input("reply", Input::Open(id)));
    assert!(ui.node("preview-url").is_none());
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(ui.node("notice").is_some());
    assert!(ui
        .take_requests()
        .iter()
        .all(|request| request.delay().is_some()));
}

#[test]
fn reply_links_open_bare_github_pulls_in_the_review_panel() {
    let (mut ui, host) = linked_reply("[review](https://github.com/example/repo/pull/42)", |_| {});
    let (id, _) = link_action(&ui, "review");
    assert!(ui.input("reply", Input::Open(id)));
    assert!(
        ui.node("panel-pull").is_some(),
        "bare GitHub pull link must open the review panel"
    );
    assert!(host.opened.lock().unwrap().is_empty());
}

fn pull_label(ui: &Session<Sidebar>, key: Key) -> &str {
    let Control::Label { text, .. } = &ui.node(key).unwrap().control else {
        panic!("expected review label");
    };
    text.as_str()
}

#[test]
fn reply_links_review_shows_metadata_and_opens_only_the_selected_url() {
    let (mut ui, host) = linked_reply(
        "[review](https://github.com/example/repo/pull/42/)",
        |panel| {
            panel.restore_browser(Some(
                serde_json::from_str(r#"{"open_links_in_app":true}"#).unwrap(),
            ));
        },
    );
    let (id, _) = link_action(&ui, "review");
    assert!(host.pulls.lock().unwrap().is_empty());
    assert!(ui.input("reply", Input::Open(id)));
    assert_eq!(ui.take_focus(), Some("panel-close"));
    assert_eq!(pull_label(&ui, "pull-heading"), "#42 Loading pull request…");
    finish(&mut ui);
    assert_eq!(pull_label(&ui, "pull-state"), "Merged");
    assert_eq!(
        pull_label(&ui, "pull-heading"),
        "#42 Restore the selected thread"
    );
    assert!(ui.take_focus().is_none());
    assert!(host.opened.lock().unwrap().is_empty());
    ui.resize(420., 540.);
    let open = ui.node("pull-external").unwrap().bounds;
    let heading = ui.node("pull-heading").unwrap().bounds;
    assert!(open.y >= heading.y + heading.height);
    assert!(open.x >= 0. && open.x + open.width <= 420. && open.y + open.height <= 540.);
    press(&mut ui, "pull-external");
    finish(&mut ui);
    let url = "https://github.com/example/repo/pull/42";
    assert_eq!(&*host.pulls.lock().unwrap(), &[url]);
    assert_eq!(&*host.opened.lock().unwrap(), &[url]);
    assert!(ui.shortcut(
        Shortcut::character('w', false, false),
        Some("pull-external")
    ));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("pull-external").is_none());
    assert!(ui.shortcut(Shortcut::character('b', false, true), Some("draft")));
    assert_eq!(pull_label(&ui, "pull-state"), "Merged");
    assert!(ui.take_requests().is_empty());
    assert_eq!(
        ui.model().threads[&ui.model().current].draft,
        "keep this draft"
    );
}

#[test]
fn reply_links_keep_deep_links_and_opted_out_reviews_on_the_browser_route() {
    for url in [
        "https://github.com/example/repo/pull/42#discussion_r7",
        "https://github.com/example/repo/pull/42?diff=split",
        "https://github.com/example/repo/pull/42/files",
        "https://github.com/example/repo/pull/0",
        "https://github.com/example/repo/pull/18446744073709551616",
        "https://github.com/example/repo/issues/42",
        "https://github.com.invalid/example/repo/pull/42",
        "https://github.com:8443/example/repo/pull/42",
        "https://github.com/example/repo/pull/42",
    ] {
        let (mut ui, host) = linked_reply(&format!("[review]({url})"), |panel| {
            panel.external_pulls = url == "https://github.com/example/repo/pull/42";
        });
        let (id, _) = link_action(&ui, "review");
        assert!(ui.input("reply", Input::Open(id)));
        finish(&mut ui);
        assert_eq!(&*host.opened.lock().unwrap(), &[url], "{url}");
        assert!(host.pulls.lock().unwrap().is_empty());
    }
}

#[cfg(target_os = "macos")]
#[test]
fn reply_links_respect_preview_when_native_review_is_disabled() {
    let url = "https://github.com/example/repo/pull/42";
    let (mut ui, host) = linked_reply(&format!("[review]({url})"), |panel| {
        panel.external_pulls = true;
        panel.restore_browser(Some(
            serde_json::from_str(r#"{"open_links_in_app":true}"#).unwrap(),
        ));
    });
    let (id, _) = link_action(&ui, "review");
    assert!(ui.input("reply", Input::Open(id)));
    assert_current(&ui, url);
    assert!(host.pulls.lock().unwrap().is_empty());
    assert!(host.opened.lock().unwrap().is_empty());
}

#[test]
fn reply_links_reject_superseded_reviews_and_stale_external_buttons() {
    let (mut ui, host) = linked_reply(
        "[first](https://github.com/example/repo/pull/42) [second](https://github.com/example/repo/pull/43)", |_| {});
    let (first, _) = link_action(&ui, "first");
    let (second, _) = link_action(&ui, "second");
    assert!(ui.input("reply", Input::Open(first)));
    let stale = ready(&mut ui);
    let Control::Button { action, .. } = &ui.node("pull-external").unwrap().control else {
        panic!("review link")
    };
    let old = action.clone();
    assert!(ui.input("reply", Input::Open(second)));
    finish(&mut ui);
    ui.complete(stale);
    ui.dispatch(old);
    assert!(ui.take_requests().is_empty());
    assert_eq!(pull_label(&ui, "pull-heading"), "#43 Offline");
    assert!(host.opened.lock().unwrap().is_empty());
    assert!(ui.input("reply", Input::Open(first)));
    let stale = ready(&mut ui);
    press(&mut ui, "panel-remove");
    ui.complete(stale);
    assert!(ui.node("panel-pull").is_none());
    assert!(ui.input("reply", Input::Open(first)));
    let stale = ready(&mut ui);
    ui.dispatch(Action::NewThread {
        inherit_project: true,
    });
    ui.complete(stale);
    assert!(ui.model().panel.pull.is_none());
    assert!(ui.node("pull-heading").is_none());
}

#[test]
fn reply_links_copy_commands_only_read_the_visible_review() {
    use bruhs_models::logic::keybindings::{default_keybindings, Keybinding};
    use std::{cell::RefCell, rc::Rc};
    let mut app = crate::chat::build(
        "Project".into(),
        Some("/project".into()),
        "codex/test".into(),
        Box::new(|_| unreachable!()),
    );
    app.panel.service = Some(Arc::new(Preview::default()));
    let url = "https://github.com/example/repo/pull/42";
    let history = &mut app.threads.get_mut(&app.current).unwrap().reply;
    history.begin("Show links".into(), vec![]);
    history.apply(crate::chat::Event::Text(format!("[review]({url})")));
    history.finish(false, None);
    let mut bindings = default_keybindings();
    for (key, command) in [
        ("mod+alt+u", "pull.copyLink"),
        ("mod+alt+i", "pull.copyNumber"),
    ] {
        bindings.push(Keybinding {
            key: key.into(),
            command: command.into(),
            when: None,
        });
    }
    app.keybindings = crate::dock::keyboard::Shortcuts::new(bindings);
    let mut ui = Session::new(app, 1280., 740.);
    let writes = Rc::new(RefCell::new(Vec::new()));
    let sink = writes.clone();
    ui.set_clipboard_writer(move |value| {
        sink.borrow_mut().push(value.to_owned());
        true
    });
    let (id, _) = link_action(&ui, "review");
    assert!(ui.input("reply", Input::Open(id)));
    let copy_link = Shortcut::character('u', false, true);
    assert!(
        ui.shortcut(copy_link, Some("draft")),
        "Peel ignored the saved pull.copyLink shortcut"
    );
    assert!(ui.shortcut(Shortcut::character('i', false, true), Some("panel-close")));
    assert_eq!(*writes.borrow(), [url, "#42"]);
    press(&mut ui, "panel-close");
    assert!(ui.shortcut(copy_link, Some("draft")));
    assert_eq!(*writes.borrow(), [url, "#42"]);
    assert!(ui.node("notice").is_some());
}

#[test]
fn apple_palette_copy_pull_actions_follow_the_visible_review() {
    use std::{cell::RefCell, rc::Rc};
    let url = "https://github.com/example/repo/pull/42";
    let (mut ui, host) = linked_reply(&format!("[review]({url})"), |_| {});
    let writes = Rc::new(RefCell::new(Vec::new()));
    let sink = writes.clone();
    ui.set_clipboard_writer(move |text| {
        sink.borrow_mut().push(text.to_owned());
        true
    });
    let (id, _) = link_action(&ui, "review");
    assert!(ui.input("reply", Input::Open(id)));
    for query in ["Copy pull request link", "Copy pull request number"] {
        assert!(ui.shortcut(Shortcut::character('k', false, false), Some("panel-close")));
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(
            ui.input("command-query", Input::Activate),
            "missing palette action {query}"
        );
        assert_eq!(ui.take_focus(), Some("panel-close"));
    }
    press(&mut ui, "panel-close");
    assert!(ui.shortcut(Shortcut::character('k', false, false), Some("draft")));
    assert!(ui.input("command-query", Input::Edit("Copy pull request".into())));
    assert!(ui.node("command-empty").is_some());
    assert_eq!(*writes.borrow(), [url, "#42"]);
    assert!(host.opened.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn panel_launcher_keeps_open_tabs_out_of_add_at_minimum_width() {
    let (mut ui, _) = window();
    press(&mut ui, "panel-toggle");
    press(&mut ui, "panel-diff");
    press(&mut ui, "panel-add");
    press(&mut ui, "panel-files");
    for width in [768., 640., 1280.] {
        ui.resize(width, 740.);
        press(&mut ui, "panel-add");
        assert!(
            ui.node("panel-diff").is_none(),
            "Add must not offer an existing tab at minimum width"
        );
        assert!(ui.node("panel-files").is_none());
        assert_eq!(ui.take_focus(), Some("panel-tasks"));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("panel-add"));
        press(&mut ui, "panel-diff");
        press(&mut ui, "panel-files");
    }
    ui.resize(768., 740.);
    press(&mut ui, "panel-remove");
    assert!(ui.node("panel-files").is_none());
    press(&mut ui, "panel-remove");
    assert_eq!(ui.take_focus(), Some("panel-diff"));
    assert!(ui.node("panel-files").is_some());
    assert!(ui.node("panel-remove").is_none());
}

#[cfg(target_os = "macos")]
#[test]
fn panel_launcher_closes_inactive_tab_without_disrupting_preview() {
    let (mut ui, service) = window();
    press(&mut ui, "panel-toggle");
    press(&mut ui, "panel-files");
    press(&mut ui, "panel-add");
    press(&mut ui, "panel-preview");
    let scan = ready(&mut ui);
    assert!(
        ui.input("panel-remove-files", Input::Activate),
        "Inactive Files must have its own close action"
    );
    assert!(ui.node("panel-files").is_none());
    assert!(ui.complete(scan));
    assert!(ui.take_requests().is_empty());
    let url = "https://fixture.test/inspection";
    enter(&mut ui, url);
    press(&mut ui, "panel-close");
    press(&mut ui, "panel-toggle");
    assert_current(&ui, url);
    assert!(ui.take_requests().is_empty());
    assert!(service.opened.lock().unwrap().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn panel_launcher_reveals_the_selected_tab_and_ignores_covered_close_actions() {
    let mut app = Sidebar::fixture();
    app.panel.service = Some(Arc::new(Preview::default()));
    let mut ui = Session::with_scroll_areas(app, 1280., 740.);
    press(&mut ui, "panel-toggle");
    press(&mut ui, "panel-diff");
    press(&mut ui, "panel-add");
    press(&mut ui, "panel-files");
    let remove = || Action::Panel(Event::Remove(Tool::Files));
    press(&mut ui, "panel-close");
    ui.dispatch(remove());
    press(&mut ui, "panel-toggle");
    press(&mut ui, "panel-add");
    ui.dispatch(remove());
    assert!(ui.dismiss_dialog());
    for width in [1280., 850., 768., 640., 768., 1280.] {
        ui.resize(width, 740.);
        let close = ui.node("panel-remove").unwrap();
        let active = ui.node("panel-files").unwrap();
        let diff = ui.node("panel-diff").unwrap();
        assert_eq!(active.scroll, close.scroll);
        assert_eq!(active.scroll, diff.scroll);
        for key in ["panel-add", "panel-close"] {
            let button = ui.node(key).unwrap();
            assert!(button.scroll.is_none());
            assert_eq!(button.bounds.width, 24.);
            assert!(button.bounds.x + button.bounds.width <= width);
        }
        if let Some(key) = active.scroll {
            let strip = ui.scroll_areas().iter().find(|s| s.key == key).unwrap();
            assert_eq!(strip.label, "Panel tabs");
            assert!(strip.content_width > strip.viewport.width);
            assert!(close.bounds.x + close.bounds.width <= strip.viewport.width);
            assert!(ui.input("panel-files", Input::Right));
            assert_eq!(ui.take_focus(), Some("panel-diff"));
            assert!(ui.input("panel-diff", Input::Left));
            assert_eq!(ui.take_focus(), Some("panel-files"));
        } else {
            assert_ne!(width, 768.);
            assert!(diff.bounds.x < active.bounds.x);
        }
    }
}
