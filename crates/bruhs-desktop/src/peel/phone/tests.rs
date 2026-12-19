use super::*;
use bruhs_mobile_client::{
    client::{pair_desktop, paired_host, HostClient},
    host::parse_pairing,
    transport::HttpsTransport,
};
use bruhs_peel::chat;
use peel::{App, Input, Session, Shortcut};
use std::{cell::RefCell, rc::Rc};

use bruhs_models::{
    mobile::{MobileCommand, MobileCommandOutcome},
    Uuid,
};

fn loopback() -> MobileResult<(SocketAddr, reqwest::Url)> {
    Ok((
        SocketAddr::from(([127, 0, 0, 1], 0)),
        "https://localhost:0/".parse().unwrap(),
    ))
}

fn local_services() -> chat::DesktopServices {
    let runtime = Handle::current();
    let files = chat::FileStore::new(|_, _| panic!("no upload"), |_| false);
    chat::DesktopServices::from(files).with_phone_host(move |path| {
        Box::new(Desktop {
            lifetime: Lifetime::default(),
            remote: false,
            relay_token: || panic!("local pairing must never read relay credentials"),
            runtime,
            directory: path,
            phase: Phase::Off,
            error: None,
            endpoint: loopback,
        })
    })
}

fn command(sequence: u64, action: MobileAction) -> MobileCommand {
    MobileCommand {
        id: Uuid::new_v4(),
        sequence,
        action,
    }
}

struct Reply(bool);

impl chat::Turn for Reply {
    fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<chat::Event> {
        Poll::Ready(if std::mem::take(&mut self.0) {
            chat::Event::Result {
                answer: "The fixture is ready.".into(),
                duration_ms: 15,
                usage: None,
            }
        } else {
            chat::Event::Done
        })
    }
}

async fn wait<M: App>(ui: &mut Session<M>, ready: impl Fn(&Session<M>) -> bool) {
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            ui.poll_local(|| {});
            if ready(ui) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
    })
    .await
    .expect("desktop action timed out");
}

async fn request<M: App, T>(ui: &mut Session<M>, future: impl Future<Output = T>) -> T {
    tokio::pin!(future);
    tokio::select! {
        response = &mut future => response,
        () = wait(ui, |_| false) => unreachable!(),
    }
}

#[tokio::test]
async fn peel_phone_access_pairs_once_reads_only_sent_project_messages_and_revokes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let services = local_services();
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(dir.path()),
        "gpt-5.4".into(),
        |_| Err(std::io::Error::other("offline fixture")),
        None,
        services,
        |_| Box::new(Reply(true)),
    )
    .unwrap();
    let mut ui = Session::new(app, 1180., 820.);
    let clipboard = Rc::new(RefCell::new(String::new()));
    ui.set_clipboard_writer({
        let clipboard = clipboard.clone();
        move |value| {
            value.clone_into(&mut clipboard.borrow_mut());
            true
        }
    });
    assert!(ui.input("draft", Input::Edit("Status?".into())));
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    assert!(ui.input("draft", Input::Edit("Unsent private text".into())));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    wait(&mut ui, |session| session.node("sharing-pair").is_some()).await;
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(clipboard.borrow().is_empty());
    assert!(ui.input("sharing-copy", Input::Activate));
    let cancelled = parse_pairing(&clipboard.borrow(), false).unwrap();
    assert!(ui.dismiss_dialog());
    let client = HttpsTransport::new().unwrap();
    assert!(pair_desktop(&client, &cancelled, "Test", false)
        .await
        .is_err());
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(ui.input("sharing-copy", Input::Activate));
    let pairing = parse_pairing(&clipboard.borrow(), false).unwrap();
    assert!(pairing.pin.is_some());
    let issued = pair_desktop(&client, &pairing, "Test", false)
        .await
        .unwrap();
    assert_eq!(issued.device.scopes, [MobileScope::Read].into());
    assert!(pair_desktop(&client, &pairing, "Duplicate", false)
        .await
        .is_err());
    wait(&mut ui, |session| session.node("sharing-copy").is_none()).await;
    let phone = HostClient::new(paired_host(&pairing, issued).unwrap(), client, false).unwrap();
    let catalog = request(&mut ui, phone.thread_catalog()).await.unwrap();
    assert_eq!(catalog.len(), 1);
    let write = command(
        phone.session().await.unwrap().next_sequence,
        MobileAction::Prompt {
            thread_id: catalog[0].id.clone(),
            text: "Read only".into(),
        },
    );
    assert!(request(&mut ui, phone.command(&write)).await.is_err());
    assert!(request(&mut ui, phone.models(Some(&catalog[0].id), None))
        .await
        .is_err());
    let thread = request(&mut ui, phone.thread(&catalog[0].id, None))
        .await
        .unwrap();
    let texts: Vec<_> = thread.messages.iter().map(|m| m.text.as_str()).collect();
    assert_eq!(texts, ["Status?", "The fixture is ready."]);
    assert!(phone.limits(None).await.is_err());
    let phone = std::sync::Arc::new(phone);
    let (tx, mut rx) = mpsc::channel(8);
    let mut stale = thread.clone();
    stale.messages.clear();
    let stream = tokio::spawn({
        let phone = phone.clone();
        async move { phone.follow_thread(stale, tx).await }
    });
    let synced = request(&mut ui, rx.recv()).await.unwrap().unwrap();
    assert_eq!(synced.messages, thread.messages);
    assert!(ui.dismiss_dialog());
    assert!(ui.input("draft", Input::Edit("Second turn".into())));
    assert!(ui.input("send", Input::Activate));
    loop {
        let updated = request(&mut ui, rx.recv()).await.unwrap().unwrap();
        if updated.messages.len() == 4 && !updated.messages[3].streaming {
            assert_eq!(updated.messages[2].text, "Second turn");
            assert_eq!(updated.messages[3].text, "The fixture is ready.");
            break;
        }
    }
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-devices", Input::Open(1)));
    assert!(ui.input("sharing-revoke", Input::Activate));
    assert!(phone.session().await.is_err());
    request(&mut ui, stream).await.unwrap();
    wait(&mut ui, |session| session.node("sharing-busy").is_none()).await;
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(&mut ui, |session| session.node("sharing-busy").is_none()).await;
    assert!(ui.node("sharing-start").is_some());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
}

struct Paused {
    gate: tokio::sync::oneshot::Receiver<()>,
    reply: Reply,
}

impl chat::Turn for Paused {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<chat::Event> {
        if self.reply.0 {
            ready!(Pin::new(&mut self.gate).poll(cx)).unwrap();
        }
        self.reply.poll_event(cx)
    }
}

fn models(
    _: &std::path::Path,
) -> std::io::Result<bruhs_models::delivery::writer_catalog::WriterCatalog> {
    use bruhs_models::{
        agent::AgentProvider,
        delivery::writer_catalog::{WriterCatalog, WriterCliModel},
    };
    Ok(WriterCatalog {
        models: ["codex/test", "codex/next"]
            .map(|id| WriterCliModel {
                id: id.into(),
                label: id.into(),
                provider: AgentProvider::for_model(id),
                options: vec![],
                is_legacy: false,
            })
            .into(),
    })
}

#[tokio::test]
async fn peel_phone_prompts_require_opt_in_and_replay_receipts_without_repeating_turns() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let launched = Rc::new(RefCell::new(Vec::new()));
    let seen = launched.clone();
    let (release, pause) = tokio::sync::oneshot::channel();
    let mut delay = Some(pause);
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(dir.path()),
        "codex/test".into(),
        models,
        None,
        local_services(),
        move |turn| {
            seen.borrow_mut().push((turn.model, turn.prompt));
            match delay.take() {
                Some(gate) => Box::new(Paused {
                    gate,
                    reply: Reply(true),
                }),
                None => Box::new(Reply(true)),
            }
        },
    )
    .unwrap();
    let mut ui = Session::new(app, 1180., 820.);
    let clipboard = Rc::new(RefCell::new(String::new()));
    ui.set_clipboard_writer({
        let clipboard = clipboard.clone();
        move |value| {
            value.clone_into(&mut clipboard.borrow_mut());
            true
        }
    });
    let draft = "Private desktop draft 🍊";
    assert!(ui.input("draft", Input::Edit(draft.into())));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-pair-prompts").is_some()).await;
    assert!(ui.input("sharing-pair-prompts", Input::Activate));
    assert!(ui.node("sharing-copy").is_none());
    assert!(ui.input("sharing-prompts-confirm", Input::Activate));
    assert!(ui.input("sharing-copy", Input::Activate));
    let pairing = parse_pairing(&clipboard.borrow(), false).unwrap();
    let client = HttpsTransport::new().unwrap();
    let issued = pair_desktop(&client, &pairing, "Prompt fixture", false)
        .await
        .unwrap();
    assert_eq!(
        issued.device.scopes,
        [MobileScope::Read, MobileScope::Prompt].into()
    );
    let seq = issued.next_sequence;
    wait(&mut ui, |ui| ui.node("sharing-copy").is_none()).await;
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    let phone = HostClient::new(paired_host(&pairing, issued).unwrap(), client, false).unwrap();
    let list = request(&mut ui, phone.thread_catalog()).await.unwrap();
    assert_eq!(list.len(), 1);
    let id = &list[0].id;
    let set = || MobileAction::SetModel {
        thread_id: id.clone(),
        expected_model: "codex/test".into(),
        model: "codex/next".into(),
    };
    let rejected = request(&mut ui, phone.command(&command(seq, set())))
        .await
        .unwrap();
    assert!(matches!(
        rejected.outcome,
        MobileCommandOutcome::Rejected { .. }
    ));
    let choices = request(&mut ui, phone.models(Some(id), None))
        .await
        .unwrap();
    assert!(choices.iter().any(|m| m.id == "codex/next"));
    let accepted = MobileCommandOutcome::Accepted { queued: false };
    assert_eq!(
        request(&mut ui, phone.command(&command(seq + 1, set())))
            .await
            .unwrap()
            .outcome,
        accepted
    );
    assert!(matches!(
        request(&mut ui, phone.command(&command(seq + 2, set())))
            .await
            .unwrap()
            .outcome,
        MobileCommandOutcome::Rejected { .. }
    ));
    let prompt = |seq, text: &str| {
        command(
            seq,
            MobileAction::Prompt {
                thread_id: id.clone(),
                text: text.into(),
            },
        )
    };
    let first = prompt(seq + 3, "First from phone");
    let receipt = request(&mut ui, phone.command(&first)).await.unwrap();
    assert_eq!(receipt.outcome, accepted);
    assert_eq!(
        request(&mut ui, phone.command(&first)).await.unwrap(),
        receipt
    );
    let second = prompt(seq + 4, "Second from phone");
    let queued = request(&mut ui, phone.command(&second)).await.unwrap();
    assert_eq!(
        queued.outcome,
        MobileCommandOutcome::Accepted { queued: true }
    );
    assert_eq!(
        request(&mut ui, phone.command(&second)).await.unwrap(),
        queued
    );
    assert_eq!(
        phone.session().await.unwrap().last_command,
        Some(queued.clone())
    );
    assert_eq!(launched.borrow().len(), 1);
    let busy = request(&mut ui, phone.thread(id, None)).await.unwrap();
    assert_eq!(busy.queued_prompts, 1);
    assert_eq!(busy.model, "codex/next");
    release.send(()).unwrap();
    wait(&mut ui, |_| launched.borrow().len() == 2).await;
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    let done = request(&mut ui, phone.thread(id, None)).await.unwrap();
    assert_eq!(done.queued_prompts, 0);
    assert_eq!(
        done.messages
            .iter()
            .map(|m| m.text.as_str())
            .collect::<Vec<_>>(),
        [
            "First from phone",
            "The fixture is ready.",
            "Second from phone",
            "The fixture is ready."
        ]
    );
    assert_eq!(
        launched.borrow().as_slice(),
        [
            ("codex/next".into(), "First from phone".into()),
            ("codex/next".into(), "Second from phone".into())
        ]
    );
    assert!(
        matches!(&ui.node("draft").unwrap().control,peel::Control::Editor{value,..} if value==draft)
    );
    assert_eq!(ui.take_focus(), None);
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-start").is_some()).await;
    drop(ui);
    let restored = chat::desktop_with_files(
        Some(dir.path()),
        Some(dir.path()),
        "codex/test".into(),
        models,
        None,
        local_services(),
        |_| panic!("restart or replay relaunched a prompt"),
    )
    .unwrap();
    let mut ui = Session::new(restored, 1180., 820.);
    assert!(
        matches!(&ui.node("draft").unwrap().control,peel::Control::Editor{value,..} if value==draft)
    );
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.node("sharing-start").is_some());
    assert!(ui.input("sharing-start", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-pair").is_some()).await;
    let endpoint = Rc::new(RefCell::new(None));
    ui.set_clipboard_writer({
        let endpoint = endpoint.clone();
        move |link| {
            *endpoint.borrow_mut() = Some(parse_pairing(link, false).unwrap().origin);
            true
        }
    });
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(ui.input("sharing-copy", Input::Activate));
    assert!(ui.input("sharing-cancel", Input::Activate));
    let mut saved = phone.host().clone();
    saved.origin = endpoint.borrow_mut().take().unwrap();
    let phone = HostClient::new(saved, HttpsTransport::new().unwrap(), false).unwrap();
    assert_eq!(
        phone.session().await.unwrap().last_command,
        Some(queued.clone())
    );
    assert_eq!(
        request(&mut ui, phone.command(&second)).await.unwrap(),
        queued
    );
    let history = request(&mut ui, phone.thread(id, None)).await.unwrap();
    assert_eq!(history.model, done.model);
    assert_eq!(history.messages, done.messages);
    assert!(ui.input("sharing-devices", Input::Open(1)));
    assert!(ui.input("sharing-revoke", Input::Activate));
    assert!(request(&mut ui, phone.command(&prompt(seq + 5, "Revoked")))
        .await
        .is_err());
    assert_eq!(launched.borrow().len(), 2);
    wait(&mut ui, |ui| ui.node("sharing-busy").is_none()).await;
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-start").is_some()).await;
}

#[path = "tests/diff.rs"]
mod diff;
#[path = "tests/lifetime.rs"]
mod lifetime;
#[path = "tests/projects.rs"]
mod projects;
#[path = "reviews.rs"]
mod reviews;
#[path = "simulator.rs"]
mod simulator;

#[path = "console.rs"]
mod console;

#[tokio::test]
async fn peel_phone_remote_switch_stops_local_access_and_keeps_local_grants_private() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let directory = root.path().join("phone");
    let remote = directory.join("remote");
    let runtime = Handle::current();
    let files = chat::FileStore::new(|_, _| panic!("no upload"), |_| false);
    let storage = directory.clone();
    let services = chat::DesktopServices::from(files).with_phone_host(move |_| {
        Box::new(Desktop {
            runtime,
            directory: storage,
            lifetime: Lifetime::default(),
            remote: false,
            relay_token: || Err(MobileError::Invalid(RELAY_UNAVAILABLE.into())),
            endpoint: loopback,
            phase: Phase::Off,
            error: None,
        })
    });
    let app = chat::desktop_with_files(
        Some(root.path()),
        Some(root.path()),
        "gpt-5.4".into(),
        |_| Err(std::io::Error::other("offline fixture")),
        None,
        services,
        |_| panic!("no provider call"),
    )
    .unwrap();
    let mut ui = Session::new(app, 1180., 820.);
    let clipboard = Rc::new(RefCell::new(String::new()));
    ui.set_clipboard_writer({
        let clipboard = clipboard.clone();
        move |value| {
            value.clone_into(&mut clipboard.borrow_mut());
            true
        }
    });
    assert!(ui.input("draft", Input::Edit("Unsent 🍊".into())));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    wait(&mut ui, |s| s.node("sharing-pair").is_some()).await;
    assert!(ui.input("sharing-pair", Input::Activate));
    assert!(ui.input("sharing-copy", Input::Activate));
    let pairing = parse_pairing(&clipboard.borrow(), false).unwrap();
    let client = HttpsTransport::new().unwrap();
    let issued = pair_desktop(&client, &pairing, "Local phone", false)
        .await
        .unwrap();
    assert!(issued.relay_token.is_none());
    let device = issued.device.id;
    let phone = HostClient::new(paired_host(&pairing, issued).unwrap(), client, false).unwrap();
    wait(&mut ui, |s| s.node("sharing-devices").is_some()).await;
    assert_eq!(phone.session().await.unwrap().device.id, device);
    assert!(ui.input("sharing-switch", Input::Activate));
    assert!(ui.input("sharing-switch-back", Input::Activate));
    assert_eq!(phone.session().await.unwrap().device.id, device);
    assert!(ui.input("sharing-switch", Input::Activate));
    assert!(ui.input("sharing-switch-confirm", Input::Activate));
    wait(&mut ui, |s| s.node("sharing-busy").is_none()).await;
    assert!(ui.node("sharing-devices").is_none());
    assert!(ui.node("sharing-pair").is_none());
    assert!(phone.session().await.is_err());
    assert!(!remote.exists(), "switching alone must not start Remote");
    let local_id = MobileIdentity::load_or_create(&directory.join("identity.json"))
        .unwrap()
        .owner();
    for _ in 0..2 {
        assert!(ui.input("sharing-start", Input::Activate));
        wait(&mut ui, |s| s.node("sharing-notice").is_some()).await;
        assert!(ui.node("sharing-pair").is_none());
        assert!(ui.node("sharing-devices").is_none());
        assert!(ui.node("sharing-busy").is_none());
        assert_eq!(
            ui.node("sharing-notice").unwrap().control.name(),
            RELAY_UNAVAILABLE
        );
        let identity = remote.join("identity.json");
        assert!(identity.exists());
        let owner = MobileIdentity::load_or_create(&identity).unwrap().owner();
        assert_ne!(owner, local_id);
        let devices =
            MobileAuthority::open(remote.join("devices.json"), MobileLaunch::persistent(owner))
                .await
                .unwrap();
        assert!(devices.devices().unwrap().is_empty());
        devices.release().await;
    }
    assert!(ui.input("sharing-switch", Input::Activate));
    assert!(ui.input("sharing-switch-confirm", Input::Activate));
    assert!(ui.node("sharing-notice").is_none());
    assert!(ui.input("sharing-start", Input::Activate));
    wait(&mut ui, |s| s.node("sharing-devices").is_some()).await;
    let peel::Control::List { rows, .. } = &ui.node("sharing-devices").unwrap().control else {
        panic!("missing local pairing")
    };
    assert_eq!(rows.items().len(), 1);
    assert_eq!(rows.items()[0].label.as_ref(), "Local phone");
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(&mut ui, |s| s.node("sharing-busy").is_none()).await;
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(
        matches!(&ui.node("draft").unwrap().control,peel::Control::Editor{value,..} if value=="Unsent 🍊")
    );
}
