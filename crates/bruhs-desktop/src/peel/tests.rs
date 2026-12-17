use super::*;
use peel::{edit, App, Control, Input, Session};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    process::Command,
    time::{Duration, Instant},
};

const FIXTURE: &str = include_str!("../../../../bench/workbench/fixture_codex.py");
fn recording_fixture() -> String {
    FIXTURE.replace(
        "prompt = sys.stdin.read()",
        r#"prompt = sys.stdin.read()
    (home / "last-prompt").write_text(prompt, encoding="utf-8")"#,
    )
}

const WRAPPER: &str = r#"#!/bin/sh
if [ "$1" = login ]; then
    echo "$*" >> "$HOME/setup-log"
    if [ "$2" = status ]; then
        if [ -f "$HOME/signed-in" ]; then echo "Logged in using ChatGPT"; else echo "Not logged in"; exit 1; fi
    elif [ -f "$HOME/allow-login" ]; then
        : > "$HOME/signed-in"
    else
        echo "fixture declined" >&2
        exit 1
    fi
    exit 0
fi
if [ "$2" = debug ] && [ "$3" = models ]; then
    echo '{"models":[{"slug":"fixture-silver","display_name":"Fixture Silver","default_reasoning_level":"low","supported_reasoning_levels":[{"effort":"low"},{"effort":"high"}]}]}'
    exit 0
fi
exec /usr/bin/python3 -I "$HOME/fixture_codex.py" "$@"
"#;

fn reply(ui: &Session<impl App>) -> String {
    let Control::Document { text, .. } = &ui.node("reply").expect("reply").control else {
        panic!("no transcript")
    };
    text.text()
}

fn wait_for(ui: &mut Session<impl App>, ready: impl Fn(&str, &str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        ui.poll_local(|| {});
        let title = ui.node("send").expect("send button").control.name();
        let text = reply(ui);
        if ready(title, &text) {
            return text;
        }
        assert!(Instant::now() < deadline, "{title}: {text}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_setup(ui: &mut Session<impl App>, expected: Option<&str>) {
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
fn submit(ui: &mut Session<impl App>, case: &str) {
    let text = format!("FIXTURE_CASE={case}");
    let end = text.len();
    assert!(ui.input("draft", Input::Edit(text)));
    assert!(ui
        .editor_command("draft", end..end, edit::Command::Enter)
        .is_some());
}

#[track_caller]
fn complete_folder_read(ui: &mut Session<impl App>) {
    let mut reads = ui.take_requests();
    assert_eq!(reads.len(), 1);
    let read = reads.pop().expect("folder read request");
    assert!(ui.complete(read.run().expect("folder read was cancelled")));
}

#[test]
fn peel_provider_lifecycle() {
    if env::var_os("BRUHS_PEEL_FIXTURE_CHILD").is_none() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let bin = root.join("bin");
        fs::create_dir(&bin).unwrap();
        fs::create_dir(root.join("project")).unwrap();
        fs::create_dir(root.join("other café")).unwrap();
        fs::write(root.join("fixture_codex.py"), recording_fixture()).unwrap();
        fs::write(bin.join("codex"), WRAPPER).unwrap();
        fs::set_permissions(bin.join("codex"), fs::Permissions::from_mode(0o700)).unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .args(["--exact", "tests::peel_provider_lifecycle", "--nocapture"])
            .current_dir(&root)
            .env_clear()
            .env("BRUHS_PEEL_FIXTURE_CHILD", "1")
            .env("HOME", &root)
            .env("PATH", &bin)
            .env("CODEX_HOME", root.join("codex"))
            .env("CLAUDE_CONFIG_DIR", root.join("claude"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("BRUHS_WORKBENCH_DIR", root.join("workbench"))
            .env("BRUHS_ATTACHMENTS_DIR", root.join("attachments"))
            .env("BRUHS_DESKTOP_STATE_FILE", root.join("desktop-state.json"))
            .env("BRUHS_FIXTURE_LOG", root.join("calls.jsonl"))
            .status()
            .unwrap();
        assert!(status.success());
        assert!(
            root.join("calls.jsonl").is_file(),
            "the child test must run"
        );
        return;
    }
    let home = env::current_dir().unwrap();
    assert_eq!(env::var_os("HOME").unwrap(), home.as_os_str());
    assert_eq!(env::var_os("PATH").unwrap(), home.join("bin").as_os_str());
    let exe = bruhs_os::which("codex").unwrap();
    assert_eq!(exe, home.join("bin/codex"));
    assert_eq!(fs::read_to_string(exe).unwrap(), WRAPPER);
    assert_eq!(
        fs::read_to_string("fixture_codex.py").unwrap(),
        recording_fixture()
    );
    let app = AppState::builder()
        .thread_waits(true)
        .secret_store(bruhs_core::secrets::SecretStore::in_memory())
        .connections(bruhs_core::connections::Connections::in_memory())
        .build();
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let app = Arc::new(app);
    let state = home.join("desktop-state.json");
    assert_eq!(
        bruhs_core::delivery::writer::desktop_state_file().as_ref(),
        Some(&state)
    );
    for (destination, label, enabled) in [
        (serde_json::json!("off"), "Dictation off", false),
        (serde_json::json!("compatible"), "Dictate with server", true),
        (
            serde_json::json!({"cloud":"openai"}),
            "Dictate with cloud provider",
            true,
        ),
        (serde_json::json!("local"), "Dictate locally", true),
        (serde_json::json!("unknown"), "Dictation off", false),
    ] {
        let saved = serde_json::json!({
            "dictation_prefs": {"destination": destination, "shortcut_mode": "hold"},
            "keybinding_schema": 1,
            "keybindings": [{"key":"mod+alt+v","command":"voice.dictate","when":"composerFocus"}],
            "threads": [{"id": "private-thread", "title": "Do not import"}],
            "unknown": [1, 2, 3]
        })
        .to_string();
        fs::write(&state, &saved).unwrap();
        let window = desktop(
            runtime.handle().clone(),
            app.clone(),
            Some(Path::new("project")),
            "codex/fixture".parse().unwrap(),
        )
        .unwrap();
        let mut check = Session::new(window, 1280., 740.);
        let mic = &check.node("dictate").unwrap().control;
        assert_eq!(mic.name(), label);
        assert!(matches!(mic, Control::Button { enabled: actual, .. } if *actual == enabled));
        let key = peel::Shortcut::character('v', false, true);
        assert!(!check.shortcut(key, Some("filter")));
        assert_eq!(
            check.press_shortcut(key, Some("draft"), 9, false, |_| {
                Some((String::new(), 0..0))
            }),
            enabled
        );
        assert_eq!(check.dialog_bounds().is_some(), enabled);
        assert_eq!(check.release_shortcut(peel::ShortcutRelease::Alt), enabled);
        assert!(check.dialog_bounds().is_none());
        if !enabled {
            assert!(!check.input("dictate", Input::Activate));
            assert!(check.dialog_bounds().is_none());
        }
        drop(check);
        assert_eq!(fs::read_to_string(&state).unwrap(), saved);
    }
    fs::remove_file(state).unwrap();
    let model = desktop(
        runtime.handle().clone(),
        app.clone(),
        Some(Path::new("project")),
        "codex/fixture".parse().unwrap(),
    )
    .unwrap();
    let mut ui = Session::new(model, 1280., 740.);
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(!Path::new("calls.jsonl").exists());
    assert!(
        ui.node("setup-title").is_some(),
        "initial account check missing"
    );
    wait_setup(&mut ui, Some("Sign in to Codex"));
    assert!(ui.input("draft", Input::Edit("draft 🍊".into())));
    assert!(ui.input("setup-check", Input::Activate));
    assert!(!ui.input("setup-check", Input::Activate));
    wait_setup(&mut ui, Some("Sign in to Codex"));
    assert!(ui.input("setup-login", Input::Activate));
    assert!(!ui.input("setup-login", Input::Activate));
    wait_setup(&mut ui, Some("Codex sign-in didn’t finish"));
    assert_eq!(
        ui.node("setup-command")
            .expect("login command")
            .control
            .name(),
        "codex login"
    );
    assert!(ui.node("setup-copy").is_some());
    fs::write("allow-login", "").unwrap();
    assert!(ui.input("setup-login", Input::Activate));
    wait_setup(&mut ui, None);
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="draft 🍊")
    );
    assert_eq!(
        fs::read_to_string("setup-log")
            .unwrap()
            .lines()
            .filter(|l| *l == "login")
            .count(),
        2
    );
    assert!(!Path::new("calls.jsonl").exists());
    assert_eq!(
        ui.node("attach").expect("live file picker").control.name(),
        "Attach files"
    );
    assert_eq!(
        ui.node("dictate").expect("live microphone").control.name(),
        "Dictate locally"
    );
    #[cfg(target_os = "macos")]
    assert_eq!(
        ui.node("capture")
            .expect("live window capture")
            .control
            .name(),
        "Capture a window"
    );
    #[cfg(not(target_os = "macos"))]
    assert!(ui.node("capture").is_none());
    let original = home.join("notes café.md");
    fs::write(&original, "Synthetic attachment").unwrap();
    assert!(ui.input("attach", Input::Activate));
    let picker = ui.take_file_prompt().unwrap();
    assert!(ui.complete(picker.finish(Ok(vec![original.clone()])).unwrap()));
    assert!(!ui.input("send", Input::Activate));
    let upload = ui
        .take_requests()
        .into_iter()
        .find(|job| job.delay().is_none())
        .unwrap();
    assert!(ui.complete(upload.run().unwrap()));
    fs::remove_file(&original).unwrap();
    let copy = fs::read_dir(home.join("attachments"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(fs::read_to_string(&copy).unwrap(), "Synthetic attachment");
    submit(&mut ui, "blocked");
    wait_for(&mut ui, |title, text| {
        title == "Interrupt" && text.contains("Inspecting fixture")
    });
    let prompt = fs::read_to_string("last-prompt").unwrap();
    assert!(prompt.contains(&format!("FIXTURE_CASE=blocked\n\nAttached: notes café.md\n\nRead these attached files\nnotes café.md {}", copy.display())), "{prompt}");
    assert!(!prompt.contains(original.to_str().unwrap()));
    let visible = reply(&ui);
    assert_eq!(visible.matches("notes café.md").count(), 1);
    assert!(!visible.contains(copy.to_str().unwrap()));
    assert!(!ui.input("project-crumb", Input::Activate));
    submit(&mut ui, "success");
    assert!(ui.input("send", Input::Activate));
    assert_eq!(ui.node("send").unwrap().control.name(), "Resume");
    assert!(reply(&ui).contains("Stopped"));
    assert!(ui.input("model", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("silver".into())));
    let read = ui.take_requests().pop().expect("model discovery");
    assert!(ui.complete(read.run().expect("catalog available")));
    assert!(ui.input("model-query", Input::Activate));
    assert!(ui.input("model-options", Input::Down));
    assert!(ui.input("model-options", Input::Activate));
    assert!(ui.input("close-model", Input::Activate));
    assert_eq!(ui.node("model").unwrap().control.name(), "Fixture Silver");
    assert_eq!(ui.node("effort").unwrap().control.name(), "High");
    assert!(!ui.input("project-crumb", Input::Activate));
    assert!(ui.input("send", Input::Activate));
    let answer = wait_for(&mut ui, |title, _| title == "Send");
    assert_eq!(
        answer.matches("Verified final answer").count(),
        1,
        "{answer}"
    );
    submit(&mut ui, "failed_exit");
    let error = wait_for(&mut ui, |title, _| title == "Send");
    assert!(error.contains("Intentional fixture failure"), "{error}");
    assert!(ui.input("new", Input::Activate));
    submit(&mut ui, "success");
    let other = wait_for(&mut ui, |title, _| title == "Send");
    assert!(
        other.contains("Verified final answer") && !other.contains("blocked"),
        "{other}"
    );
    assert!(ui.input("threads", Input::Open(0)));
    assert_eq!(reply(&ui), error);
    assert!(ui.input("draft", Input::Edit("FIXTURE_CASE=success".into())));
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.input("browse-project", Input::Activate));
    complete_folder_read(&mut ui);
    let old_folder = ui.node("folders").unwrap().selected.unwrap();
    assert!(ui.input("project-path", Input::Edit("~/other".into())));
    assert!(ui.take_requests().is_empty(), "refilter in memory");
    assert!(ui.input("project-path", Input::Activate));
    complete_folder_read(&mut ui);
    assert!(!ui.input("folders", Input::Open(old_folder)));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("use-folder", Input::Activate));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("project-path", Input::Cancel));
    assert!(!ui.complete(stale));
    assert_eq!(ui.node("project-crumb").unwrap().control.name(), "project");
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.input("browse-project", Input::Activate));
    assert!(ui.input("project-path", Input::Edit("~/missing".into())));
    assert!(ui.input("use-folder", Input::Activate));
    complete_folder_read(&mut ui);
    assert!(ui.node("folder-error").is_some());
    assert!(ui.input("project-path", Input::Edit("~/other café".into())));
    assert!(ui.input("use-folder", Input::Activate));
    complete_folder_read(&mut ui);
    assert_eq!(reply(&ui), error);
    wait_setup(&mut ui, None);
    assert_eq!(
        ui.node("project-crumb").unwrap().control.name(),
        "other café"
    );
    assert_eq!(
        fs::read_to_string("calls.jsonl").unwrap().lines().count(),
        4
    );
    assert!(ui.input("send", Input::Activate));
    let answer = wait_for(&mut ui, |title, _| title == "Send");
    let appended = answer
        .strip_prefix(&error)
        .expect("earlier transcript retained");
    assert_eq!(appended.matches("Verified final answer").count(), 1);
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.input("project-filter", Input::Edit("other café".into())));
    assert!(ui.input("project-filter", Input::Activate));
    submit(&mut ui, "success");
    wait_for(&mut ui, |title, _| title == "Send");
    assert!(ui.input("threads", Input::Open(1)));
    assert_eq!(reply(&ui), other);
    wait_setup(&mut ui, None);
    submit(&mut ui, "success");
    wait_for(&mut ui, |title, _| title == "Send");
    let log = fs::read_to_string("calls.jsonl").unwrap();
    let calls: Vec<serde_json::Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(calls.len(), 7, "{log}");
    for (index, call) in calls.iter().enumerate() {
        assert_eq!(call["sandbox"], "read-only");
        if matches!(index, 1 | 2 | 4 | 5) {
            assert_eq!(call["model"], "fixture-silver");
            assert_eq!(call["effort"], "high");
        } else {
            assert_eq!(call["model"], "fixture");
            assert!(call["effort"].is_null());
        }
        let folder = if matches!(index, 4 | 5) {
            "other café"
        } else {
            "project"
        };
        assert_eq!(call["workspace"], home.join(folder).to_str().unwrap());
    }
    assert!(calls[0]["resume"].is_null() && calls[3]["resume"].is_null());
    assert_eq!(calls[1]["resume"], calls[0]["session"]);
    assert_eq!(calls[2]["resume"], calls[0]["session"]);
    assert!(calls[4]["resume"].is_null());
    assert_eq!(calls[5]["resume"], calls[4]["session"]);
    assert_eq!(calls[6]["resume"], calls[3]["session"]);
    let pid = i32::try_from(calls[0]["pid"].as_i64().unwrap()).unwrap();
    stopped(pid);
    fs::remove_file(home.join("project/fixture-release")).unwrap();
    let finished = reply(&ui);
    submit(&mut ui, "blocked");
    wait_for(&mut ui, |title, text| {
        title == "Interrupt" && text[finished.len()..].contains("Inspecting fixture")
    });
    submit(&mut ui, "success");
    assert!(ui.input("draft", Input::Edit("Unsent 🍊\nsecond line".into())));
    let before_close = reply(&ui);
    drop(ui);
    let before_restart = fs::read_to_string("calls.jsonl").unwrap();
    assert_eq!(before_restart.lines().count(), 8);
    let mut reopened = Session::new(
        desktop(
            runtime.handle().clone(),
            app.clone(),
            Some(Path::new("project")),
            "codex/fixture".parse().unwrap(),
        )
        .unwrap(),
        1280.,
        740.,
    );
    wait_setup(&mut reopened, None);
    assert!(
        reopened.node("reply").is_some(),
        "reopening lost the live transcript"
    );
    assert_eq!(
        reply(&reopened),
        format!("{before_close}\nInterrupted by restart")
    );
    assert!(
        matches!(&reopened.node("draft").unwrap().control,Control::Editor{value,..} if value=="Unsent 🍊\nsecond line")
    );
    assert!(reopened.node("queued").is_some());
    assert!(reopened.input("threads", Input::Open(0)));
    assert_eq!(
        reopened.node("project-crumb").unwrap().control.name(),
        "other café"
    );
    assert!(reply(&reopened).contains("Intentional fixture failure"));
    assert!(reopened.input("threads", Input::Open(1)));
    wait_setup(&mut reopened, None);
    assert_eq!(fs::read_to_string("calls.jsonl").unwrap(), before_restart);
    assert!(reopened.input("draft", Input::Edit(String::new())));
    assert_eq!(reopened.node("send").unwrap().control.name(), "Resume");
    assert!(reopened.input("send", Input::Activate));
    wait_for(&mut reopened, |title, _| title == "Send");
    let after_resume = fs::read_to_string("calls.jsonl").unwrap();
    assert_eq!(after_resume.lines().count(), 9);
    let resumed: serde_json::Value =
        serde_json::from_str(after_resume.lines().last().unwrap()).unwrap();
    assert_eq!(resumed["resume"], calls[3]["session"]);
    drop(reopened);
    fs::rename(home.join("other café"), home.join("moved")).unwrap();
    let mut moved = Session::new(
        desktop(
            runtime.handle().clone(),
            app.clone(),
            Some(Path::new("project")),
            "codex/fixture".parse().unwrap(),
        )
        .expect("missing secondary folder must not lock the whole workspace"),
        1280.,
        740.,
    );
    wait_setup(&mut moved, None);
    assert!(reply(&moved).contains("Verified final answer"));
    assert!(moved.node("queued").is_none());
    assert!(moved.input("threads", Input::Open(0)));
    assert!(reply(&moved).contains("Intentional fixture failure"));
    assert!(moved
        .node("notice")
        .unwrap()
        .control
        .name()
        .contains("Folder unavailable"));
    assert!(moved.input("draft", Input::Edit("FIXTURE_CASE=success".into())));
    assert!(!moved.input("send", Input::Activate));
    assert!(moved.input("project-crumb", Input::Activate));
    assert!(moved.input("project-filter", Input::Edit("project".into())));
    assert!(moved.input("project-filter", Input::Activate));
    wait_setup(&mut moved, None);
    assert_eq!(
        moved.node("project-crumb").unwrap().control.name(),
        "project"
    );
    assert_eq!(fs::read_to_string("calls.jsonl").unwrap(), after_resume);
    drop(moved);
    general_chat(&runtime, app.clone());
    #[cfg(target_os = "macos")]
    captured_window(&runtime, app.clone());
    claude(&runtime, app);
}

fn general_chat(runtime: &tokio::runtime::Runtime, app: Arc<AppState>) {
    let home = env::current_dir().expect("synthetic home");
    let open = || {
        let model = desktop(
            runtime.handle().clone(),
            app.clone(),
            None,
            "codex/fixture".parse().expect("fixture model"),
        )
        .expect("open general chat");
        let mut ui = Session::new(model, 1280., 900.);
        wait_setup(&mut ui, None);
        ui
    };
    let log = || fs::read_to_string("calls.jsonl").expect("read synthetic calls");
    let before = log();
    let mut ui = open();
    assert!(ui.node("choose").is_some());
    assert_eq!(
        ui.node("project-crumb")
            .expect("general project button")
            .control
            .name(),
        "Add project"
    );
    assert_eq!(log(), before);
    submit(&mut ui, "success");
    let general = wait_for(&mut ui, |title, _| title == "Send");
    assert!(general.contains("Verified final answer"));
    drop(ui);
    let mut ui = open();
    assert_eq!(reply(&ui), general);
    submit(&mut ui, "success");
    wait_for(&mut ui, |title, _| title == "Send");
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.input("browse-project", Input::Activate));
    let listing = ui
        .take_requests()
        .into_iter()
        .find(|request| request.delay().is_none())
        .expect("folder listing request");
    assert!(ui.complete(listing.run().expect("active folder listing")));
    assert!(ui.input("project-path", Input::Edit("~/project".into())));
    assert!(ui.input("use-folder", Input::Activate));
    complete_folder_read(&mut ui);
    wait_setup(&mut ui, None);
    assert_eq!(
        ui.node("project-crumb")
            .expect("selected project button")
            .control
            .name(),
        "project"
    );
    submit(&mut ui, "success");
    let scoped = wait_for(&mut ui, |title, _| title == "Send");
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-activity", Input::Activate));
    assert!(ui.input("measure-thread-usage", Input::Activate));
    let sample = ui
        .take_requests()
        .into_iter()
        .find(|job| job.delay().is_none())
        .expect("resource request");
    assert!(ui.complete(sample.run().expect("active resource sample")));
    let text = ui
        .node("detail-resource-sample")
        .expect("usage label")
        .control
        .name();
    assert!(
        text.contains("No active local CLI") && text.contains("Checkout size:"),
        "{text}"
    );
    assert!(ui.dismiss_dialog());
    assert!(scoped.starts_with(&general));
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.input("clear-project", Input::Activate));
    wait_setup(&mut ui, None);
    assert_eq!(reply(&ui), scoped);
    submit(&mut ui, "success");
    let finished = wait_for(&mut ui, |title, _| title == "Send");
    assert_eq!(finished.matches("Verified final answer").count(), 4);
    drop(ui);
    let ui = open();
    assert_eq!(reply(&ui), finished);
    assert_eq!(
        ui.node("project-crumb")
            .expect("restored project button")
            .control
            .name(),
        "Add project"
    );
    let calls: Vec<serde_json::Value> = log()
        .strip_prefix(&before)
        .expect("earlier calls unchanged")
        .lines()
        .map(|line| serde_json::from_str(line).expect("fixture call"))
        .collect();
    assert_eq!(calls.len(), 4);
    for (call, path) in calls
        .iter()
        .zip([&home, &home, &home.join("project"), &home])
    {
        assert_eq!(
            call["workspace"],
            path.to_str().expect("UTF-8 fixture path")
        );
        assert_eq!(call["sandbox"], "read-only");
    }
    assert_eq!(calls[1]["resume"], calls[0]["session"]);
    for i in [0, 2, 3] {
        assert!(calls[i]["resume"].is_null(), "cross-scope resume at {i}");
    }

    let mut ui = ui;
    let before_branch = log();
    assert!(ui.input("draft", Input::Edit("unsent parent draft".into())));
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-activity", Input::Activate));
    assert!(ui.input("measure-thread-usage", Input::Activate));
    assert!(!ui.input("measure-thread-usage", Input::Activate));
    let pending = ui
        .take_requests()
        .into_iter()
        .find(|job| job.delay().is_none())
        .expect("general resource request");
    assert!(ui.input("detail-new-side-chat", Input::Activate));
    assert!(ui.node("reply").is_none());
    assert!(ui.complete(pending.run().expect("pending sample")));
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.node("detail-resource-sample").is_none());
    assert!(ui.input("detail-parent", Input::Activate));
    assert!(ui.input("details-toggle", Input::Activate));
    let text = ui
        .node("detail-resource-sample")
        .expect("parent sample")
        .control
        .name();
    assert_eq!(text, "Last measurement\nNo active local CLI");
    assert!(ui.input("detail-children", Input::Open(1)));
    drop(ui);
    let mut ui = open();
    assert_eq!(log(), before_branch);
    assert!(ui.node("reply").is_none());
    submit(&mut ui, "success");
    let child = wait_for(&mut ui, |title, _| title == "Send");
    assert_eq!(child.matches("Verified final answer").count(), 1);
    let prompt = fs::read_to_string("last-prompt").expect("child prompt");
    assert_eq!(prompt.matches("Verified final answer").count(), 4);
    assert!(!prompt.contains("unsent parent draft"));
    let call: serde_json::Value =
        serde_json::from_str(log().lines().last().expect("child call")).expect("fixture call");
    assert!(call["resume"].is_null());
    assert_eq!(call["workspace"], home.to_str().expect("fixture home"));
    drop(ui);
    let mut ui = open();
    assert_eq!(reply(&ui), child);
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-parent", Input::Activate));
    assert_eq!(reply(&ui), finished);
    assert!(
        matches!(&ui.node("draft").expect("parent draft").control, Control::Editor{value,..} if value == "unsent parent draft")
    );
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-children", Input::Open(1)));
    assert_eq!(reply(&ui), child);
    submit(&mut ui, "success");
    wait_for(&mut ui, |title, _| title == "Send");
    let follow = fs::read_to_string("last-prompt").expect("child follow-up");
    assert!(!follow.contains("Verified final answer"));
    let call: serde_json::Value =
        serde_json::from_str(log().lines().last().expect("follow-up call")).expect("fixture call");
    assert_eq!(call["resume"], call["session"]);
    assert_eq!(log().lines().count(), before_branch.lines().count() + 2);
}

#[cfg(target_os = "macos")]
fn captured_window(runtime: &tokio::runtime::Runtime, app: Arc<AppState>) {
    const PNG: &[u8] = include_bytes!("../../assets/search-engines/bing.png");
    let folder = Path::new("capture-project");
    fs::create_dir(folder).expect("create isolated capture project");
    let calls = || fs::read_to_string("calls.jsonl").expect("read fixture call log");
    let before = calls();
    let saved = serde_json::json!({"sound":"off", "include_text":true, "disable_animations":true});
    let state = bruhs_core::delivery::writer::desktop_state_file().expect("isolated profile");
    fs::write(&state, serde_json::json!({"snapshots":saved}).to_string())
        .expect("save synthetic capture preferences");
    let store = |prefs: bruhs_desktop::snapshots::Preferences| {
        assert_eq!(
            prefs,
            serde_json::from_value(saved).expect("capture preferences")
        );
        file_store(prefs).with_window_capture(
            || {
                Ok(Some(chat::WindowCapture {
                    image: PNG.to_vec(),
                    text: Ok("Synthetic text 🍊".into()),
                }))
            },
            move |image| {
                assert_eq!(image, PNG);
                assert_eq!(prefs.sound, bruhs_desktop::snapshots::CaptureSound::Off);
            },
        )
    };
    let mut ui = Session::new(
        desktop_with_store(
            runtime.handle().clone(),
            app.clone(),
            Some(folder),
            "codex/fixture".parse().expect("fixture model"),
            store,
        )
        .expect("open capture project"),
        1280.,
        740.,
    );
    fs::remove_file(state).expect("remove synthetic capture preferences");
    wait_setup(&mut ui, None);
    assert!(ui.input("draft", Input::Edit("FIXTURE_CASE=success".into())));
    assert!(ui.input("capture", Input::Activate));
    assert!(!ui.input("capture", Input::Activate));
    for step in 0..3 {
        let request = ui
            .take_requests()
            .into_iter()
            .find(|job| job.delay().is_none())
            .expect("pending capture or upload");
        assert!(ui.complete(request.run().expect("active capture project")));
        if step < 2 {
            assert!(!ui.input("send", Input::Activate));
        }
    }
    assert_eq!(
        ui.node("file-status")
            .expect("capture status")
            .control
            .name(),
        "Ready"
    );
    drop(ui);

    let mut ui = Session::new(
        desktop(
            runtime.handle().clone(),
            app,
            Some(folder),
            "codex/fixture".parse().expect("fixture model"),
        )
        .expect("reopen saved capture draft"),
        1280.,
        740.,
    );
    wait_setup(&mut ui, None);
    assert_eq!(calls(), before);
    assert_eq!(
        ui.node("file-status")
            .expect("restored capture status")
            .control
            .name(),
        "Ready"
    );
    assert!(ui.input("send", Input::Activate));
    let visible = wait_for(&mut ui, |title, text| {
        title == "Send" && text.contains("Verified final answer")
    });
    let prompt = fs::read_to_string("last-prompt").expect("submitted capture prompt");
    let (_, paths) = prompt
        .split_once(
            "FIXTURE_CASE=success\n\nAttached: window.png\nAttached: window-text.txt\n\n\
             Read these attached files\n",
        )
        .expect("capture prompt");
    let mut lines = paths.lines();
    for (name, bytes) in [
        ("window.png", PNG),
        ("window-text.txt", "Synthetic text 🍊".as_bytes()),
    ] {
        let path = lines
            .next()
            .expect("path for each capture file")
            .strip_prefix(&format!("{name} "))
            .expect("image precedes recognized text");
        assert!(bruhs_core::is_upload_path(path));
        assert_eq!(fs::read(path).expect("read private upload"), bytes);
        assert_eq!(visible.matches(name).count(), 1);
        assert!(!visible.contains(path));
    }
    assert!(!visible.contains("Synthetic text"));
    assert_eq!(calls().lines().count(), before.lines().count() + 1);
}

fn stopped(pid: i32) {
    assert!(pid > 0);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        // SAFETY: Signal zero probes existence without delivering any signal.
        if unsafe { libc::kill(pid, 0) } == -1 {
            assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
            break;
        }
        assert!(
            Instant::now() < deadline,
            "fixture child survived cancellation"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

const CLAUDE: &str = r#"#!/bin/sh
case "$1 $2" in
    "auth status")
        if [ -f "$HOME/claude-ready" ]; then echo '{"loggedIn":true}'; else echo '{"loggedIn":false}'; fi
        exit 0 ;;
    "auth login")
        if [ -f "$HOME/wait" ]; then
            echo $$ > "$HOME/login-pid"
            exec /bin/sleep 120
        fi
        : > "$HOME/claude-ready"
        exit 0 ;;
esac
IFS= read -r frame || exit 11
case "$frame" in
    *bruhs-models*)
        echo '{"type":"control_response","response":{"request_id":"bruhs-models","subtype":"success","response":{"models":[{"value":"copper","displayName":"Copper","supportsEffort":true,"supportedEffortLevels":["high","low"]}]}}}'
        exit 0 ;;
    *FIXTURE_CASE=question*)
        echo '{"type":"system","subtype":"init","session_id":"synthetic-claude"}'
        echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Waiting for answers"}}}'
        for id in mixed skipped; do
            echo '{"type":"control_request","request_id":"'"$id"'","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"header":"Fruit","question":"Which fruit?","multiSelect":true,"options":[{"label":"Pear"},{"label":"Orange","description":"Sweet"}]},{"header":"Order","question":"How many?","allowCustom":false,"options":[{"label":"One"},{"label":"Two"}]}],"answers":{"Which fruit?":"injected"},"response":"injected"}}}'
            IFS= read -r response || exit 14
            printf '%s\n' "$response" >> "$HOME/answers"
        done
        echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":" then resumed"}}}'
        echo '{"type":"result","subtype":"success","is_error":false,"session_id":"synthetic-claude","result":"Waiting for answers then resumed"}'
        exit 0 ;;
    *FIXTURE_CASE=review*)
        echo '{"type":"system","subtype":"init","session_id":"synthetic-claude"}'
        echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Waiting for review"}}}'
        for id in first second; do
            echo '{"type":"control_request","request_id":"'"$id"'","request":{"subtype":"can_use_tool","tool_name":"Read","input":{"file_path":"fixture.txt","limit":42}}}'
            IFS= read -r response || exit 13
            printf '%s\n' "$response" >> "$HOME/replies"
        done
        echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":" after both choices"}}}'
        echo '{"type":"result","subtype":"success","is_error":false,"session_id":"synthetic-claude","result":"Waiting for review after both choices"}'
        exit 0 ;;
    *FIXTURE_CASE=claude*) ;;
    *) exit 12 ;;
esac
{
    for arg in "$@"; do
        case "$arg" in
            --model=*|--effort=*|--resume=*|--permission-mode=*|--dangerously-skip-permissions) printf '%s ' "$arg";;
        esac
    done
    echo
} >> "$HOME/claude-args"
echo '{"type":"system","subtype":"init","session_id":"synthetic-claude"}'
echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"**Claude fixture**"}}}'
echo '{"type":"result","subtype":"success","is_error":false,"session_id":"synthetic-claude","result":"**Claude fixture**"}'
"#;

fn claude(runtime: &tokio::runtime::Runtime, app: Arc<AppState>) {
    use bruhs_core::agent_extensions::availability::ProviderAvailability;
    let project = Path::new("project")
        .canonicalize()
        .expect("fixture project");
    let open = || {
        Session::new(
            desktop(
                runtime.handle().clone(),
                app.clone(),
                Some(&project),
                "claude/fixture".parse().expect("fixture model ID"),
            )
            .expect("Claude window"),
            1280.,
            740.,
        )
    };
    let codex = fs::read_to_string("setup-log").expect("Codex setup log");
    let mut ui = open();
    wait_setup(&mut ui, Some("Claude Code CLI not found"));
    assert!(ui.node("setup-login").is_none());
    let setup = bruhs_models::logic::cli_login::CliSetup::for_provider(AgentProvider::Claude)
        .expect("Claude setup");
    let installer = bruhs_models::logic::cli_login::CliSetupStep::Install
        .command(setup)
        .expect("Claude installer");
    assert_eq!(
        ui.node("setup-command")
            .expect("install command")
            .control
            .name(),
        installer
    );
    assert!(ui.node("setup-copy").is_some());
    let opener = if cfg!(target_os = "macos") {
        "bin/open"
    } else {
        "bin/xdg-open"
    };
    fs::write(opener, "#!/bin/sh\necho \"$1\" >> \"$HOME/guides\"\n").expect("write browser stub");
    fs::set_permissions(opener, fs::Permissions::from_mode(0o700))
        .expect("make browser stub executable");
    assert!(!Path::new("guides").exists());
    assert!(ui.input("setup-guide", Input::Activate));
    assert!(!ui.input("setup-guide", Input::Activate));
    wait_setup(&mut ui, Some("Claude Code CLI not found"));
    let guide = setup.install_guide;
    assert_eq!(
        fs::read_to_string("guides").expect("guide URL log"),
        format!("{guide}\n")
    );
    assert!(!Path::new("bin/claude").exists());
    fs::write("bin/claude", CLAUDE).expect("write Claude stub");
    fs::set_permissions("bin/claude", fs::Permissions::from_mode(0o700))
        .expect("make Claude stub executable");
    assert!(ui.input("setup-check", Input::Activate));
    wait_setup(&mut ui, Some("Sign in to Claude Code"));
    fs::write("wait", "").expect("hold login");
    assert!(ui.input("setup-login", Input::Activate));
    let deadline = Instant::now() + Duration::from_secs(10);
    let pid = loop {
        ui.poll_local(|| {});
        if let Some(pid) = fs::read_to_string("login-pid")
            .ok()
            .and_then(|s| s.trim().parse().ok())
        {
            break pid;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    };
    drop(ui);
    stopped(pid);
    fs::remove_file("wait").expect("release login");
    ProviderAvailability::set_project_override(&project, "claude", Some(false))
        .expect("disable Claude");
    let mut disabled = open();
    wait_setup(&mut disabled, Some("Claude Code is disabled"));
    assert!(disabled.node("setup-login").is_none());
    assert!(disabled.input("draft", Input::Edit("FIXTURE_CASE=claude".into())));
    assert!(
        !disabled.input("send", Input::Activate),
        "disabled project accepted Send"
    );
    let end = "FIXTURE_CASE=claude".len();
    disabled.editor_command("draft", end..end, edit::Command::Enter);
    disabled.poll_local(|| {});
    assert!(
        matches!(&disabled.node("draft").expect("retained draft").control,Control::Editor{value,..} if value=="FIXTURE_CASE=claude")
    );
    assert!(!Path::new("claude-args").exists());
    drop(disabled);
    ProviderAvailability::set_project_override(&project, "claude", None).expect("enable Claude");
    let mut ui = open();
    wait_setup(&mut ui, Some("Sign in to Claude Code"));
    assert!(
        matches!(&ui.node("draft").expect("recovered draft").control, Control::Editor {value,..} if value=="FIXTURE_CASE=claude")
    );
    assert!(ui.input("draft", Input::Edit(String::new())));
    assert!(ui.input("setup-login", Input::Activate));
    wait_setup(&mut ui, None);
    assert!(ui
        .node("notice")
        .expect("ready status")
        .control
        .name()
        .contains("Default permissions"));
    assert!(ui.input("model", Input::Activate));
    let request = ui.take_requests().pop().expect("catalog request");
    assert!(ui.complete(request.run().expect("catalog response")));
    assert!(ui.input("model-query", Input::Edit("codex/wrong".into())));
    assert!(!ui.input("model-query", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("copper".into())));
    assert!(ui.input("model-query", Input::Activate));
    assert!(ui.input("model-options", Input::Down));
    assert!(ui.input("model-options", Input::Activate));
    assert!(ui.dismiss_dialog());
    for n in 1..=2 {
        submit(&mut ui, "claude");
        let answer = wait_for(&mut ui, |title, _| title == "Send");
        assert_eq!(answer.matches("Claude fixture").count(), n, "{answer}");
    }
    let args = fs::read_to_string("claude-args").expect("Claude argument log");
    let turns: Vec<_> = args.lines().collect();
    assert_eq!(turns.len(), 2);
    for argv in &turns {
        assert!(
            argv.contains("--model=copper") && argv.contains("--effort=high"),
            "{argv}"
        );
        assert!(!argv.contains("bypassPermissions"));
        assert!(!argv.contains("--dangerously-skip-permissions"));
    }
    assert!(!turns[0].contains("--resume="));
    assert!(turns[1].contains("--resume=synthetic-claude"));
    assert_eq!(
        fs::read_to_string("setup-log").expect("Codex setup log"),
        codex
    );
    submit(&mut ui, "review");
    for (index, button) in ["permission-deny", "permission-approve"]
        .into_iter()
        .enumerate()
    {
        let deadline = Instant::now() + Duration::from_secs(8);
        while ui
            .node("permission-title")
            .is_none_or(|n| n.control.name() != "Permission needed")
        {
            ui.poll_local(|| {});
            let text = reply(&ui);
            assert!(
                !text.contains("full Bruhs desktop") && Instant::now() < deadline,
                "missing review prompt: {text}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            ui.node("permission-summary")
                .expect("review summary")
                .control
                .name(),
            "Read: fixture.txt"
        );
        assert!(reply(&ui).contains("Waiting for review"));
        let lines = fs::read_to_string("replies").unwrap_or_default();
        assert_eq!(lines.lines().count(), index);
        assert!(ui.input(button, Input::Activate));
        assert!(!ui.input(button, Input::Activate));
    }
    let answer = wait_for(&mut ui, |title, _| title == "Send");
    assert!(
        answer.contains("Waiting for review after both choices"),
        "{answer}"
    );
    let replies = fs::read_to_string("replies").expect("two explicit responses");
    let responses: Vec<serde_json::Value> = replies
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON response"))
        .collect();
    assert_eq!(responses.len(), 2);
    let deny = &responses[0]["response"];
    assert_eq!(deny["request_id"], "first");
    assert_eq!(deny["response"]["behavior"], "deny");
    assert_eq!(
        deny["response"]["message"],
        "Denied by the user in bruhs-desktop"
    );
    let allow = &responses[1]["response"];
    assert_eq!(allow["request_id"], "second");
    assert_eq!(allow["response"]["behavior"], "allow");
    assert_eq!(
        allow["response"]["updatedInput"],
        serde_json::json!({"file_path":"fixture.txt","limit":42})
    );
    question_flow(&mut ui);
}

fn question_flow(ui: &mut Session<impl App>) {
    submit(ui, "question");
    for skip in [false, true] {
        let deadline = Instant::now() + Duration::from_secs(10);
        while ui.node("question-choice-0").is_none() {
            ui.poll_local(|| {});
            let text = reply(ui);
            assert!(
                !text.contains("full Bruhs desktop") && Instant::now() < deadline,
                "missing structured question: {text}"
            );
            assert!(ui.node("permission-approve").is_none());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            fs::read_to_string("answers")
                .unwrap_or_default()
                .lines()
                .count(),
            usize::from(skip)
        );
        if skip {
            assert!(ui.input("question-skip", Input::Activate));
            assert!(!ui.input("question-skip", Input::Activate));
        } else {
            assert!(ui.input("draft", Input::Edit("Later 🍊".into())));
            assert!(!ui.input("question-next", Input::Activate));
            for name in ["question-choice-1", "question-choice-0"] {
                assert!(ui.input(name, Input::Activate));
            }
            assert!(ui.input("question-text", Input::Edit("  追加 🍊  ".into())));
            assert!(ui.input("question-next", Input::Activate));
            assert!(ui.node("question-text").is_none());
            assert!(ui.input("question-back", Input::Activate));
            assert!(
                matches!(&ui.node("question-text").expect("custom answer").control, Control::Editor { value, .. } if value == "  追加 🍊  ")
            );
            assert!(ui.input("question-next", Input::Activate));
            assert!(ui.input("question-choice-1", Input::Activate));
            assert!(ui.input("question-next", Input::Activate));
            assert!(!ui.input("question-next", Input::Activate));
        }
    }
    let answer = wait_for(ui, |title, _| title == "Send");
    assert!(
        answer.contains("Waiting for answers then resumed"),
        "{answer}"
    );
    assert!(
        matches!(&ui.node("draft").expect("composer").control, Control::Editor { value, .. } if value == "Later 🍊")
    );
    let lines = fs::read_to_string("answers").expect("two replies");
    let replies: Vec<serde_json::Value> = lines
        .lines()
        .map(|s| serde_json::from_str(s).expect("fixture reply JSON"))
        .collect();
    assert_eq!(replies.len(), 2);
    let answer = &replies[0]["response"];
    assert_eq!(answer["request_id"], "mixed");
    assert_eq!(answer["response"]["behavior"], "allow");
    let input = &answer["response"]["updatedInput"];
    assert_eq!(
        input["answers"],
        serde_json::json!({"Which fruit?":"Pear, Orange\n追加 🍊", "How many?":"Two"})
    );
    assert!(input.get("response").is_none());
    let skip = &replies[1]["response"];
    assert_eq!(skip["request_id"], "skipped");
    assert_eq!(skip["response"]["behavior"], "deny");
    assert_eq!(skip["response"]["message"], "Question skipped by user");
}

#[test]
fn peel_terminal_drawer() {
    isolated_window("tests::peel_terminal_drawer", terminal_drawer);
}

#[test]
fn peel_project_panel() {
    isolated_window("tests::peel_project_panel", project_panel);
}

fn isolated_window(name: &str, check: fn(&Path, &tokio::runtime::Runtime, Arc<AppState>)) {
    if env::var_os("BRUHS_PEEL_PTY_CHILD").is_none() {
        let dir = bruhs_os::temp::tempdir().expect("isolated home");
        let root = dir.path().canonicalize().expect("canonical home");
        fs::create_dir(root.join("project")).expect("fixture project");
        let bin = root.join("bin");
        fs::create_dir(&bin).expect("isolated executables");
        let child = Command::new(env::current_exe().expect("test executable"))
            .args(["--exact", name, "--nocapture"])
            .current_dir(&root)
            .env_clear()
            .env("BRUHS_PEEL_PTY_CHILD", "1")
            .env("HOME", &root)
            .env("SHELL", "/bin/sh")
            .env(
                "PATH",
                env::join_paths([bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                    .expect("isolated search path"),
            )
            .env("BRUHS_DESKTOP_STATE_FILE", root.join("desktop.json"))
            .status()
            .expect("launch isolated test");
        assert!(child.success() && root.join("verified").exists());
        return;
    }
    let home = env::current_dir().expect("test cwd");
    assert_eq!(env::var_os("HOME").expect("private HOME"), home.as_os_str());
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("test runtime");
    let app = Arc::new(
        AppState::builder()
            .secret_store(bruhs_core::secrets::SecretStore::in_memory())
            .connections(bruhs_core::connections::Connections::in_memory())
            .build(),
    );
    check(&home, &runtime, app);
    fs::write(home.join("verified"), "").expect("record child success");
}

fn terminal_line(ui: &mut Session<impl App>, line: &str) {
    assert!(ui.input(
        "terminal",
        Input::DocumentKey(peel::DocumentKey::Text(line.into()))
    ));
    assert!(ui.input(
        "terminal",
        Input::DocumentKey(peel::DocumentKey::Key {
            name: "enter".into(),
            shift: false,
            alt: false,
            control: false
        })
    ));
}

fn project_panel(home: &Path, runtime: &tokio::runtime::Runtime, app: Arc<AppState>) {
    fn review_link(ui: &Session<impl App>) -> u64 {
        let Control::Document { text, actions, .. } =
            &ui.node("reply").expect("transcript").control
        else {
            panic!("expected reply document");
        };
        let link = actions
            .iter()
            .find(|a| a.name == "Open diff")
            .expect("inline review action");
        let units: Vec<_> = text.text().encode_utf16().collect();
        assert_eq!(
            String::from_utf16(&units[link.utf16.clone()]).expect("review range"),
            "Open diff"
        );
        assert!(actions
            .iter()
            .any(|a| a.name == "Open diff for src/demo.rs"));
        link.id()
    }
    fn item(ui: &Session<impl App>, key: &str, title: &str) -> u64 {
        let Control::List { rows, .. } = &ui
            .node(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .control
        else {
            panic!("expected list")
        };
        rows.items()
            .iter()
            .find(|row| row.label.as_ref() == title)
            .unwrap_or_else(|| panic!("missing {title} in {:?}", rows.items()))
            .id
    }
    fn text(ui: &Session<impl App>, key: &str) -> String {
        let Control::Document { text, .. } = &ui
            .node(key)
            .unwrap_or_else(|| {
                panic!(
                    "missing {key}, error {:?}",
                    ui.node("panel-error").map(|n| n.control.name())
                )
            })
            .control
        else {
            panic!("expected document")
        };
        text.text()
    }
    let root = home.join("project");
    fs::create_dir(root.join("src")).expect("src directory");
    fs::write(root.join("src/demo.rs"), "fn original() {}\n").expect("original file");
    fs::write(root.join(".hidden"), "hidden").expect("hidden fixture");
    let git = |args: &[&str]| {
        assert!(Command::new("git")
            .args(args)
            .current_dir(&root)
            .status()
            .expect("launch fixture git")
            .success())
    };
    git(&["init", "-q"]);
    git(&["add", "src/demo.rs"]);
    git(&[
        "-c",
        "user.name=Fixture",
        "-c",
        "user.email=fixture@invalid.example",
        "commit",
        "-qm",
        "fixture",
    ]);
    fs::write(root.join("src/demo.rs"), "fn changed() { /* 🍊 */ }\n").expect("working tree edit");
    fs::write(home.join("private.txt"), "not for display").expect("private file");
    std::os::unix::fs::symlink(home.join("private.txt"), root.join("outside.txt"))
        .expect("outside symlink");
    let stub = home.join("bin/zed");
    fs::write(
        &stub,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$HOME/opened\"\n",
    )
    .expect("write editor stub");
    fs::set_permissions(&stub, fs::Permissions::from_mode(0o700)).expect("make editor executable");
    assert_eq!(
        bruhs_os::which("zed").expect("resolve isolated editor"),
        stub
    );
    let opened = home.join("opened");
    let expect_open = |expected: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while fs::read_to_string(&opened).unwrap_or_default() != expected {
            assert!(
                Instant::now() < deadline,
                "expected editor arguments {expected:?}, found {:?}",
                fs::read_to_string(&opened)
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let file_path = root.join("src/demo.rs").display().to_string();
    let tools = panel::Tools(runtime.handle().clone(), app.clone());
    use bruhs_peel::panel::Backend;
    for path in [
        "../private.txt",
        "outside.txt",
        "src",
        "missing",
        &file_path,
    ] {
        assert!(
            tools
                .open_editor(root.to_str().expect("UTF-8 project"), path, Some(3), "zed")
                .is_err(),
            "{path}"
        );
    }
    struct Recorded(std::vec::IntoIter<Event>);
    impl Turn for Recorded {
        fn poll_event(&mut self, _: &mut task::Context<'_>) -> Poll<Event> {
            Poll::Ready(self.0.next().expect("fixture event"))
        }
    }
    let state = home.join("turn-recovery");
    let review = || {
        let services =
            chat::DesktopServices::from(chat::FileStore::new(|_, _| unreachable!(), |_| false))
                .with_panel(panel::Tools(runtime.handle().clone(), app.clone()));
        chat::desktop_with_files(
            Some(&state),
            Some(&root),
            "codex/fixture".into(),
            |_| unreachable!(),
            None,
            services,
            |_| {
                let input = serde_json::json!({
                    "file_path":"src/demo.rs",
                    "old_string":"previous",
                    "new_string":"historical 🍊"
                });
                let tool = ToolCall {
                    id: "1".into(),
                    tool: "Edit".into(),
                    input,
                    output: None,
                    text_offset: None,
                    is_error: false,
                };
                let events = vec![
                    Event::Tool(tool),
                    Event::Output {
                        id: "1".into(),
                        text: "saved".into(),
                        error: false,
                    },
                    Event::Text("Done".into()),
                    Event::Done,
                ];
                Box::new(Recorded(events.into_iter()))
            },
        )
        .expect("recoverable test window")
    };
    let original_link = {
        let mut ui = Session::new(review(), 1280., 740.);
        assert!(ui.input("draft", Input::Edit("Repair".into())));
        assert!(ui.input("send", Input::Activate));
        for _ in 0..4 {
            ui.poll_local(|| {});
        }
        assert_eq!(
            ui.node("send").expect("composer action").control.name(),
            "Send"
        );
        review_link(&ui)
    };
    {
        let mut ui = Session::new(review(), 1280., 740.);
        assert!(
            !ui.input("reply", Input::Open(original_link)),
            "a stale action crossed recovery"
        );
        assert!(ui.input("reply", Input::Open(review_link(&ui))));
        complete_folder_read(&mut ui);
        let recorded = text(&ui, "panel-content");
        assert!(
            recorded.contains("-previous\n+historical 🍊") && !recorded.contains("fn changed"),
            "{recorded}"
        );
        assert!(ui.input("panel-scope", Input::Activate));
        let tree = item(&ui, "panel-scopes", "Uncommitted");
        assert!(ui.input("panel-scopes", Input::Open(tree)));
        complete_folder_read(&mut ui);
        let actual = text(&ui, "panel-content");
        assert!(
            actual.contains("+fn changed") && !actual.contains("historical"),
            "{actual}"
        );
        assert!(ui.input("panel-refresh", Input::Activate));
        let stale = ui
            .take_requests()
            .pop()
            .expect("pending Git read")
            .run()
            .expect("Git result");
        assert!(ui.input("panel-scope", Input::Activate));
        let turn = item(&ui, "panel-scopes", "Turn: Repair");
        assert!(ui.input("panel-scopes", Input::Open(turn)));
        assert!(!ui.complete(stale));
        complete_folder_read(&mut ui);
        assert_eq!(text(&ui, "panel-content"), recorded);
        assert!(ui.input("panel-open-editor", Input::Activate));
        complete_folder_read(&mut ui);
        let previous = item(&ui, "panel-editor-choices", "Zed");
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.take_focus(), Some("panel-review"));
        assert!(!opened.exists());
        let file = item(&ui, "panel-review", "src/demo.rs");
        assert!(ui.input("panel-review", Input::ContextMenu(file, "open-with")));
        complete_folder_read(&mut ui);
        assert!(!ui.input("panel-editor-choices", Input::Open(previous)));
        let zed = item(&ui, "panel-editor-choices", "Zed");
        assert!(ui.input("panel-editor-choices", Input::Open(zed)));
        complete_folder_read(&mut ui);
        expect_open(&format!("{file_path}\n"));
        assert_eq!(text(&ui, "panel-content"), recorded);
        assert!(ui.input("panel-review", Input::Check(file, true)));
        assert!(!text(&ui, "panel-content").contains("historical"));
    }
    {
        let mut ui = Session::new(review(), 1280., 740.);
        assert!(ui.input("reply", Input::Open(review_link(&ui))));
        complete_folder_read(&mut ui);
        assert_eq!(
            ui.node("panel-viewed").expect("diff viewed").control.name(),
            "1 of 1 viewed"
        );
        assert!(
            text(&ui, "panel-content").contains("historical"),
            "only default folds persist"
        );
        assert!(ui.input("panel-scope", Input::Activate));
        let tree = item(&ui, "panel-scopes", "Uncommitted");
        assert!(ui.input("panel-scopes", Input::Open(tree)));
        complete_folder_read(&mut ui);
        assert_eq!(
            ui.node("panel-viewed").expect("diff viewed").control.name(),
            "0 of 3 viewed"
        );
        assert!(ui.input("panel-open-editor", Input::Activate));
        let target = item(&ui, "panel-editor-choices", "src/demo.rs");
        assert!(ui.input("panel-editor-choices", Input::Open(target)));
        complete_folder_read(&mut ui);
        expect_open(&format!("{file_path}\n{file_path}:1\n"));
        let file = item(&ui, "panel-review", "src/demo.rs");
        assert!(ui.input("panel-review", Input::Check(file, true)));
        assert!(!text(&ui, "panel-content").contains("not for display"));
        assert!(ui.input("panel-fold", Input::Activate));
    }
    {
        let mut ui = Session::new(review(), 1280., 740.);
        assert!(ui.input("reply", Input::Open(review_link(&ui))));
        complete_folder_read(&mut ui);
        assert_eq!(
            ui.node("panel-fold").expect("diff fold").control.name(),
            "Expand all"
        );
        assert!(ui.input("panel-scope", Input::Activate));
        let tree = item(&ui, "panel-scopes", "Uncommitted");
        assert!(ui.input("panel-scopes", Input::Open(tree)));
        complete_folder_read(&mut ui);
        assert_eq!(
            ui.node("panel-viewed").expect("diff viewed").control.name(),
            "1 of 3 viewed"
        );
        fs::write(root.join("src/demo.rs"), "fn revised() {}\n").expect("revise tracked file");
        assert!(ui.input("panel-refresh", Input::Activate));
        complete_folder_read(&mut ui);
        assert_eq!(
            ui.node("panel-viewed").expect("diff viewed").control.name(),
            "0 of 3 viewed"
        );
        assert!(text(&ui, "panel-content").contains("Changed"));
        assert!(ui.input("panel-fold", Input::Activate));
        assert!(text(&ui, "panel-content").contains("+fn revised()"));
        fs::write(root.join("src/demo.rs"), "fn changed() { /* 🍊 */ }\n")
            .expect("restore tracked file");
    }
    let model = desktop(
        runtime.handle().clone(),
        app.clone(),
        Some(&root),
        "codex/fixture".parse().expect("model id"),
    )
    .expect("project window");
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("draft", Input::Edit("kept 🍊".into())));
    assert!(
        ui.shortcut(peel::Shortcut::character('b', false, true), Some("draft")),
        "missing right panel shortcut"
    );
    assert_eq!(
        ui.node("panel-launcher")
            .expect("panel-launcher")
            .control
            .name(),
        "Open a surface"
    );
    let _ = ui.take_requests();
    let focus = ui.take_focus();
    assert_eq!(focus, Some("panel-terminal"));
    assert!(!ui.character('f', Some("draft")));
    assert!(ui.character('f', focus));
    complete_folder_read(&mut ui);
    let outside = item(&ui, "panel-files-list", "outside.txt");
    let src = item(&ui, "panel-files-list", "src");
    assert!(ui.input("panel-files-list", Input::Open(src)));
    complete_folder_read(&mut ui);
    assert!(!ui.input("panel-files-list", Input::Open(outside)));
    assert_eq!(
        ui.node("panel-path").expect("panel-path").control.name(),
        "src"
    );
    let file = item(&ui, "panel-files-list", "demo.rs");
    assert!(ui.input("panel-files-list", Input::Open(file)));
    complete_folder_read(&mut ui);
    assert_eq!(text(&ui, "panel-content"), "fn changed() { /* 🍊 */ }\n");
    let draft = ui.node("draft").expect("draft").bounds;
    let content = ui.node("panel-content").expect("panel-content").bounds;
    assert!(draft.x + draft.width <= content.x);
    assert_eq!(content.x, 749.);
    ui.resize(800., 740.);
    assert_eq!(
        ui.node("panel-content").expect("panel-content").bounds.x,
        617.
    );
    ui.resize(767., 740.);
    let drawer = ui.dialog_bounds().expect("narrow panel overlays chat");
    assert_eq!((drawer.x, drawer.width), (383., 384.));
    assert_eq!(text(&ui, "panel-content"), "fn changed() { /* 🍊 */ }\n");
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.input("panel-toggle", Input::Activate));
    complete_folder_read(&mut ui);
    assert!(text(&ui, "panel-content").contains("changed"));
    ui.resize(1280., 740.);
    assert_eq!(ui.node("draft").expect("draft").bounds, draft);
    assert!(ui.input("panel-files", Input::Activate));
    complete_folder_read(&mut ui);
    assert!(ui.input("panel-up", Input::Activate));
    complete_folder_read(&mut ui);
    let link = item(&ui, "panel-files-list", "outside.txt");
    assert!(ui.input("panel-files-list", Input::Open(link)));
    complete_folder_read(&mut ui);
    assert_eq!(
        ui.node("panel-error").expect("panel-error").control.name(),
        "This file is outside the project."
    );
    assert!(ui.shortcut(peel::Shortcut::character('d', false, false), Some("draft")));
    complete_folder_read(&mut ui);
    let patch = text(&ui, "panel-content");
    assert!(
        patch.contains("-fn original()") && patch.contains("+fn changed()"),
        "{patch}"
    );
    assert!(ui.input("panel-whitespace", Input::Activate));
    let stale = ui
        .take_requests()
        .pop()
        .expect("pending project read")
        .run()
        .expect("project result");
    assert!(ui.shortcut(peel::Shortcut::character('t', true, false), Some("draft")));
    assert!(!ui.complete(stale));
    ui.poll_local(|| {});
    assert!(ui.node("panel-no-tasks").is_some());
    let task = app.registry().register(
        "fixture",
        bruhs_core::TaskKind::Shell,
        "Background job",
        serde_json::json!({}),
    );
    ui.poll_local(|| {});
    let id = item(&ui, "panel-task-list", "Background job");
    assert!(ui.input("panel-task-list", Input::Open(id)));
    assert_eq!(text(&ui, "panel-log"), "No output yet...");
    app.registry().append_log(&task.id, "log 🍊");
    ui.poll_local(|| {});
    assert_eq!(text(&ui, "panel-log"), "log 🍊");
    assert!(ui.input("panel-stop", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(
        app.registry().get(&task.id).expect("stopped task").status,
        bruhs_core::TaskStatus::Killed
    );
    assert!(ui.input("panel-dismiss", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("panel-no-tasks").is_some());
    assert!(ui.input("panel-remove", Input::Activate));
    complete_folder_read(&mut ui);
    assert!(text(&ui, "panel-content").contains("fn changed"));
    assert!(ui.input("panel-add", Input::Activate));
    assert!(ui.input("panel-terminal", Input::Activate));
    let until = Instant::now() + Duration::from_secs(10);
    while app.terminals().list().is_empty() {
        assert!(
            Instant::now() < until,
            "terminal was not registered before the first UI poll"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let shell = app.terminals().list().pop().expect("side shell");
    assert_eq!(
        (shell.rows, shell.cols),
        (37, 68),
        "side terminal must start with the docked geometry"
    );
    assert!(ui.node("terminal").expect("terminal").bounds.height > 600.);
    use peel::DividerEvent::{Cancel, Move, Press};
    for (events, cols) in [(vec![Press(742), Move(642)], 82), (vec![Cancel], 68)] {
        for event in events {
            assert!(ui.input("panel-resize", Input::Divider(event)));
        }
        let expected = format!("37 {cols}");
        terminal_line(&mut ui, "stty size");
        let until = Instant::now() + Duration::from_secs(10);
        while !text(&ui, "terminal").contains(&expected) {
            ui.poll_local(|| {});
            assert!(
                Instant::now() < until,
                "missing {expected} in {:?}",
                text(&ui, "terminal")
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.terminals().list()[0].id, shell.id);
    }
    ui.resize(768., 740.);
    for key in [
        "terminal-tab",
        "terminal-close",
        "terminal-new",
        "terminal-hide",
    ] {
        let rect = ui.node(key).expect("terminal header control").bounds;
        assert!(
            rect.x >= 608. && rect.width >= 24. && rect.x + rect.width <= 768.,
            "{key} clipped at minimum docked width: {rect:?}"
        );
    }
    ui.resize(1280., 740.);
    assert!(ui.shortcut(
        peel::Shortcut::character('j', false, false),
        Some("terminal")
    ));
    assert!(ui.node("panel-close").is_none());
    assert_eq!(ui.node("terminal").expect("terminal").bounds.height, 267.);
    assert_eq!(app.terminals().list()[0].id, shell.id);
    assert!(ui.input("panel-toggle", Input::Activate));
    assert!(ui.node("terminal").expect("terminal").bounds.height > 600.);
    assert_eq!(app.terminals().list().len(), 1);
    assert!(ui.shortcut(
        peel::Shortcut::character('w', false, false),
        Some("terminal")
    ));
    assert!(ui.node("terminal").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(
        matches!(&ui.node("draft").expect("draft").control,Control::Editor{value,..} if value=="kept 🍊")
    );
    assert!(
        ui.take_requests().is_empty(),
        "panel activity scheduled an unrelated save"
    );
    fs::create_dir(home.join("other")).expect("second project");
    fs::write(home.join("other/other.txt"), "new root").expect("second source");
    assert!(ui.input("panel-toggle", Input::Activate));
    assert!(ui.input("panel-files", Input::Activate));
    let old = ui
        .take_requests()
        .pop()
        .expect("pending project read")
        .run()
        .expect("project result");
    assert!(ui.input("project-crumb", Input::Activate));
    assert!(ui.input("browse-project", Input::Activate));
    assert!(ui.input("project-path", Input::Edit("~/other".into())));
    assert!(ui.input("use-folder", Input::Activate));
    complete_folder_read(&mut ui);
    assert!(!ui.complete(old));
    complete_folder_read(&mut ui);
    assert!(ui.node("panel-content").is_none());
    let other = item(&ui, "panel-files-list", "other.txt");
    assert!(!ui.input("panel-files-list", Input::Open(src)));
    assert!(ui.input("panel-files-list", Input::Open(other)));
    complete_folder_read(&mut ui);
    assert_eq!(text(&ui, "panel-content"), "new root");
}

fn terminal_drawer(home: &Path, runtime: &tokio::runtime::Runtime, app: Arc<AppState>) {
    let model = desktop(
        runtime.handle().clone(),
        app.clone(),
        Some(&home.join("project")),
        "codex/fixture".parse().expect("model id"),
    )
    .expect("terminal window");
    let mut ui = Session::new(model, 1280., 740.);
    assert!(app.terminals().list().is_empty());
    assert!(ui.input("draft", Input::Edit("untouched 🍊".into())));
    assert!(
        ui.shortcut(peel::Shortcut::character('j', false, false), Some("draft")),
        "missing terminal shortcut"
    );
    assert_eq!(ui.take_focus(), Some("terminal"));
    assert_eq!(ui.node("terminal").expect("terminal").bounds.height, 267.);
    fn read(ui: &mut Session<impl App>, expected: &str) -> peel::TextSnapshot {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            ui.poll_local(|| {});
            let Some(Control::Document { text, .. }) = ui.node("terminal").map(|n| &n.control)
            else {
                panic!("terminal disappeared")
            };
            if text.text().contains(expected) {
                return text.clone();
            }
            assert!(
                Instant::now() < until,
                "missing {expected:?} in {:?}, error {:?}",
                text.text(),
                ui.node("terminal-error").map(|n| n.control.name())
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    terminal_line(
        &mut ui,
        r#"printf '\033[31m%s%s\033[0m\n' peel red; pwd; stty size"#,
    );
    let screen = read(&mut ui, "14 136");
    let text = screen.text();
    assert!(
        text.contains("peelred")
            && text.contains(home.join("project").to_str().expect("UTF-8 path")),
        "{text}"
    );
    assert!(screen.runs().iter().any(|run| run.style.foreground
        == Some(peel::Rgb::from_hex(0xe57373))
        && text[run.bytes.clone()].contains("peelred")));
    let current = app.terminals().list();
    assert_eq!(current.len(), 1);
    assert_eq!((current[0].rows, current[0].cols), (14, 136));
    let id = &current[0].id;
    assert!(ui.input("terminal-hide", Input::Activate));
    assert!(ui.node("terminal").is_none());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(app.terminals().get(id).is_some());
    app.terminals()
        .write(id, b"printf '%s%s\\n' back ground\r")
        .expect("write while hidden");
    assert!(ui.input("terminal-toggle", Input::Activate));
    assert_eq!(ui.take_focus(), Some("terminal"));
    read(&mut ui, "background");
    assert_eq!(ui.take_focus(), None);
    ui.resize(920., 740.);
    terminal_line(&mut ui, "stty size");
    read(&mut ui, "14 86");
    assert!(ui.input("terminal-new", Input::Activate));
    terminal_line(&mut ui, "printf '%s%s\\n' second shell");
    read(&mut ui, "secondshell");
    assert_eq!(app.terminals().list().len(), 2);
    assert!(ui.input("terminal-before", Input::Activate));
    read(&mut ui, "background");
    terminal_line(
        &mut ui,
        r#"i=0; while [ $i -lt 40 ]; do printf 'row-%02d\n' "$i"; i=$((i+1)); done"#,
    );
    let tail = read(&mut ui, "row-39");
    assert!(!tail.text().contains("row-18"));
    assert!(ui.scroll_document("terminal", 8., true));
    assert_eq!(read(&mut ui, "row-39").text(), tail.text());
    assert!(ui.scroll_document("terminal", 230., true));
    let earlier = read(&mut ui, "row-18");
    let selection = earlier.text().find("row-18").expect("visible history row");
    let range = selection..selection + "row-18".len();
    app.terminals()
        .write(id, b"printf '\\033]0;advanced\\007%s%s\\n' later output\r")
        .expect("write during scroll");
    let until = Instant::now() + Duration::from_secs(10);
    while ui
        .node("terminal-tab")
        .expect("terminal-tab")
        .control
        .name()
        != "advanced"
    {
        ui.poll_local(|| {});
        assert!(Instant::now() < until, "no title change while reading");
        std::thread::sleep(Duration::from_millis(5));
    }
    let stable = read(&mut ui, "row-18");
    assert_eq!(stable.text(), earlier.text());
    assert_eq!(stable.remap_utf16(&earlier, range.clone()), Some(range));
    assert!(ui.scroll_document("terminal", -100., false));
    read(&mut ui, "lateroutput");
    assert!(ui.input("terminal-close", Input::Activate));
    assert!(app.terminals().get(id).is_none());
    read(&mut ui, "secondshell");
    terminal_line(&mut ui, "exit");
    let until = Instant::now() + Duration::from_secs(10);
    while ui
        .node("terminal-status")
        .expect("terminal-status")
        .control
        .name()
        != "Session ended"
    {
        ui.poll_local(|| {});
        assert!(Instant::now() < until, "shell did not exit");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ui.input("terminal-new", Input::Activate));
    terminal_line(&mut ui, "pwd");
    read(&mut ui, home.join("project").to_str().expect("UTF-8 path"));
    assert!(
        matches!(&ui.node("draft").expect("draft").control,Control::Editor{value,..} if value=="untouched 🍊")
    );
    fs::rename(home.join("project"), home.join("original")).expect("move project");
    fs::create_dir(home.join("other")).expect("replacement directory");
    std::os::unix::fs::symlink(home.join("other"), home.join("project"))
        .expect("replace project with symlink");
    assert!(ui.input("terminal-new", Input::Activate));
    let until = Instant::now() + Duration::from_secs(10);
    while ui
        .node("terminal-status")
        .expect("terminal-status")
        .control
        .name()
        == "Starting…"
    {
        ui.poll_local(|| {});
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        ui.node("terminal-error").is_some(),
        "shell started in a different project"
    );
    assert_eq!(app.terminals().list().len(), 1);
    drop(ui);
    assert!(app.terminals().list().is_empty());
}
