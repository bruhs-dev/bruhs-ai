use super::*;
use bruhs_mobile_client::{
    transport::{Transport, WireRequest, WireResponse},
    ClientResult, FailureKind,
};
use bruhs_models::mobile::{MobileLinkStatus, MobileLinkTarget, MobileThreadState};
use std::path::Path;

const PRIVATE_PARENT: &str = "private-project-parent";
const DRAFT: &str = "Unsent desktop notes";

struct Pinned(HttpsTransport);

impl Transport for Pinned {
    async fn send(&self, request: WireRequest) -> ClientResult<WireResponse> {
        assert!(request.pin.is_some());
        let response = self.0.send(request).await?;
        let body = std::str::from_utf8(&response.body).unwrap();
        assert!(!body.contains(PRIVATE_PARENT));
        assert!(!body.contains(DRAFT));
        Ok(response)
    }
}

fn desktop(root: &Path) -> (Session<impl App>, mpsc::UnboundedReceiver<chat::Request>) {
    assert!(std::env::var_os("BRUHS_CONNECT_UDP_PORT").is_none());
    let project = root.join(PRIVATE_PARENT).join("orchard");
    std::fs::create_dir_all(&project).unwrap();
    let expected = project.canonicalize().unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    let app = chat::desktop_with_files(
        Some(root),
        Some(&project),
        "codex/test".into(),
        models,
        None,
        local_services(),
        move |turn| {
            assert!(turn.project_scoped);
            assert_eq!(turn.project_path.as_deref(), expected.to_str());
            tx.send(turn).unwrap();
            Box::new(Reply(true))
        },
    )
    .unwrap();
    let mut ui = Session::new(app, 1180., 820.);
    assert!(ui.input("draft", Input::Edit(DRAFT.into())));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    (ui, rx)
}

async fn pair(ui: &mut Session<impl App>, name: &str, projects: bool) -> HostClient<Pinned> {
    let clipboard = Rc::new(RefCell::new(None));
    ui.set_clipboard_writer({
        let clipboard = clipboard.clone();
        move |value| {
            *clipboard.borrow_mut() = Some(parse_pairing(value, false).unwrap());
            true
        }
    });
    wait(ui, |ui| ui.node("sharing-pair-prompts").is_some()).await;
    assert!(ui.input("sharing-pair-prompts", Input::Activate));
    let mut scopes = MobileScopes::from([MobileScope::Read, MobileScope::Prompt]);
    if projects {
        assert!(ui.input("sharing-projects-toggle", Input::Activate));
        scopes.insert(MobileScope::LinkedDrafts);
    }
    assert!(ui.node("sharing-copy").is_none());
    assert!(ui.input("sharing-prompts-confirm", Input::Activate));
    assert!(clipboard.borrow().is_none());
    assert!(ui.input("sharing-copy", Input::Activate));
    let pairing = clipboard.borrow_mut().take().unwrap();
    assert!(pairing.origin.starts_with("https://localhost:"));
    assert!(pairing.addresses.is_empty() && pairing.peer.is_none());
    let client = Pinned(HttpsTransport::new().unwrap());
    let issued = pair_desktop(&client, &pairing, name, false).await.unwrap();
    assert_eq!(issued.device.scopes, scopes);
    wait(ui, |ui| ui.node("sharing-copy").is_none()).await;
    HostClient::new(paired_host(&pairing, issued).unwrap(), client, false).unwrap()
}

async fn offered_project(ui: &mut Session<impl App>, phone: &HostClient<Pinned>) -> Uuid {
    let projects = request(ui, phone.projects()).await.unwrap();
    assert_eq!(projects.len(), 1);
    assert_eq!(projects[0].name, "orchard");
    assert!(projects[0].existing_only && projects[0].current);
    assert!(!projects[0].id.is_nil());
    projects[0].id
}

fn open(sequence: u64, project: Uuid) -> MobileCommand {
    command(
        sequence,
        MobileAction::OpenLinkedDraft {
            target: MobileLinkTarget {
                project_id: Some(project),
                repository: None,
                provider: None,
                model: None,
                pull_request: None,
            },
        },
    )
}

async fn send_prompt(
    ui: &mut Session<impl App>,
    phone: &HostClient<Pinned>,
    turns: &mut mpsc::UnboundedReceiver<chat::Request>,
    thread_id: &str,
) {
    let prompt = command(
        phone.session().await.unwrap().next_sequence,
        MobileAction::Prompt {
            thread_id: thread_id.into(),
            text: "Review the orchard".into(),
        },
    );
    let receipt = request(ui, phone.command(&prompt)).await.unwrap();
    assert_eq!(
        receipt.outcome,
        MobileCommandOutcome::Accepted { queued: false }
    );
    let turn = turns.try_recv().unwrap();
    assert_eq!(turn.thread_id, thread_id);
    assert_eq!(turn.prompt, "Review the orchard");
    assert!(turns.is_empty());
}

async fn stop(ui: &mut Session<impl App>) {
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(ui, |ui| ui.node("sharing-start").is_some()).await;
}

#[tokio::test]
async fn peel_phone_projects_require_fresh_consent_and_an_id_offered_to_this_device() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, mut turns) = desktop(root.path());
    let first = pair(&mut ui, "First", true).await;
    let prompts = pair(&mut ui, "Prompts only", false).await;
    let second = pair(&mut ui, "Second", true).await;
    assert!(ui.dismiss_dialog());
    let before = request(&mut ui, first.thread_catalog()).await.unwrap();
    assert_eq!(before.len(), 1);
    let project = offered_project(&mut ui, &first).await;
    assert_ne!(project.to_string(), before[0].id);
    assert_ne!(offered_project(&mut ui, &second).await, project);
    assert_eq!(
        request(&mut ui, prompts.projects()).await.unwrap_err().kind,
        FailureKind::Forbidden
    );
    let sequence = prompts.session().await.unwrap().next_sequence;
    assert_eq!(
        request(&mut ui, prompts.command(&open(sequence, project)))
            .await
            .unwrap_err()
            .kind,
        FailureKind::Forbidden
    );
    let sequence = second.session().await.unwrap().next_sequence;
    for cmd in [open(sequence, project), open(sequence + 1, Uuid::new_v4())] {
        let receipt = request(&mut ui, second.command(&cmd)).await.unwrap();
        assert!(matches!(
            receipt.outcome,
            MobileCommandOutcome::Rejected { .. }
        ));
    }
    assert_eq!(
        request(&mut ui, first.thread_catalog()).await.unwrap(),
        before
    );
    assert!(turns.is_empty());
    send_prompt(&mut ui, &prompts, &mut turns, &before[0].id).await;
    stop(&mut ui).await;
}

#[tokio::test]
async fn peel_phone_projects_replay_one_empty_linked_draft_and_send_only_on_a_separate_prompt() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, mut turns) = desktop(root.path());
    let phone = pair(&mut ui, "Owner", true).await;
    let other = pair(&mut ui, "Other", true).await;
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    let before = request(&mut ui, phone.thread_catalog()).await.unwrap();
    assert_eq!(before.len(), 1);
    let original = &before[0].id;
    let project = offered_project(&mut ui, &phone).await;
    let cmd = open(phone.session().await.unwrap().next_sequence, project);
    let receipt = request(&mut ui, phone.command(&cmd)).await.unwrap();
    assert!(matches!(
        receipt.outcome,
        MobileCommandOutcome::Accepted { .. }
    ));
    let link = request(&mut ui, phone.linked_draft(cmd.id)).await.unwrap();
    assert_eq!(link.link_id, cmd.id);
    let MobileLinkStatus::Ready {
        thread_id,
        model,
        model_fallback: false,
        without_project: false,
    } = &link.state
    else {
        panic!("expected a ready project draft, got {link:?}");
    };
    assert_ne!(thread_id, original);
    assert_eq!(
        request(&mut ui, phone.command(&cmd)).await.unwrap(),
        receipt
    );
    assert_eq!(
        request(&mut ui, phone.linked_draft(cmd.id)).await.unwrap(),
        link
    );
    assert!(matches!(
        request(&mut ui, other.linked_draft(cmd.id))
            .await
            .unwrap_err()
            .kind,
        FailureKind::Forbidden | FailureKind::Conflict
    ));
    let after = request(&mut ui, phone.thread_catalog()).await.unwrap();
    assert_eq!(after.len(), 2);
    assert!(after.contains(&before[0]));
    let empty = request(&mut ui, phone.thread(thread_id, None))
        .await
        .unwrap();
    assert!(after.contains(&empty.thread));
    assert_eq!(empty.thread.project, "orchard");
    assert_eq!(empty.thread.state, MobileThreadState::Idle);
    assert_eq!(model, "codex/test");
    assert_eq!(&empty.model, model);
    assert!(empty.messages.is_empty());
    assert_eq!(empty.queued_prompts, 0);
    assert!(turns.is_empty());
    send_prompt(&mut ui, &phone, &mut turns, thread_id).await;
    assert!(request(&mut ui, phone.thread(original, None))
        .await
        .unwrap()
        .messages
        .is_empty());
    assert!(
        matches!(&ui.node("draft").unwrap().control, peel::Control::Editor { value, .. } if value == DRAFT)
    );
    assert_eq!(ui.take_focus(), None);
    stop(&mut ui).await;
}

#[tokio::test]
async fn peel_phone_projects_model_must_be_offered_and_destination_must_be_listed() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let (mut ui, turns) = desktop(root.path());
    let phone = pair(&mut ui, "Projects", true).await;
    assert!(ui.dismiss_dialog());
    let defaults = request(&mut ui, phone.models(None, None)).await.unwrap();
    assert!(defaults.iter().any(|model| model.id == "codex/next"));
    let id = offered_project(&mut ui, &phone).await;
    let mut next = phone.session().await.unwrap().next_sequence;
    let mut submit = |project_id, repository: Option<&str>, model: Option<&str>| {
        let cmd = command(
            next,
            MobileAction::OpenLinkedDraft {
                target: MobileLinkTarget {
                    project_id,
                    repository: repository.map(str::to_owned),
                    provider: model.map(|_| "codex".to_owned()),
                    model: model.map(str::to_owned),
                    pull_request: None,
                },
            },
        );
        next += 1;
        cmd
    };
    for cmd in [
        submit(None, None, None),
        submit(None, Some("example/repository"), None),
        submit(Some(id), None, Some("codex/unlisted")),
    ] {
        let receipt = request(&mut ui, phone.command(&cmd)).await.unwrap();
        assert!(matches!(
            receipt.outcome,
            MobileCommandOutcome::Rejected { .. }
        ));
    }
    let options = request(&mut ui, phone.models(None, Some(id)))
        .await
        .unwrap();
    assert!(options.iter().any(|model| model.id == "codex/next"));
    let unknown = submit(Some(id), None, Some("codex/unlisted"));
    let receipt = request(&mut ui, phone.command(&unknown)).await.unwrap();
    assert!(matches!(
        receipt.outcome,
        MobileCommandOutcome::Rejected { .. }
    ));
    let accepted = submit(Some(id), None, Some("codex/next"));
    let receipt = request(&mut ui, phone.command(&accepted)).await.unwrap();
    assert!(matches!(
        receipt.outcome,
        MobileCommandOutcome::Accepted { .. }
    ));
    let link = request(&mut ui, phone.linked_draft(accepted.id))
        .await
        .unwrap();
    assert!(
        matches!(link.state, MobileLinkStatus::Ready { model, model_fallback: false, .. } if model == "codex/next")
    );
    assert_eq!(
        request(&mut ui, phone.thread_catalog())
            .await
            .unwrap()
            .len(),
        2
    );
    assert!(turns.is_empty());
    stop(&mut ui).await;
}

#[tokio::test]
async fn peel_phone_scratch_requires_device_consent_and_keeps_the_desktop_draft_private() {
    fn toggle(ui: &mut Session<impl App>, name: &str) {
        let peel::Control::List { rows, .. } = &ui.node("sharing-devices").unwrap().control else {
            panic!("missing paired devices")
        };
        let row = rows
            .items()
            .iter()
            .find(|row| &*row.label == name)
            .unwrap()
            .id;
        assert!(ui.input("sharing-devices", Input::Open(row)));
        assert!(ui.input("sharing-scratch", Input::Activate));
    }
    async fn check_ownership(
        ui: &mut Session<impl App>,
        first: &HostClient<Pinned>,
        second: &HostClient<Pinned>,
        turns: &mut mpsc::UnboundedReceiver<chat::Request>,
        id: String,
        folders: &Path,
    ) {
        let rows = request(ui, first.thread_catalog()).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, id);
        assert_eq!(rows[0].project, "Scratch");
        assert!(request(ui, first.thread(&id, None))
            .await
            .unwrap()
            .messages
            .is_empty());
        assert!(request(ui, second.thread_catalog())
            .await
            .unwrap()
            .is_empty());
        assert!(request(ui, second.thread(&id, None)).await.is_err());
        assert!(request(ui, second.models(Some(&id), None)).await.is_err());
        let denied = command(
            second.session().await.unwrap().next_sequence,
            MobileAction::Prompt {
                thread_id: id.clone(),
                text: "other device".into(),
            },
        );
        assert!(matches!(
            request(ui, second.command(&denied)).await.unwrap().outcome,
            MobileCommandOutcome::Rejected { .. }
        ));
        assert!(turns.is_empty());
        assert!(!request(ui, first.models(Some(&id), None))
            .await
            .unwrap()
            .is_empty());
        let send = command(
            first.session().await.unwrap().next_sequence,
            MobileAction::Prompt {
                thread_id: id.clone(),
                text: "inspect scratch".into(),
            },
        );
        assert!(matches!(
            request(ui, first.command(&send)).await.unwrap().outcome,
            MobileCommandOutcome::Accepted { queued: false }
        ));
        let turn = turns.try_recv().unwrap();
        assert_eq!(turn.thread_id, id);
        assert_eq!(turn.project_path.as_deref(), folders.join(&id).to_str());
        assert_eq!(turn.model, "codex/next");
        assert!(!turn.project_scoped);
        assert_eq!(turn.prompt, "inspect scratch");
        assert!(
            matches!(&ui.node("draft").unwrap().control,peel::Control::Editor{value,..} if value==DRAFT)
        );
        assert_eq!(ui.take_focus(), None);
    }
    async fn check_disabled(
        ui: &mut Session<impl App>,
        first: &HostClient<Pinned>,
        destination: Uuid,
        link: Uuid,
        id: &str,
        folders: &Path,
    ) {
        assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
        assert!(ui.input("settings-sharing", Input::Activate));
        toggle(ui, "First");
        assert!(request(ui, first.projects()).await.is_err());
        assert!(request(ui, first.linked_draft(link)).await.is_err());
        assert!(request(ui, first.thread_catalog())
            .await
            .unwrap()
            .is_empty());
        assert!(request(ui, first.thread(id, None)).await.is_err());
        toggle(ui, "First");
        assert_ne!(
            request(ui, first.projects()).await.unwrap()[0].id,
            destination
        );
        assert!(request(ui, first.thread(id, None)).await.is_err());
        let stale = open(first.session().await.unwrap().next_sequence, destination);
        assert!(matches!(
            request(ui, first.command(&stale)).await.unwrap().outcome,
            MobileCommandOutcome::Rejected { .. }
        ));
        assert_eq!(folders.read_dir().unwrap().count(), 1);
        assert!(ui.dismiss_dialog());
    }
    async fn check_failed_folder(
        ui: &mut Session<impl App>,
        phone: &HostClient<Pinned>,
        folders: &Path,
    ) {
        let destination = request(ui, phone.projects()).await.unwrap()[0].id;
        let create = open(phone.session().await.unwrap().next_sequence, destination);
        let marker = folders.join("unavailable");
        std::fs::write(&marker, []).unwrap();
        let receipt = request(ui, phone.command(&create)).await.unwrap();
        assert!(matches!(
            receipt.outcome,
            MobileCommandOutcome::Accepted { .. }
        ));
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                match request(ui, phone.linked_draft(create.id))
                    .await
                    .unwrap()
                    .state
                {
                    MobileLinkStatus::Preparing => {
                        tokio::time::sleep(Duration::from_millis(5)).await
                    }
                    MobileLinkStatus::Failed { message } => {
                        assert_eq!(message, "Could not create the scratch folder.");
                        break;
                    }
                    _ => panic!("failed creation exposed a thread"),
                }
            }
        })
        .await
        .unwrap();
        assert!(request(ui, phone.thread_catalog())
            .await
            .unwrap()
            .is_empty());
    }
    fn start(
        root: &Path,
        folders: &Path,
        store: std::path::PathBuf,
    ) -> (Session<impl App>, mpsc::UnboundedReceiver<chat::Request>) {
        struct Folders(std::path::PathBuf);
        impl chat::ScratchHost for Folders {
            fn managed(&self, path: &Path) -> bool {
                path.parent() == Some(&self.0)
            }
            fn create(&self, id: &str) -> Result<std::path::PathBuf, String> {
                if self.0.join("unavailable").exists() {
                    return Err(self.0.display().to_string());
                }
                let path = self.0.join(id);
                std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
                Ok(path)
            }
        }
        let (tx, turns) = mpsc::unbounded_channel();
        let app = chat::desktop_with_files(
            Some(root),
            None,
            "codex/test".into(),
            models,
            None,
            local_services()
                .with_live_store(store)
                .with_scratch(Folders(folders.to_owned())),
            move |turn| {
                tx.send(turn).unwrap();
                Box::new(Reply(true))
            },
        )
        .unwrap();
        (Session::new(app, 1180., 820.), turns)
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let folders = root.join(PRIVATE_PARENT);
    let store = root.join("desktop-state.json");
    let (mut ui, mut turns) = start(&root, &folders, store);
    assert!(ui.input("draft", Input::Edit(DRAFT.into())));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    let first = pair(&mut ui, "First", true).await;
    assert!(request(&mut ui, first.projects()).await.is_err());
    assert!(ui.input("sharing-devices", Input::Open(1)));
    assert!(
        ui.input("sharing-scratch", Input::Activate),
        "missing per-device scratch consent"
    );
    let second = pair(&mut ui, "Second", true).await;
    assert!(request(&mut ui, second.projects()).await.is_err());
    toggle(&mut ui, "Second");
    let offered = request(&mut ui, first.projects()).await.unwrap();
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].name, "New scratch chat");
    assert!(offered[0].existing_only && !offered[0].current);
    let destination = offered[0].id;
    assert_ne!(
        request(&mut ui, second.projects()).await.unwrap()[0].id,
        destination
    );
    assert!(request(&mut ui, second.models(None, Some(destination)))
        .await
        .is_err());
    let other = open(second.session().await.unwrap().next_sequence, destination);
    assert!(matches!(
        request(&mut ui, second.command(&other))
            .await
            .unwrap()
            .outcome,
        MobileCommandOutcome::Rejected { .. }
    ));
    assert!(!folders.exists());
    assert!(ui.dismiss_dialog());
    let _ = ui.take_focus();
    let models = request(&mut ui, first.models(None, Some(destination)))
        .await
        .unwrap();
    assert!(models.iter().any(|m| m.id == "codex/next"));
    let mut create = open(first.session().await.unwrap().next_sequence, destination);
    let MobileAction::OpenLinkedDraft { target } = &mut create.action else {
        unreachable!()
    };
    target.provider = Some("codex".into());
    target.model = Some("codex/next".into());
    let receipt = request(&mut ui, first.command(&create)).await.unwrap();
    assert!(matches!(
        receipt.outcome,
        MobileCommandOutcome::Accepted { .. }
    ));
    assert_eq!(
        request(&mut ui, first.command(&create)).await.unwrap(),
        receipt
    );
    let id = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            match request(&mut ui, first.linked_draft(create.id))
                .await
                .unwrap()
                .state
            {
                MobileLinkStatus::Preparing => tokio::time::sleep(Duration::from_millis(5)).await,
                MobileLinkStatus::Ready { thread_id, .. } => break thread_id,
                _ => panic!("scratch creation failed"),
            }
        }
    })
    .await
    .unwrap();
    assert!(turns.is_empty());
    assert_eq!(folders.read_dir().unwrap().count(), 1);
    Box::pin(check_ownership(
        &mut ui,
        &first,
        &second,
        &mut turns,
        id.clone(),
        &folders,
    ))
    .await;
    Box::pin(check_disabled(
        &mut ui,
        &first,
        destination,
        create.id,
        &id,
        &folders,
    ))
    .await;
    Box::pin(check_failed_folder(&mut ui, &first, &folders)).await;
    assert!(turns.is_empty());
    stop(&mut ui).await;
}
