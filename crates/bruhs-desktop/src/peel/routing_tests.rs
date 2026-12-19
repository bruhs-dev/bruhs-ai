use super::*;
use peel::{edit, App, Control, Input, Session};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

const CHILD: &str = "BRUHS_PEEL_ROUTING_CHILD";

const CODEX: &str = r#"#!/bin/sh
if [ "$1" = login ] && [ "$2" = status ]; then
    echo "Logged in using ChatGPT"
    exit 0
fi
exit 9
"#;

const CURSOR: &str = r#"#!/bin/sh
case "$1" in
    --version) echo "2026.12.01"; exit 0 ;;
    status) echo "Logged in as fixture@example.com"; exit 0 ;;
    --list-models|models) exit 0 ;;
esac
printf '%s\n' "$*" >> "$HOME/cursor-calls"
/bin/cat > "$HOME/cursor-prompt"
printf '%s\n' '{"type":"system","subtype":"init","session_id":"cursor-session"}'
printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"text","text":"Cursor fixture answer"}]}}'
printf '%s\n' '{"type":"result","subtype":"success","session_id":"cursor-session","result":"Cursor fixture answer"}'
"#;

fn executable(path: PathBuf, script: &str) {
    fs::write(&path, script).expect("write fixture CLI");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
        .expect("make fixture CLI executable");
}

fn checkpoint(dir: &Path, prefix: &str) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()? {
        let path = entry.ok()?.path();
        if path.is_dir() {
            if let Some(found) = checkpoint(&path, prefix) {
                return Some(found);
            }
        } else if path.parent().is_some_and(|p| p.ends_with("peel"))
            && path.extension().is_some_and(|x| x == "json")
            && path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix))
        {
            return Some(path);
        }
    }
    None
}

fn wait<M: App>(ui: &mut Session<M>, ready: impl Fn(&Session<M>) -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ready(ui) {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
        ui.poll_local(|| {});
    }
}

fn send(ui: &mut Session<impl App>, text: &str) {
    assert!(ui.input("draft", Input::Edit(text.into())));
    assert!(ui
        .editor_command("draft", text.len()..text.len(), edit::Command::Enter)
        .is_some());
}

fn reply(ui: &Session<impl App>) -> String {
    match ui.node("reply").map(|n| &n.control) {
        Some(Control::Document { text, .. }) => text.text(),
        _ => String::new(),
    }
}

fn idle_with(ui: &Session<impl App>, count: usize) -> bool {
    ui.node("send").is_some_and(|n| n.control.name() == "Send")
        && reply(ui).matches("Cursor fixture answer").count() == count
}

#[test]
fn peel_window_routes_each_thread_to_the_runtime_of_its_model() {
    if env::var_os(CHILD).is_none() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let bin = root.join("bin");
        fs::create_dir(&bin).unwrap();
        fs::create_dir(root.join("project")).unwrap();
        executable(bin.join("codex"), CODEX);
        executable(root.join("cursor-agent"), CURSOR);
        let status = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "routing_tests::peel_window_routes_each_thread_to_the_runtime_of_its_model",
                "--nocapture",
            ])
            .current_dir(&root)
            .env_clear()
            .env(CHILD, "1")
            .env("HOME", &root)
            .env("PATH", &bin)
            .env("BRUHS_CURSOR_BIN", root.join("cursor-agent"))
            .env("CODEX_HOME", root.join("codex"))
            .env("CLAUDE_CONFIG_DIR", root.join("claude"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("BRUHS_WORKBENCH_DIR", root.join("workbench"))
            .env("BRUHS_ATTACHMENTS_DIR", root.join("attachments"))
            .env("BRUHS_DESKTOP_STATE_FILE", root.join("desktop-state.json"))
            .status()
            .unwrap();
        assert!(status.success());
        assert!(root.join("cursor-calls").is_file(), "the child must run");
        return;
    }
    let home = env::current_dir().unwrap();
    assert_eq!(env::var_os("HOME").unwrap(), home.as_os_str());
    let runtime = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let app = Arc::new(
        AppState::builder()
            .secret_store(bruhs_core::secrets::SecretStore::in_memory())
            .connections(bruhs_core::connections::Connections::in_memory())
            .build(),
    );
    let project = home.join("project");
    let open = |model: &str| {
        Session::new(
            desktop(
                runtime.handle().clone(),
                app.clone(),
                Some(&project),
                model.parse().unwrap(),
            )
            .unwrap(),
            1280.,
            740.,
        )
    };

    let cursor = open("cursor/default");
    assert!(cursor.node("draft").is_some());
    drop(cursor);

    let mut ui = open("codex/fixture");
    assert!(ui.input("draft", Input::Edit("keep".into())));
    drop(ui);
    let file = checkpoint(&home, "codex-").expect("Codex window checkpoint");
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let thread = &mut saved["threads"][0];
    thread["model_id"] = "cursor/default".into();
    thread["session_id"] = "codex-session".into();
    thread["session_provider"] = "codex".into();
    thread["peel_draft"] = "".into();
    fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();

    let mut ui = open("codex/fixture");
    wait(
        &mut ui,
        |ui| ui.node("setup-title").is_none(),
        "the Cursor account",
    );
    send(&mut ui, "routed question");
    wait(&mut ui, |ui| idle_with(ui, 1), "the first Cursor reply");
    let calls = fs::read_to_string("cursor-calls").unwrap();
    assert_eq!(calls.lines().count(), 1);
    assert!(calls.contains("--print"), "{calls}");
    assert!(!calls.contains("--resume"), "{calls}");
    assert!(fs::read_to_string("cursor-prompt")
        .unwrap()
        .ends_with("routed question"));

    send(&mut ui, "follow up");
    wait(&mut ui, |ui| idle_with(ui, 2), "the second Cursor reply");
    let calls = fs::read_to_string("cursor-calls").unwrap();
    let second = calls.lines().nth(1).expect("second Cursor call");
    assert!(
        second
            .split_whitespace()
            .any(|a| a == "--resume=cursor-session"),
        "{calls}"
    );
    drop(ui);
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(saved["threads"][0]["model_id"], "cursor/default");
    assert_eq!(saved["threads"][0]["session_id"], "cursor-session");
    assert_eq!(saved["threads"][0]["session_provider"], "cursor");
}
