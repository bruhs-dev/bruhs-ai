use peel::{edit, App, Control, Input, Request, Session};
use std::time::{Duration, Instant};

pub(super) fn take_work<M: App>(ui: &mut Session<M>) -> Vec<Request<M::Action>> {
    let (trust, rest): (Vec<_>, Vec<_>) = ui.take_requests().into_iter().partition(|read| {
        matches!(
            read.key(),
            Some(
                "workspace-trust" | "worktree-repo-defaults" | "setup-ready-agents" | "git-summary"
            )
        )
    });
    for read in trust {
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
