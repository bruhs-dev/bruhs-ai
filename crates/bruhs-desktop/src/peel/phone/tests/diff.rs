use super::*;
use bruhs_mobile_client::{client::TextSource, FailureKind};
use bruhs_models::mobile::{MobileScopes, TEXT_BYTES};
use std::{fs, path::Path};

const DRAFT: &str = "Private desktop draft 🍊";

pub(super) fn repository(root: &Path) -> PathBuf {
    assert!(std::env::var_os("BRUHS_CONNECT_UDP_PORT").is_none());
    let repo = root.join("orchard");
    fs::create_dir(&repo).unwrap();
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("GIT_") {
                git.env_remove(key);
            }
        }
        let output = git
            .current_dir(&repo)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    git(&["init", "--quiet", "--template="]);
    git(&["config", "core.excludesFile", "/dev/null"]);
    fs::write(repo.join(".gitignore"), "private.txt\n").unwrap();
    fs::write(repo.join("trees.txt"), "pear\n").unwrap();
    git(&["add", ".gitignore", "trees.txt"]);
    git(&["commit", "-qm", "Plant a pear tree"]);
    fs::write(repo.join("trees.txt"), "apple\n").unwrap();
    fs::write(repo.join("new.txt"), "cherry\n").unwrap();
    fs::write(repo.join("private.txt"), "ignored secret\n").unwrap();

    repo
}

fn project(root: &Path) -> Session<impl App> {
    let repo = repository(root);
    let app = chat::desktop_with_files(
        Some(root),
        Some(&repo),
        "codex/test".into(),
        models,
        None,
        local_services(),
        |turn| {
            assert!(turn.project_scoped);
            assert_eq!(turn.prompt, "Review the orchard");
            Box::new(Reply(true))
        },
    )
    .unwrap();
    let mut ui = Session::new(app, 1180., 820.);
    assert!(ui.input("draft", Input::Edit("Review the orchard".into())));
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    assert!(ui.input("draft", Input::Edit(DRAFT.into())));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    ui
}

async fn pair(ui: &mut Session<impl App>, diff: bool) -> HostClient<HttpsTransport> {
    let clipboard = Rc::new(RefCell::new(None));
    ui.set_clipboard_writer({
        let clipboard = clipboard.clone();
        move |value| {
            *clipboard.borrow_mut() = Some(parse_pairing(value, false).unwrap());
            true
        }
    });
    wait(ui, |ui| ui.node("sharing-pair").is_some()).await;
    let mut scopes = MobileScopes::from([MobileScope::Read]);
    let name = if diff {
        assert!(ui.input("sharing-diff", Input::Activate));
        assert!(ui.node("sharing-copy").is_none());
        assert!(ui.input("sharing-diff-confirm", Input::Activate));
        scopes.insert(MobileScope::Diff);
        "Changes"
    } else {
        assert!(ui.input("sharing-pair", Input::Activate));
        "Reader"
    };
    assert!(clipboard.borrow().is_none());
    assert!(ui.input("sharing-copy", Input::Activate));
    let pairing = clipboard.borrow_mut().take().unwrap();
    assert!(pairing.pin.is_some());
    assert!(pairing.origin.starts_with("https://localhost:"));
    assert!(pairing.addresses.is_empty() && pairing.peer.is_none());
    let client = HttpsTransport::new().unwrap();
    let issued = pair_desktop(&client, &pairing, name, false).await.unwrap();
    assert_eq!(issued.device.scopes, scopes);
    wait(ui, |ui| ui.node("sharing-pair").is_some()).await;
    HostClient::new(paired_host(&pairing, issued).unwrap(), client, false).unwrap()
}

#[tokio::test]
async fn peel_phone_diff_requires_separate_consent_and_revokes_only_the_selected_device() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut ui = project(root.path());
    let reader = pair(&mut ui, false).await;
    let phone = pair(&mut ui, true).await;
    let threads = request(&mut ui, reader.thread_catalog()).await.unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].project, "orchard");
    let id = &threads[0].id;
    assert_eq!(
        request(&mut ui, reader.text(id, 0, None, TextSource::Diff))
            .await
            .unwrap_err()
            .kind,
        FailureKind::Forbidden
    );
    let write = command(
        phone.session().await.unwrap().next_sequence,
        MobileAction::Prompt {
            thread_id: id.clone(),
            text: "Unauthorized prompt".into(),
        },
    );
    assert_eq!(
        request(&mut ui, phone.command(&write))
            .await
            .unwrap_err()
            .kind,
        FailureKind::Forbidden
    );
    let snapshot = request(&mut ui, phone.thread(id, None)).await.unwrap();
    assert_eq!(snapshot.messages.len(), 2);
    assert!(!serde_json::to_string(&snapshot).unwrap().contains(DRAFT));
    let page = request(&mut ui, phone.text(id, 0, None, TextSource::Diff))
        .await
        .unwrap();
    assert!(page.text.contains("-pear\n+apple\n"));
    assert!(page.text.contains("+++ b/new.txt"));
    #[cfg(unix)]
    assert!(page.text.contains("+cherry\n"));
    assert!(!page.text.contains("private.txt"));
    assert!(!page.text.contains("ignored secret"));
    assert!(!page.text.contains(DRAFT));

    let peel::Control::List { rows, .. } = &ui.node("sharing-devices").unwrap().control else {
        panic!("missing paired devices");
    };
    let device = rows
        .items()
        .iter()
        .find(|row| row.label.as_ref() == "Changes")
        .unwrap()
        .id;
    assert!(ui.input("sharing-devices", Input::Open(device)));
    assert!(ui.input("sharing-revoke", Input::Activate));
    assert_eq!(
        request(&mut ui, phone.text(id, 0, None, TextSource::Diff))
            .await
            .unwrap_err()
            .kind,
        FailureKind::Unauthorized
    );
    assert_eq!(
        request(&mut ui, reader.thread(id, None)).await.unwrap(),
        snapshot
    );
    wait(&mut ui, |ui| ui.node("sharing-busy").is_none()).await;
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-start").is_some()).await;
    assert!(ui.dismiss_dialog());
    assert!(
        matches!(&ui.node("draft").unwrap().control, peel::Control::Editor { value, .. } if value == DRAFT)
    );
}

#[tokio::test]
async fn peel_phone_diff_pages_are_bound_to_the_visible_thread_and_working_tree_revision() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let mut ui = project(root.path());
    let phone = pair(&mut ui, true).await;
    assert!(ui.dismiss_dialog());
    let threads = request(&mut ui, phone.thread_catalog()).await.unwrap();
    let id = &threads[0].id;
    for wrong in [&threads[0].project, &Uuid::new_v4().to_string()] {
        let failure = request(&mut ui, phone.text(wrong, 0, None, TextSource::Diff))
            .await
            .unwrap_err();
        assert!(matches!(
            failure.kind,
            FailureKind::Conflict | FailureKind::Forbidden
        ));
    }

    let tracked = root.path().join("orchard/trees.txt");
    let line = "🍊".repeat(TEXT_BYTES / "🍊".len());
    fs::write(&tracked, format!("{line}\n")).unwrap();
    let first = request(&mut ui, phone.text(id, 0, None, TextSource::Diff))
        .await
        .unwrap();
    let offset = first.next_offset.unwrap();
    assert_eq!(offset, first.text.len());
    assert_eq!(
        request(&mut ui, phone.text(id, offset, None, TextSource::Diff))
            .await
            .unwrap_err()
            .kind,
        FailureKind::Conflict
    );
    let next = || phone.text(id, offset, Some(&first.revision), TextSource::Diff);
    let second = request(&mut ui, next()).await.unwrap();
    assert_eq!(second.next_offset, None);
    assert!(!first.source_truncated && !second.source_truncated);
    let full = format!("{}{}", first.text, second.text);
    assert!(full.contains(&format!("-pear\n+{line}\n")));
    assert!(full.contains("+++ b/new.txt"));

    fs::write(&tracked, format!("{line}\nplum\n")).unwrap();
    assert_eq!(
        request(&mut ui, next()).await.unwrap_err().kind,
        FailureKind::Conflict
    );
    let fresh = request(&mut ui, phone.text(id, 0, None, TextSource::Diff))
        .await
        .unwrap();
    assert_ne!(fresh.revision, first.revision);
    assert!(ui.input("threads", Input::ContextMenu(0, "archive")));
    let failure = request(
        &mut ui,
        phone.text(
            id,
            fresh.next_offset.unwrap(),
            Some(&fresh.revision),
            TextSource::Diff,
        ),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        failure.kind,
        FailureKind::Conflict | FailureKind::Forbidden
    ));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-start").is_some()).await;
}
