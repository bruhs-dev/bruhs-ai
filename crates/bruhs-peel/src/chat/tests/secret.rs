use super::*;
use bruhs_models::vault::SavedSource;
use bruhs_models::{
    connections::{ConnectionState, ServiceConnection, ServiceProvider},
    secrets::{SecretDecision, SecretOperation, SecretRequest},
};
use peel::SecretText;
use std::sync::{Arc, Mutex};

const CANARY: &str = "PRIVATE_PEEL_SECRET_CANARY";

#[derive(Default)]
struct Host {
    decisions: Vec<String>,
    reply: Option<SecretOutcome>,
    waker: Option<Waker>,
}

type Shared = Arc<Mutex<Host>>;

fn decided(decision: SecretDecision) -> String {
    match decision {
        SecretDecision::Provide { value, save } => format!("provide {value} {save}"),
        SecretDecision::UseSaved => "saved".into(),
        SecretDecision::UseConnection { id } => format!("connection {id}"),
        SecretDecision::ForgetSaved => "forget".into(),
        SecretDecision::Decline => "decline".into(),
    }
}

fn request(id: &str) -> SecretRequest {
    SecretRequest {
        id: id.into(),
        thread_id: bruhs_models::ids::ThreadId::try_from("00000000-0000-4000-8000-000000000001")
            .unwrap(),
        operation: SecretOperation {
            name: "Deploy token".into(),
            reason: "Publish the site".into(),
            env_var: "DEPLOY_TOKEN".into(),
            command: vec!["deploy".into(), "--prod".into()],
        },
        cwd: "/tmp/site".into(),
        saved_available: false,
        storage_unavailable: false,
        connection: None,
        saved_source: None,
    }
}

fn secret(request: SecretRequest, host: &Shared) -> Event {
    let host = host.clone();
    Event::Secret(Secret::new(request, move |decision| {
        host.lock().unwrap().decisions.push(decided(decision));
        let host = host.clone();
        std::future::poll_fn(move |cx| {
            let mut host = host.lock().unwrap();
            match host.reply.take() {
                Some(outcome) => Poll::Ready(outcome),
                None => {
                    host.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        })
    }))
}

fn answer(ui: &mut Session<impl App>, host: &Shared, outcome: SecretOutcome) {
    let waker = {
        let mut host = host.lock().unwrap();
        host.reply = Some(outcome);
        host.waker.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
    ui.poll_local(|| {});
}

fn deliver(ui: &mut Session<impl App>, log: &Log, event: Event) {
    log.borrow()[0].borrow_mut().send(event);
    ui.poll_local(|| {});
}

fn press(ui: &mut Session<impl App>, key: &str) {
    assert!(ui.input(key, Input::Activate), "{key}");
    ui.poll_local(|| {});
}

fn name(ui: &Session<impl App>, key: &str) -> Option<String> {
    Some(ui.node(key)?.control.name().to_owned())
}

fn enabled(ui: &Session<impl App>, key: &str) -> bool {
    matches!(
        ui.node(key).map(|node| &node.control),
        Some(Control::Button { enabled: true, .. })
    )
}

fn decisions(host: &Shared) -> Vec<String> {
    host.lock().unwrap().decisions.clone()
}

fn opened(request: SecretRequest) -> (Session<Sidebar>, Log, Shared) {
    let host = Shared::default();
    let (model, log) = test_model(None);
    let mut ui = Session::new(model, 1280., 740.);
    send(&mut ui, "Deploy");
    deliver(&mut ui, &log, Event::Text("Checking".into()));
    deliver(&mut ui, &log, secret(request, &host));
    (ui, log, host)
}

fn shown(ui: &Session<impl App>) -> String {
    ui.nodes()
        .iter()
        .map(|node| match &node.control {
            Control::Field { name, value, .. } | Control::Editor { name, value, .. } => {
                format!("{name} {value}")
            }
            Control::Document { text, .. } => text.text(),
            control => control.name().to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn credential_card_waits_for_input_without_stopping_the_turn() {
    let (mut ui, log, host) = opened(SecretRequest {
        storage_unavailable: true,
        ..request("one")
    });
    assert_eq!(
        name(&ui, "secret-title").as_deref(),
        Some("Credential needed: Deploy token")
    );
    assert_eq!(
        name(&ui, "secret-reason").as_deref(),
        Some("Publish the site")
    );
    assert_eq!(
        name(&ui, "secret-operation").as_deref(),
        Some("Command: [\"deploy\",\"--prod\"]\nFolder: /tmp/site\nVariable: DEPLOY_TOKEN")
    );
    assert!(name(&ui, "secret-storage")
        .unwrap()
        .starts_with("Saved credentials could not be checked."));
    let field = ui.node("secret-value").unwrap();
    assert!(field.control.is_secure());
    assert_eq!(field.control.accessibility_label(), Some("Credential"));
    let peel::Control::Field {
        style: Some(style), ..
    } = &field.control
    else {
        panic!("expected a styled field")
    };
    assert_eq!(
        style.text_padding.map(|(x, _)| f32::from(x)),
        Some(bruhs_ui::tokens::FIELD_PADDING_X_PX),
        "the credential does not start where the desktop's does"
    );
    for key in ["secret-once", "secret-save", "secret-decline"] {
        assert!(enabled(&ui, key), "{key}");
    }
    assert!(ui.node("secret-saved").is_none() && ui.node("secret-forget").is_none());
    assert_eq!(
        name(&ui, "secret-footer").as_deref(),
        Some(bruhs_models::secrets::SECRET_FORM_FOOTER)
    );
    assert_eq!(
        name(&ui, "working-status").as_deref(),
        Some("Waiting for your approval")
    );
    assert!(ui.node("notice").is_none());
    ui.resize(390., 800.);
    assert!(ui.node("working-status").is_none());
    assert_eq!(name(&ui, "notice").as_deref(), Some("Needs input"));
    ui.resize(1280., 740.);
    assert_eq!(name(&ui, "send").as_deref(), Some("Interrupt"));
    assert!(!log.borrow()[0].borrow().dropped);
    assert!(decisions(&host).is_empty());
    assert!(!reply(&ui).text().contains("not supported"));
}

#[test]
fn use_once_hands_the_value_over_once_and_clears_the_field() {
    let (mut ui, log, host) = opened(request("one"));
    press(&mut ui, "secret-once");
    assert_eq!(
        name(&ui, "secret-error").as_deref(),
        Some("Enter a credential to continue. Enter the credential again or decline.")
    );
    assert!(decisions(&host).is_empty());
    ui.take_announcements();
    assert!(ui.input("secret-value", Input::Secret(SecretText::from(CANARY))));
    assert!(!shown(&ui).contains(CANARY));
    let before = ui.node("secret-value").unwrap().control.secure_clear();
    press(&mut ui, "secret-once");
    assert_eq!(decisions(&host), [format!("provide {CANARY} false")]);
    assert_ne!(
        ui.node("secret-value").unwrap().control.secure_clear(),
        before
    );
    assert!(ui.node("secret-error").is_none());
    assert_eq!(
        name(&ui, "secret-footer").as_deref(),
        Some("Submitting privately…")
    );
    assert!(!enabled(&ui, "secret-once") && !enabled(&ui, "secret-decline"));
    assert!(!ui.input("secret-save", Input::Activate));
    assert_eq!(decisions(&host).len(), 1);
    answer(&mut ui, &host, SecretOutcome::Resolved);
    assert!(ui.node("secret-title").is_none());
    assert!(ui.node("secret-value").is_none());
    assert!(name(&ui, "working-status").unwrap().starts_with("Working"));
    assert!(!log.borrow()[0].borrow().dropped);
    assert!(!shown(&ui).contains(CANARY));
}

#[test]
fn return_in_the_field_uses_it_once_and_save_asks_to_keep_it() {
    let (mut ui, _log, host) = opened(request("one"));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from("first"))));
    assert!(ui.input("secret-value", Input::Activate));
    ui.poll_local(|| {});
    assert_eq!(decisions(&host), ["provide first false"]);
    answer(
        &mut ui,
        &host,
        SecretOutcome::Failed("Keychain locked.".into()),
    );
    assert_eq!(
        name(&ui, "secret-error").as_deref(),
        Some("Keychain locked. Enter the credential again or decline.")
    );
    assert!(ui
        .take_announcements()
        .contains(&"Keychain locked. Enter the credential again or decline.".to_owned()));
    assert!(enabled(&ui, "secret-save"));
    press(&mut ui, "secret-save");
    assert_eq!(decisions(&host).len(), 1);
    assert!(ui.input("secret-value", Input::Secret(SecretText::from("second"))));
    press(&mut ui, "secret-save");
    assert_eq!(decisions(&host)[1], "provide second true");
}

#[test]
fn saved_values_offer_use_and_forget_until_forgotten() {
    let (mut ui, _log, host) = opened(SecretRequest {
        saved_available: true,
        saved_source: Some(SavedSource::Project),
        ..request("one")
    });
    assert_eq!(
        name(&ui, "secret-source").as_deref(),
        Some("Saved for this project")
    );
    press(&mut ui, "secret-forget");
    assert_eq!(decisions(&host), ["forget"]);
    answer(&mut ui, &host, SecretOutcome::Forgotten);
    assert!(ui.node("secret-saved").is_none());
    assert!(ui.node("secret-forget").is_none());
    assert!(ui.node("secret-source").is_none());
    assert!(enabled(&ui, "secret-once"));
    press(&mut ui, "secret-decline");
    assert_eq!(decisions(&host), ["forget", "decline"]);
    answer(&mut ui, &host, SecretOutcome::Resolved);
    assert!(ui.node("secret-title").is_none());
}

#[test]
fn shared_saved_values_are_used_but_not_forgotten_here() {
    let (mut ui, _log, host) = opened(SecretRequest {
        saved_available: true,
        saved_source: Some(SavedSource::OnePassword),
        ..request("one")
    });
    assert_eq!(
        name(&ui, "secret-source").as_deref(),
        Some("From 1Password")
    );
    assert!(ui.node("secret-forget").is_none());
    press(&mut ui, "secret-saved");
    assert_eq!(decisions(&host), ["saved"]);
}

#[test]
fn the_card_leaves_when_answered_elsewhere_or_the_turn_ends() {
    let (mut ui, log, host) = opened(request("one"));
    deliver(&mut ui, &log, Event::SecretResolved("other".into()));
    assert!(ui.node("secret-title").is_some());
    deliver(&mut ui, &log, Event::SecretResolved("one".into()));
    assert!(ui.node("secret-title").is_none());
    assert!(name(&ui, "working-status").unwrap().starts_with("Working"));

    deliver(&mut ui, &log, secret(request("two"), &host));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from(CANARY))));
    deliver(&mut ui, &log, Event::Done);
    assert!(ui.node("secret-title").is_none());
    assert!(ui.node("working-status").is_none());
    assert!(decisions(&host).is_empty());

    send(&mut ui, "Again");
    log.borrow()[1]
        .borrow_mut()
        .send(secret(request("three"), &host));
    ui.poll_local(|| {});
    assert!(ui.node("secret-title").is_some());
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    assert!(ui.node("secret-title").is_none());
    assert!(decisions(&host).is_empty());
}

#[test]
fn a_refreshed_request_keeps_the_card_and_a_new_one_replaces_it() {
    let (mut ui, log, host) = opened(request("one"));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from("typed"))));
    deliver(
        &mut ui,
        &log,
        secret(
            SecretRequest {
                saved_available: true,
                ..request("one")
            },
            &host,
        ),
    );
    assert!(ui.node("secret-saved").is_some());
    press(&mut ui, "secret-once");
    assert_eq!(decisions(&host), ["provide typed false"]);
    answer(&mut ui, &host, SecretOutcome::Failed("Try again.".into()));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from("lost"))));
    deliver(&mut ui, &log, secret(request("two"), &host));
    assert!(ui.node("secret-error").is_none());
    press(&mut ui, "secret-once");
    assert_eq!(decisions(&host).len(), 1);
    assert!(name(&ui, "secret-error")
        .unwrap()
        .starts_with("Enter a credential to continue."));
}

#[test]
fn leaving_the_thread_drops_the_typed_credential() {
    let (mut ui, _log, host) = opened(request("one"));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from(CANARY))));
    let before = ui.node("secret-value").unwrap().control.secure_clear();
    let first = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("new", Input::Activate));
    assert!(ui.node("secret-value").is_none());
    ui.dispatch(Action::Open(first));
    assert!(ui.node("secret-title").is_some());
    assert_ne!(
        ui.node("secret-value").unwrap().control.secure_clear(),
        before
    );
    press(&mut ui, "secret-once");
    assert!(decisions(&host).is_empty());
    assert!(name(&ui, "secret-error").is_some());
}

#[test]
fn switching_between_two_open_cards_empties_the_shared_field() {
    let (mut ui, log, host) = opened(request("one"));
    let first = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("new", Input::Activate));
    send(&mut ui, "Deploy again");
    log.borrow()[1]
        .borrow_mut()
        .send(secret(request("two"), &host));
    ui.poll_local(|| {});
    let second = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("secret-value", Input::Secret(SecretText::from(CANARY))));
    let before = ui.node("secret-value").unwrap().control.secure_clear();
    ui.dispatch(Action::Open(first));
    let after = ui.node("secret-value").unwrap().control.secure_clear();
    assert_ne!(after, before);
    ui.dispatch(Action::Open(second));
    let back = ui.node("secret-value").unwrap().control.secure_clear();
    assert_ne!(back, before);
    assert_ne!(back, after);
    press(&mut ui, "secret-once");
    assert!(decisions(&host).is_empty());
}

#[test]
fn typing_while_a_decision_is_delivered_is_dropped() {
    let (mut ui, _log, host) = opened(request("one"));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from("first"))));
    press(&mut ui, "secret-once");
    let before = ui.node("secret-value").unwrap().control.secure_clear();
    ui.dispatch(Action::Secret(crate::chat::SecretCommand::Reveal));
    assert!(!ui.node("secret-value").unwrap().control.secure_shown());
    assert!(!ui.input("secret-value", Input::Secret(SecretText::from(CANARY))));
    assert_eq!(
        ui.node("secret-value").unwrap().control.secure_clear(),
        before
    );
    ui.dispatch(Action::Secret(crate::chat::SecretCommand::Value(
        SecretText::from(CANARY),
    )));
    assert_ne!(
        ui.node("secret-value").unwrap().control.secure_clear(),
        before
    );
    answer(&mut ui, &host, SecretOutcome::Failed("Try again.".into()));
    press(&mut ui, "secret-once");
    assert_eq!(decisions(&host), ["provide first false"]);
    assert!(name(&ui, "secret-error")
        .unwrap()
        .starts_with("Enter a credential to continue."));
}

#[test]
fn a_pending_approval_outranks_the_credential_in_the_notice() {
    let (mut ui, log, _host) = opened(request("one"));
    deliver(
        &mut ui,
        &log,
        Event::Permission(Permission::new(
            "read".into(),
            "Read",
            &serde_json::json!({"file_path": "a.txt"}),
            |_| std::future::ready(true),
        )),
    );
    assert!(ui.node("notice").is_none());
    assert_eq!(
        name(&ui, "working-status").as_deref(),
        Some("Waiting for your approval")
    );
    ui.resize(390., 800.);
    assert!(ui.node("working-status").is_none());
    assert_eq!(name(&ui, "notice").as_deref(), Some("Needs approval"));
}

#[test]
fn account_card_approves_only_a_connected_account() {
    let connection = |state| ServiceConnection {
        id: Some("conn-1".into()),
        provider: ServiceProvider::Github,
        configured: true,
        account: Some("octocat".into()),
        scopes: vec!["repo".into()],
        state,
        mailbox_id: None,
    };
    let (mut ui, _log, host) = opened(SecretRequest {
        connection: Some(Box::new(connection(ConnectionState::Connected))),
        ..request("one")
    });
    assert_eq!(
        name(&ui, "secret-title").as_deref(),
        Some("Account access needed")
    );
    assert_eq!(name(&ui, "secret-provider").as_deref(), Some("GitHub"));
    assert_eq!(name(&ui, "secret-account").as_deref(), Some("octocat"));
    assert_eq!(
        name(&ui, "secret-account-status").as_deref(),
        Some("Connected")
    );
    assert_eq!(
        name(&ui, "secret-scopes").as_deref(),
        Some("Permissions: repo")
    );
    assert!(ui.node("secret-value").is_none());
    assert_eq!(
        name(&ui, "secret-card").as_deref(),
        Some("Service connection request")
    );
    press(&mut ui, "secret-connection");
    assert_eq!(decisions(&host), ["connection conn-1"]);
    answer(
        &mut ui,
        &host,
        SecretOutcome::Failed("The account connection changed.".into()),
    );
    assert_eq!(
        name(&ui, "secret-error").as_deref(),
        Some("The account connection changed.")
    );
    assert!(
        ui.node("secret-alert")
            .unwrap()
            .control
            .group()
            .unwrap()
            .alert
    );

    let (ui, _log, _host) = opened(SecretRequest {
        connection: Some(Box::new(connection(ConnectionState::NeedsSignIn))),
        ..request("two")
    });
    assert_eq!(
        name(&ui, "secret-account-status").as_deref(),
        Some("Needs login")
    );
    assert!(ui.node("secret-connection").is_none());
    assert!(enabled(&ui, "secret-decline"));
}

#[test]
fn phones_see_only_that_the_laptop_needs_input() {
    use bruhs_models::mobile::{MobileRead, MobileReadReply, MobileScopes, MobileThreadState};
    let log = Log::default();
    let calls = log.clone();
    let model = build(
        "Repo".into(),
        Some(std::env::temp_dir().to_string_lossy().into_owned()),
        "codex/test".into(),
        Box::new(move |request| {
            let producer = Rc::new(RefCell::new(Producer {
                request,
                events: VecDeque::new(),
                waker: None,
                dropped: false,
            }));
            calls.borrow_mut().push(producer.clone());
            Box::new(Stream(producer))
        }),
    );
    let mut ui = Session::new(model, 1280., 740.);
    let host = Shared::default();
    send(&mut ui, "Deploy");
    deliver(&mut ui, &log, secret(request("one"), &host));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from(CANARY))));
    let read = MobileRead::Thread {
        thread_id: ui.model().current.clone(),
        before: None,
    };
    let Some(MobileReadReply::Thread(page)) = ui
        .model()
        .phone_read_scoped(&read, &MobileScopes::default())
    else {
        panic!("phone transcript")
    };
    assert_eq!(page.thread.state, MobileThreadState::LaptopAction);
    assert!(page.laptop_action_required);
    assert!(page.permission.is_none() && page.question.is_none());
    let sent = serde_json::to_string(&page).unwrap();
    assert!(!sent.contains(CANARY) && !sent.contains("DEPLOY_TOKEN"));
}

#[test]
fn a_tall_credential_card_scrolls_inside_sixty_percent_of_the_window() {
    let tall = |height: f64, request: SecretRequest| {
        let host = Shared::default();
        let (model, log) = test_model(None);
        let mut ui = Session::with_scroll_areas(model, 1280., height);
        send(&mut ui, "Deploy");
        deliver(&mut ui, &log, secret(request, &host));
        ui
    };
    let ui = tall(400., request("short"));
    let area = ui
        .scroll_areas()
        .iter()
        .find(|area| area.key == "secret-scroll")
        .expect("the card scrolls");
    assert!(area.label.is_empty(), "the group names the card");
    let card = ui.node("secret-card").expect("the card's group");
    assert_eq!(card.control.name(), "Private credential request");
    assert_eq!(card.scroll, None);
    let value = ui.node("secret-value").unwrap();
    assert_eq!(
        (value.scroll, value.group),
        (Some("secret-scroll"), Some("secret-card"))
    );
    assert!(area.viewport.height <= 240.5, "{area:?}");
    assert!(area.content_height > area.viewport.height, "{area:?}");
    assert!(ui.node("secret-value").is_some());
    assert!(ui.node("secret-decline").is_some());
    let ui = tall(1200., request("roomy"));
    assert!(ui.scroll_areas().iter().all(|a| a.key != "secret-scroll"));
    assert!(ui.node("secret-value").is_some());
}

#[test]
fn compact_secret_prompts_keep_long_reviews_and_actions_reachable() {
    let mut credential = request("credential");
    credential.operation.reason = "Review the deployment. ".repeat(10_000);
    credential.operation.command.push("x".repeat(200_000));
    credential.saved_available = true;
    credential.saved_source = Some(SavedSource::Project);
    let mut service = request("service");
    service.operation.command.push("x".repeat(1_000));
    service.connection = Some(Box::new(ServiceConnection {
        id: Some("conn-1".into()),
        provider: ServiceProvider::Github,
        configured: true,
        account: Some("deployment-team-".repeat(100)),
        scopes: vec!["repository:read".into(); 15_000],
        state: ConnectionState::Connected,
        mailbox_id: None,
    }));

    for request in [credential, service] {
        let (detail, expected) = match request.connection.as_deref() {
            Some(account) => ("secret-scopes", account.scopes.join(", ")),
            None => ("secret-reason", request.operation.reason.clone()),
        };
        let account = request.connection.is_some();
        let argument = request.operation.command.last().unwrap().clone();
        let host = Shared::default();
        let (model, log) = test_model(None);
        let mut ui = Session::with_scroll_areas(model, 380., 480.);
        send(&mut ui, "Deploy");
        deliver(&mut ui, &log, secret(request, &host));
        let area = *ui
            .scroll_areas()
            .iter()
            .find(|area| area.key == "secret-scroll")
            .expect("the prompt scrolls");
        assert!(area.viewport.height > 0. && area.viewport.height <= 288.);
        assert!(area.content_height > area.viewport.height);
        assert!(area.viewport.y + area.viewport.height <= ui.node("draft").unwrap().bounds.y);
        let detail = ui.node(detail).unwrap();
        let Control::Document { text, .. } = &detail.control else {
            panic!("oversized review text should scroll without clipping");
        };
        assert!(text.text().contains(&expected));
        assert!(detail.bounds.height <= 160.);
        let operation = ui.node("secret-operation").unwrap();
        let review = shown(&ui);
        assert!(review.contains(&argument));
        let actions: &[&str] = if account {
            assert!(review.contains(&"deployment-team-".repeat(100)));
            assert!(
                operation.bounds.height > 160.,
                "service command scrolls with the account"
            );
            assert!(ui.node("secret-value").is_none());
            &["secret-connection", "secret-decline"]
        } else {
            assert_eq!(operation.bounds.height, 160.);
            let field = ui.node("secret-value").unwrap();
            assert!(field.control.is_secure());
            assert_eq!(field.bounds.height, 30.);
            &[
                "secret-once",
                "secret-save",
                "secret-saved",
                "secret-forget",
                "secret-decline",
            ]
        };
        for key in actions {
            let button = ui.node(key).unwrap();
            assert_eq!(button.scroll, Some(area.key));
            assert_eq!(button.group, Some("secret-card"));
            let bounds = button.bounds;
            assert_eq!(bounds.height, 32., "{key}");
            assert!(
                bounds.x >= 0. && bounds.x + bounds.width <= area.viewport.width,
                "{key}"
            );
            assert!(bounds.y + bounds.height <= area.content_height, "{key}");
        }
        ui.set_scroll_offset(area.key, area.content_height - area.viewport.height);
        assert!(decisions(&host).is_empty());
        if account {
            press(&mut ui, "secret-connection");
            assert_eq!(decisions(&host), ["connection conn-1"]);
        } else {
            assert!(ui.input("secret-value", Input::Secret(SecretText::from(CANARY))));
            assert!(!shown(&ui).contains(CANARY));
            assert!(ui.input("secret-value", Input::Activate));
            ui.poll_local(|| {});
            assert_eq!(decisions(&host), [format!("provide {CANARY} false")]);
        }
    }
}

#[test]
fn the_card_is_one_named_group_and_its_error_an_alert() {
    let (mut ui, _log, _host) = opened(request("one"));
    let card = ui.node("secret-card").expect("the card's group");
    assert_eq!(card.control.role(), peel::Role::Group);
    assert_eq!(card.control.name(), "Private credential request");
    assert!(!card.control.group().unwrap().alert);
    for key in [
        "secret-title",
        "secret-value",
        "secret-reveal",
        "secret-once",
    ] {
        assert_eq!(ui.node(key).unwrap().group, Some("secret-card"), "{key}");
    }
    assert!(ui.node("secret-alert").is_none());
    press(&mut ui, "secret-once");
    let alert = ui.node("secret-alert").expect("the error is an alert");
    assert!(alert.control.group().unwrap().alert);
    assert_eq!(
        alert.control.name(),
        "Enter a credential to continue. Enter the credential again or decline."
    );
    assert_eq!(alert.group, Some("secret-card"));
    assert_eq!(ui.node("secret-error").unwrap().group, Some("secret-alert"));
}

#[test]
fn the_eye_shows_the_typed_credential_and_masks_it_again_on_a_decision() {
    let (mut ui, _log, host) = opened(request("one"));
    let reveal = |ui: &Session<Sidebar>| {
        let node = ui.node("secret-reveal").expect("the eye button");
        (
            node.control.name().to_owned(),
            node.control.accessibility_label().map(str::to_owned),
            ui.node("secret-value").unwrap().control.secure_shown(),
        )
    };
    assert_eq!(reveal(&ui), ("Show".into(), Some("Show".into()), false));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from(CANARY))));
    let clear = ui.node("secret-value").unwrap().control.secure_clear();
    press(&mut ui, "secret-reveal");
    assert_eq!(reveal(&ui), ("Hide".into(), Some("Hide".into()), true));
    let field = ui.node("secret-value").unwrap();
    assert!(field.control.is_secure());
    assert_eq!(field.control.secure_clear(), clear, "the typed value stays");
    assert!(!shown(&ui).contains(CANARY));
    press(&mut ui, "secret-reveal");
    assert!(!reveal(&ui).2);
    press(&mut ui, "secret-reveal");
    press(&mut ui, "secret-once");
    assert_eq!(decisions(&host), [format!("provide {CANARY} false")]);
    assert!(!reveal(&ui).2, "GPUI masks the field after a decision");
}

#[test]
fn submitting_a_credential_blocks_editor_events_until_delivery_finishes() {
    let (mut ui, _, host) = opened(request("one"));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from("first"))));
    press(&mut ui, "secret-once");
    assert!(
        !ui.input("secret-value", Input::Secret(SecretText::from(CANARY))),
        "a submitting credential still accepts typing"
    );
    assert!(!ui.input("secret-value", Input::Activate));
    assert!(!ui.input("secret-reveal", Input::Activate));
    answer(&mut ui, &host, SecretOutcome::Failed("Try again.".into()));
    assert!(ui.input("secret-value", Input::Secret(SecretText::from("second"))));
    press(&mut ui, "secret-once");
    assert_eq!(
        decisions(&host),
        ["provide first false", "provide second false"]
    );
}
