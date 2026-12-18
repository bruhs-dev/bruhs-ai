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
