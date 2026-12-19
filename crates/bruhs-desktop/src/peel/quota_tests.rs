use super::*;
use peel::{edit, App, Control, Input, Request, Session};
use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    process::Command,
    time::{Duration, Instant},
};

const CHILD: &str = "BRUHS_PEEL_QUOTA_CHILD";

const CLAUDE: &str = r#"#!/bin/sh
case "$1 $2" in
    "auth status") echo '{"loggedIn":true}'; exit 0 ;;
esac
IFS= read -r frame || exit 11
case "$frame" in
    *bruhs-models*) exit 0 ;;
esac
echo call >> "$HOME/claude-calls"
echo '{"type":"system","subtype":"init","session_id":"limited-claude"}'
echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Started the task"}}}'
while [ ! -f "$HOME/release" ]; do /bin/sleep 0.02; done
echo '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour","resetsAt":'"$(cat "$HOME/resets-at")"'}}'
echo 'Claude AI usage limit reached' >&2
exit 1
"#;

fn reply(ui: &Session<impl App>) -> String {
    match ui.node("reply").map(|n| &n.control) {
        Some(Control::Document { text, .. }) => text.text(),
        _ => String::new(),
    }
}

fn wait<M: App>(
    ui: &mut Session<M>,
    jobs: &mut Vec<Request<M::Action>>,
    ready: impl Fn(&Session<M>, &[Request<M::Action>]) -> bool,
    what: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        ui.poll_local(|| {});
        jobs.extend(ui.take_requests());
        if ready(ui, jobs) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn take<A>(jobs: &mut Vec<Request<A>>, key: &str) -> Option<Request<A>> {
    let index = jobs.iter().rposition(|r| r.key() == Some(key))?;
    let job = jobs.remove(index);
    jobs.retain(|r| r.key() != Some(key));
    Some(job)
}

fn send(ui: &mut Session<impl App>, text: &str) {
    assert!(ui.input("draft", Input::Edit(text.into())));
    assert!(ui
        .editor_command("draft", text.len()..text.len(), edit::Command::Enter)
        .is_some());
}

#[test]
fn peel_limited_claude_turn_holds_the_queue_and_arms_the_desktop_resume() {
    if env::var_os(CHILD).is_none() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let bin = root.join("bin");
        fs::create_dir(&bin).unwrap();
        fs::create_dir(root.join("project")).unwrap();
        fs::write(bin.join("claude"), CLAUDE).unwrap();
        fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o700)).unwrap();
        let status = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "quota_tests::peel_limited_claude_turn_holds_the_queue_and_arms_the_desktop_resume",
                "--nocapture",
            ])
            .current_dir(&root)
            .env_clear()
            .env(CHILD, "1")
            .env("HOME", &root)
            .env("PATH", format!("{}:/bin:/usr/bin", bin.display()))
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
        assert!(root.join("claude-calls").is_file(), "the child must run");
        return;
    }
    let home = env::current_dir().unwrap();
    assert_eq!(env::var_os("HOME").unwrap(), home.as_os_str());
    let project = home.join("project");
    let reset_s = bruhs_models::EpochMs::now().as_millis() / 1000 + 3600;
    fs::write("resets-at", reset_s.to_string()).unwrap();
    let folder = project.to_str().unwrap();
    fs::write(
        "desktop-state.json",
        serde_json::json!({
            "threads": [],
            "quota_prefs": { "snooze": true },
            "project_defaults": { folder: { "resume_limited": true } },
        })
        .to_string(),
    )
    .unwrap();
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
    let mut ui = Session::new(
        desktop(
            runtime.handle().clone(),
            app,
            Some(&project),
            "claude/fixture".parse().unwrap(),
        )
        .unwrap(),
        1280.,
        740.,
    );
    let mut jobs = Vec::new();
    wait(
        &mut ui,
        &mut jobs,
        |ui, _| ui.node("setup-title").is_none(),
        "the Claude account",
    );
    send(&mut ui, "Long task");
    wait(
        &mut ui,
        &mut jobs,
        |ui, _| reply(ui).contains("Started the task"),
        "the running turn",
    );
    send(&mut ui, "Queued follow-up");
    fs::write("release", "").unwrap();
    wait(
        &mut ui,
        &mut jobs,
        |_, jobs| jobs.iter().any(|r| r.key() == Some("quota-lookup")),
        "the limited turn",
    );
    let lookup = take(&mut jobs, "quota-lookup").unwrap();
    let before = bruhs_models::EpochMs::now().as_millis();
    assert!(ui.complete(lookup.run().unwrap()));
    jobs.extend(ui.take_requests());
    let wake = take(&mut jobs, "next-snooze").expect("the global setting snoozed the thread");
    let wake = i64::try_from(wake.delay().unwrap().as_millis()).unwrap();
    let until = reset_s * 1000;
    assert!(
        (until - before - 1000..=until - before).contains(&wake),
        "snoozed until the reset: {wake} ms"
    );
    let Some(Control::List { rows, .. }) = ui.node("threads").map(|n| &n.control) else {
        panic!("thread list")
    };
    assert!(
        rows.items()
            .iter()
            .any(|row| row.label.starts_with("Snoozed (1)")),
        "the thread moved to Snoozed"
    );
    let timer = take(&mut jobs, "quota-resume").expect("the desktop settings armed a resume");
    assert_eq!(timer.delay(), Some(Duration::from_secs(60)));
    drop(timer);
    assert!(ui.input("details-toggle", Input::Activate));
    assert!(ui.input("detail-activity", Input::Activate));
    let row = ui
        .node("detail-turn-limit")
        .expect("limit row")
        .control
        .name()
        .to_owned();
    assert!(row.starts_with("Usage limit resets "), "{row}");
    ui.dismiss_dialog();
    std::thread::sleep(Duration::from_millis(200));
    ui.poll_local(|| {});
    let calls = fs::read_to_string("claude-calls").unwrap();
    assert_eq!(
        calls.lines().count(),
        1,
        "the queued follow-up waits: {calls}"
    );
    assert!(ui
        .node("notice")
        .is_some_and(|n| n.control.name().contains("Queue paused, 1 queued")));
}
