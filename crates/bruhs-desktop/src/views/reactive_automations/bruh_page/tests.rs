use super::super::setup::{with_agent_fields, AgentFields};
use super::{BruhTab, Editor, Layout, ReactiveAutomations, RunsPage};
use crate::theme;
use bruhs_models::agent::AgentProvider;
use bruhs_models::crew::{
    computer_unavailable, AccessLevel, BruhAccess, BruhColor, BruhLook, BruhState, BruhStatus,
    ServiceNotice, APPS_PROTOCOL, CREW_PROTOCOL, VAULT_PROTOCOL,
};
use bruhs_models::reactive::{
    OutboxItem, ReactiveAgent, ReactiveChange, ReactiveCommand, ReactiveRun, ReactiveSnapshot,
    RunStatus, HISTORY_LIMIT,
};
use gpui::{AppContext as _, Entity, VisualTestContext};
use std::{cell::RefCell, rc::Rc};

fn agent() -> ReactiveAgent {
    ReactiveAgent {
        id: "a".into(),
        name: "Ada".into(),
        instructions: "\n  Watch bills.\nPay nothing.".into(),
        memory: String::new(),
        model: "claude-sonnet-4-6".into(),
        project_path: "/tmp/bruhs/a/work".into(),
        enabled: false,
    }
}

fn state(status: BruhStatus) -> BruhState {
    BruhState {
        agent_id: "a".into(),
        name: "Ada".into(),
        look: BruhLook::default(),
        access: BruhAccess::default(),
        effort: None,
        status,
        next_wake_ms: None,
        unread: 0,
        computer: false,
        vault: Vec::new(),
        apps: Vec::new(),
        mail: Vec::new(),
    }
}

fn ask(id: &str, approval: bool) -> OutboxItem {
    let mut item = serde_json::json!({
        "id": id, "agent_id": "a", "run_id": "r", "kind": "ask",
        "title": "Which account?", "message": "Pick one.", "created_at": 1,
    });
    if approval {
        item["approval"] = serde_json::json!({
            "tool": "SandboxNetworkAccess", "summary": "Reach example.com",
            "fingerprint": "f", "state": "waiting",
        });
    }
    serde_json::from_value(item).unwrap()
}

fn run(id: &str, status: &str) -> ReactiveRun {
    serde_json::from_value(serde_json::json!({
        "id": id, "agent_id": "a", "source_id": null, "subscription_id": null,
        "event_id": null, "status": status, "prompt": id, "thread_id": "t",
        "session_id": null, "created_at": 1, "updated_at": 1,
        "not_before": 1, "result": null, "error": null,
    }))
    .unwrap()
}

fn snapshot(status: BruhStatus, outbox: Vec<OutboxItem>) -> ReactiveSnapshot {
    ReactiveSnapshot {
        agents: vec![agent()],
        bruhs: vec![state(status)],
        outbox,
        protocol: CREW_PROTOCOL,
        ..ReactiveSnapshot::default()
    }
}

/// A standalone panel window on `agent`'s page (F13).
fn open(
    cx: &mut gpui::TestAppContext,
    snapshot: Option<ReactiveSnapshot>,
    tab: BruhTab,
) -> (Entity<ReactiveAutomations>, &mut VisualTestContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let holder = Rc::new(RefCell::new(None));
    let capture = holder.clone();
    let (_, cx) = cx.add_window_view(|window, cx| {
        let panel = cx.new(ReactiveAutomations::new);
        *capture.borrow_mut() = Some(panel.clone());
        bruhs_ui::Root::new(panel, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(2400.0)));
    let panel = holder.borrow().clone().unwrap();
    panel.update(cx, |panel, cx| {
        panel.loaded = true;
        if let Some(snapshot) = snapshot {
            panel.set_snapshot(snapshot, cx);
        }
        panel.open_bruh_for_test("a", tab, cx);
    });
    cx.run_until_parked();
    (panel, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    cx.run_until_parked();
}

fn sent(panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext) -> Vec<ReactiveCommand> {
    panel.update(cx, |panel, _| panel.sent_for_test().to_vec())
}

fn computer_snapshot(level: AccessLevel, protocol: u32, on: bool) -> ReactiveSnapshot {
    let mut snapshot = snapshot(BruhStatus::Asleep, Vec::new());
    snapshot.bruhs[0].access = BruhAccess {
        level,
        ..BruhAccess::default()
    };
    snapshot.bruhs[0].computer = on;
    snapshot.protocol = protocol;
    snapshot
}

/// The switch as drawn, and why it is off.
fn computer_switch(
    panel: &Entity<ReactiveAutomations>,
    cx: &mut VisualTestContext,
) -> (bool, Option<&'static str>) {
    panel.update(cx, |panel, cx| {
        let protocol = panel.crew.protocol;
        let unsupported = panel.computer_unsupported();
        let form = panel.bruh_settings_mut().unwrap();
        (
            form.computer,
            form.computer_block(protocol, unsupported, cx).0,
        )
    })
}

#[gpui::test]
fn the_computer_switch_follows_access_model_and_service(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(computer_snapshot(AccessLevel::Full, CREW_PROTOCOL, false)),
        BruhTab::Settings,
    );
    assert!(cx.debug_bounds("desktop-bruh-computer-hint").is_some());
    assert!(cx.debug_bounds("desktop-bruh-computer-reason").is_none());
    assert_eq!(computer_switch(&panel, cx), (false, None));
    click(cx, "desktop-bruh-computer");
    assert_eq!(computer_switch(&panel, cx), (true, None), "it is enabled");
    click(cx, "desktop-bruh-save");
    assert_eq!(
        sent(&panel, cx).last(),
        Some(&ReactiveCommand::SetComputer {
            agent_id: "a".into(),
            on: true
        })
    );
    let saved = computer_snapshot(AccessLevel::Full, CREW_PROTOCOL, true);
    panel.update(cx, |panel, cx| panel.answer_last_for_test(saved, cx));
    cx.run_until_parked();
    let before = sent(&panel, cx).len();

    // Read only can't have a Computer.
    panel.update(cx, |panel, cx| {
        panel.set_snapshot(
            computer_snapshot(AccessLevel::ReadOnly, CREW_PROTOCOL, false),
            cx,
        );
        cx.notify();
    });
    cx.run_until_parked();
    let reason = computer_unavailable(AccessLevel::ReadOnly, AgentProvider::Claude);
    assert_eq!(reason, Some("Computer needs Ask first or Full access."));
    assert_eq!(computer_switch(&panel, cx), (false, reason));
    assert!(cx.debug_bounds("desktop-bruh-computer-reason").is_some());
    click(cx, "desktop-bruh-computer");
    click(cx, "desktop-bruh-save");
    assert_eq!(computer_switch(&panel, cx), (false, reason));
    assert_eq!(sent(&panel, cx).len(), before, "nothing is sent");

    // A protocol 2 service has no Computers: the switch shows the
    // stored value, off.
    panel.update(cx, |panel, cx| {
        panel.set_snapshot(computer_snapshot(AccessLevel::Full, 2, true), cx);
        cx.notify();
    });
    cx.run_until_parked();
    let old = Some(ServiceNotice::ServingOld.message());
    assert_eq!(computer_switch(&panel, cx), (true, old));
    click(cx, "desktop-bruh-computer");
    click(cx, "desktop-bruh-save");
    assert_eq!(computer_switch(&panel, cx), (true, old));
    assert_eq!(sent(&panel, cx).len(), before, "nothing is sent");
}

/// A system that runs no bruh browser, as the Computer tab's state read
/// said: the switch says so, and still turns off.
#[gpui::test]
fn an_unsupported_system_says_so_on_the_switch(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(computer_snapshot(AccessLevel::Full, CREW_PROTOCOL, true)),
        BruhTab::Settings,
    );
    assert_eq!(computer_switch(&panel, cx), (true, None));
    panel.update(cx, |panel, cx| panel.set_computer_unsupported(true, cx));
    cx.run_until_parked();
    assert_eq!(
        computer_switch(&panel, cx),
        (true, Some(bruhs_models::crew::COMPUTER_UNSUPPORTED))
    );
    assert!(cx.debug_bounds("desktop-bruh-computer-reason").is_some());
    click(cx, "desktop-bruh-computer");
    assert!(!computer_switch(&panel, cx).0, "it still switches off");
}

/// Turning the switch on and then picking Read only puts it back to the
/// stored value, so Save sends only the level.
#[gpui::test]
fn a_blocked_switch_goes_back_to_the_stored_value(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(computer_snapshot(AccessLevel::Full, CREW_PROTOCOL, false)),
        BruhTab::Settings,
    );
    click(cx, "desktop-bruh-computer");
    assert!(computer_switch(&panel, cx).0);
    click(cx, "desktop-bruh-access-read-only");
    let reason = computer_unavailable(AccessLevel::ReadOnly, AgentProvider::Claude);
    assert_eq!(computer_switch(&panel, cx), (false, reason));
    click(cx, "desktop-bruh-save");
    let sent = sent(&panel, cx);
    assert!(
        matches!(&sent[..], [ReactiveCommand::SetBruh { access, .. }] if access.level == AccessLevel::ReadOnly),
        "{sent:?}"
    );
}

/// Another app turned the Computer on while a face edit was unsaved:
/// Save keeps it on.
#[gpui::test]
fn a_computer_switch_left_alone_never_puts_back_an_older_value(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(computer_snapshot(AccessLevel::Full, CREW_PROTOCOL, false)),
        BruhTab::Settings,
    );
    click(cx, "desktop-bruh-face-swatch-Pandan");
    panel.update(cx, |panel, cx| {
        panel.set_snapshot(
            computer_snapshot(AccessLevel::Full, CREW_PROTOCOL, true),
            cx,
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(computer_switch(&panel, cx), (true, None), "it shows on");
    click(cx, "desktop-bruh-save");
    let sent = sent(&panel, cx);
    assert!(
        matches!(&sent[..], [ReactiveCommand::SetBruh { look, .. }] if look.face == BruhColor::Pandan),
        "{sent:?}"
    );
}

/// The owner turned the switch on, then another app did too: one click
/// turns it off, and Save sends that.
#[gpui::test]
fn one_click_turns_off_a_switch_another_app_also_turned_on(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(computer_snapshot(AccessLevel::Full, CREW_PROTOCOL, false)),
        BruhTab::Settings,
    );
    click(cx, "desktop-bruh-face-swatch-Pandan");
    click(cx, "desktop-bruh-computer");
    panel.update(cx, |panel, cx| {
        panel.set_snapshot(
            computer_snapshot(AccessLevel::Full, CREW_PROTOCOL, true),
            cx,
        );
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "desktop-bruh-computer");
    assert_eq!(computer_switch(&panel, cx), (false, None), "it stays off");
    click(cx, "desktop-bruh-save");
    assert_eq!(
        sent(&panel, cx).last(),
        Some(&ReactiveCommand::SetComputer {
            agent_id: "a".into(),
            on: false
        })
    );
}

fn vault_entry(
    id: &str,
    name: &str,
    scope: bruhs_models::vault::CredentialScope,
    kind: bruhs_models::vault::VaultKind,
) -> bruhs_models::vault::VaultEntry {
    bruhs_models::vault::VaultEntry {
        id: id.into(),
        name: name.into(),
        scope,
        kind,
        state: bruhs_models::secrets::SavedCredentialState::Saved,
        attention: None,
    }
}

/// Two shared entries, one of Ada's own and one of another bruh's.
fn vault_listing() -> bruhs_models::vault::VaultListing {
    use bruhs_models::vault::{CredentialScope, LoginFields, LoginMeta, VaultKind};
    let login = VaultKind::Login(LoginMeta {
        url: "https://github.com/login".into(),
        fields: LoginFields::Saved {
            username: "me".into(),
            totp: false,
        },
    });
    let own = |agent_id: &str| CredentialScope::Bruh {
        agent_id: agent_id.into(),
    };
    bruhs_models::vault::VaultListing {
        entries: vec![
            vault_entry("v1-g", "GitHub", CredentialScope::Global, login),
            vault_entry("v1-k", "Deploy", CredentialScope::Global, VaultKind::Value),
            vault_entry("v1-s", "Shop", own("a"), VaultKind::Value),
            vault_entry("v1-o", "Other", own("b"), VaultKind::Value),
        ],
        ..bruhs_models::vault::VaultListing::default()
    }
}

fn vault_snapshot(level: AccessLevel, protocol: u32, grants: &[&str]) -> ReactiveSnapshot {
    let mut snapshot = computer_snapshot(level, protocol, false);
    snapshot.bruhs[0].vault = grants.iter().map(|id| (*id).to_string()).collect();
    snapshot
}

fn answer_vault(
    panel: &Entity<ReactiveAutomations>,
    cx: &mut VisualTestContext,
    result: Result<bruhs_models::vault::VaultListing, crate::server_client::ServerError>,
) {
    panel.update(cx, |panel, cx| panel.answer_bruh_vault_for_test(result, cx));
    cx.run_until_parked();
}

fn refused(code: reqwest::StatusCode) -> crate::server_client::ServerError {
    crate::server_client::ServerError::Status {
        request: "GET /api/vault".into(),
        code,
        body: String::new(),
    }
}

/// The picks as the form has them, and why the section is off.
fn vault_picks(
    panel: &Entity<ReactiveAutomations>,
    cx: &mut VisualTestContext,
) -> (Vec<String>, Option<&'static str>) {
    panel.update(cx, |panel, cx| {
        let service = panel.vault_reason();
        let form = panel.bruh_settings_mut().unwrap();
        (form.vault.clone(), form.vault_block(service, cx))
    })
}

fn set_vault_count(sent: &[ReactiveCommand]) -> usize {
    sent.iter()
        .filter(|command| matches!(command, ReactiveCommand::SetVault { .. }))
        .count()
}

#[gpui::test]
fn vault_grants_follow_the_store_and_save_once(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, &[])),
        BruhTab::Settings,
    );
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.bruh_vault_requests_for_test()),
        vec!["GET /api/vault".to_string()],
        "Settings asks for the listing once"
    );
    assert!(cx.debug_bounds("desktop-bruh-vault-loading").is_some());
    answer_vault(&panel, cx, Ok(vault_listing()));
    assert!(cx.debug_bounds("desktop-bruh-vault").is_some());
    assert!(cx.debug_bounds("desktop-bruh-vault-reason").is_none());
    // Its own entry is a line; shared ones are switches; another bruh's
    // entry is never offered.
    assert!(cx.debug_bounds("desktop-bruh-vault-own-v1-s").is_some());
    assert!(cx.debug_bounds("desktop-bruh-vault-grant-v1-s").is_none());
    assert!(cx.debug_bounds("desktop-bruh-vault-own-v1-o").is_none());
    assert!(cx.debug_bounds("desktop-bruh-vault-grant-v1-o").is_none());
    assert!(cx.debug_bounds("desktop-bruh-vault-none").is_none());
    // By name, one control row apart plus the 4px gap.
    let deploy = cx.debug_bounds("desktop-bruh-vault-grant-v1-k").unwrap();
    let github = cx.debug_bounds("desktop-bruh-vault-grant-v1-g").unwrap();
    assert_eq!(
        github.center().y - deploy.center().y,
        gpui::px(theme::CONTROL_PX + 4.0)
    );
    assert_eq!(vault_picks(&panel, cx), (Vec::new(), None));

    click(cx, "desktop-bruh-vault-grant-v1-g");
    assert_eq!(vault_picks(&panel, cx).0, vec!["v1-g".to_string()]);
    // A snapshot that changes another field leaves the picks alone.
    let mut other = vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, &[]);
    other.bruhs[0].access.send_as_me = true;
    panel.update(cx, |panel, cx| {
        panel.set_snapshot(other, cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(vault_picks(&panel, cx).0, vec!["v1-g".to_string()]);
    click(cx, "desktop-bruh-save");
    let sent_now = sent(&panel, cx);
    assert_eq!(
        sent_now.last(),
        Some(&ReactiveCommand::SetVault {
            agent_id: "a".into(),
            entries: vec!["v1-g".into()],
        }),
        "{sent_now:?}"
    );
    assert_eq!(set_vault_count(&sent_now), 1);

    // Stored; then another app replaces the grants while the form is
    // untouched: the picks follow.
    for grants in [&["v1-g"], &["v1-k"]] {
        panel.update(cx, |panel, cx| {
            panel.set_snapshot(vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, grants), cx);
            cx.notify();
        });
        cx.run_until_parked();
    }
    assert_eq!(vault_picks(&panel, cx).0, vec!["v1-k".to_string()]);
    // With only the face edited, replaced grants follow too, and Save
    // doesn't put the older ones back.
    click(cx, "desktop-bruh-face-swatch-Pandan");
    panel.update(cx, |panel, cx| {
        panel.set_snapshot(
            vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, &["v1-g", "v1-k"]),
            cx,
        );
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(
        vault_picks(&panel, cx).0,
        vec!["v1-g".to_string(), "v1-k".to_string()]
    );
    click(cx, "desktop-bruh-save");
    let sent_now = sent(&panel, cx);
    assert_eq!(set_vault_count(&sent_now), 1, "{sent_now:?}");
    assert!(
        matches!(sent_now.last(), Some(ReactiveCommand::SetBruh { look, .. }) if look.face == BruhColor::Pandan),
        "{sent_now:?}"
    );
}

#[gpui::test]
fn an_older_service_disables_the_vault_section(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(vault_snapshot(AccessLevel::Ask, 3, &[])),
        BruhTab::Settings,
    );
    // A listing from somewhere still draws its switches, all off.
    answer_vault(&panel, cx, Ok(vault_listing()));
    let reason = bruhs_models::crew::vault_reason(Some(3));
    assert!(reason.is_some());
    assert_eq!(vault_picks(&panel, cx), (Vec::new(), reason));
    assert!(cx.debug_bounds("desktop-bruh-vault-reason").is_some());
    click(cx, "desktop-bruh-vault-grant-v1-g");
    assert_eq!(vault_picks(&panel, cx).0, Vec::<String>::new());
    // A pick made before the section went off snaps back.
    panel.update(cx, |panel, cx| {
        panel.bruh_settings_mut().unwrap().vault = vec!["v1-g".into()];
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(vault_picks(&panel, cx).0, Vec::<String>::new());
    click(cx, "desktop-bruh-face-swatch-Pandan");
    panel.update(cx, |panel, _| {
        panel.bruh_settings_mut().unwrap().vault = vec!["v1-g".into()];
    });
    click(cx, "desktop-bruh-save");
    let sent_now = sent(&panel, cx);
    assert_eq!(set_vault_count(&sent_now), 0, "{sent_now:?}");
    assert!(
        matches!(&sent_now[..], [ReactiveCommand::SetBruh { .. }]),
        "{sent_now:?}"
    );
    // The older server has no listing; the reason already says why.
    answer_vault(&panel, cx, Err(refused(reqwest::StatusCode::NOT_FOUND)));
    assert!(cx.debug_bounds("desktop-bruh-vault-notice").is_none());
    assert!(cx.debug_bounds("desktop-bruh-vault-reason").is_some());
    assert!(cx.debug_bounds("desktop-bruh-vault-grant-v1-g").is_none());
}

#[gpui::test]
fn a_blocked_vault_section_snaps_back_to_the_stored_grants(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, &["v1-k"])),
        BruhTab::Settings,
    );
    answer_vault(&panel, cx, Ok(vault_listing()));
    click(cx, "desktop-bruh-vault-grant-v1-g");
    assert_eq!(
        vault_picks(&panel, cx).0,
        vec!["v1-g".to_string(), "v1-k".to_string()]
    );
    click(cx, "desktop-bruh-access-read-only");
    assert_eq!(
        vault_picks(&panel, cx),
        (
            vec!["v1-k".to_string()],
            Some(bruhs_models::crew::VAULT_NEEDS_ASK_OR_FULL)
        )
    );
    assert!(cx.debug_bounds("desktop-bruh-vault-reason").is_some());
    click(cx, "desktop-bruh-save");
    let sent_now = sent(&panel, cx);
    assert_eq!(set_vault_count(&sent_now), 0, "{sent_now:?}");
}

#[gpui::test]
fn the_vault_section_shows_why_it_has_no_list(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, &[])),
        BruhTab::Settings,
    );
    // Only the owner's own app may list the vault (ruling F26).
    answer_vault(&panel, cx, Err(refused(reqwest::StatusCode::FORBIDDEN)));
    assert!(cx.debug_bounds("desktop-bruh-vault-notice").is_some());
    assert!(cx.debug_bounds("desktop-bruh-vault-grant-v1-g").is_none());
    assert!(cx.debug_bounds("desktop-bruh-vault-refresh").is_none());
    // Any other failure offers Refresh, which asks again.
    answer_vault(
        &panel,
        cx,
        Err(refused(reqwest::StatusCode::INTERNAL_SERVER_ERROR)),
    );
    assert!(cx.debug_bounds("desktop-bruh-vault-notice").is_none());
    assert!(cx.debug_bounds("desktop-bruh-vault-error").is_some());
    click(cx, "desktop-bruh-vault-refresh");
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.bruh_vault_requests_for_test()),
        vec!["GET /api/vault".to_string(), "GET /api/vault".to_string()]
    );
    assert!(cx.debug_bounds("desktop-bruh-vault-loading").is_some());
    // No shared entries yet.
    answer_vault(&panel, cx, Ok(bruhs_models::vault::VaultListing::default()));
    assert!(cx.debug_bounds("desktop-bruh-vault-none").is_some());
    // Leaving Settings forgets the listing; coming back asks again.
    panel.update(cx, |panel, cx| panel.set_bruh_tab(BruhTab::Chat, cx));
    cx.run_until_parked();
    panel.update(cx, |panel, cx| panel.set_bruh_tab(BruhTab::Settings, cx));
    cx.run_until_parked();
    assert_eq!(
        panel
            .read_with(cx, |panel, _| panel.bruh_vault_requests_for_test())
            .len(),
        3
    );
}

fn apps_listing(protocol: u32) -> bruhs_models::apps::AppsListing {
    use bruhs_models::apps::{AppAccount, AppMailbox, AppsBruh};
    use bruhs_models::secrets::SavedCredentialState;
    use bruhs_models::vault::CredentialScope;
    let account = |id: &str, app: &str, name: &str, scope: CredentialScope| AppAccount {
        id: id.into(),
        app: app.into(),
        name: name.into(),
        account: "octo".into(),
        scope,
        state: SavedCredentialState::Saved,
        attention: None,
    };
    let own = |agent_id: &str| CredentialScope::Bruh {
        agent_id: agent_id.into(),
    };
    bruhs_models::apps::AppsListing {
        accounts: vec![
            account("v1-n", "figma", "Figma ws", CredentialScope::Global),
            AppAccount {
                state: SavedCredentialState::NeedsAttention,
                ..account("v1-l", "linear", "Ops", CredentialScope::Global)
            },
            account("v1-o", "github", "GitHub octo", own("a")),
            account("v1-t", "github", "Theirs", own("b")),
        ],
        mailboxes: vec![AppMailbox {
            mailbox_id: "mailbox-v1-gmail".into(),
            provider: bruhs_models::connections::ServiceProvider::Gmail,
            account: "me@x.test".into(),
        }],
        bruhs: vec![AppsBruh {
            agent_id: "a".into(),
            name: "Ada".into(),
            apps: vec!["v1-n".into()],
            mail: Vec::new(),
            unavailable: None,
            look: Default::default(),
        }],
        protocol,
    }
}

fn answer_apps(
    panel: &Entity<ReactiveAutomations>,
    cx: &mut VisualTestContext,
    result: Result<bruhs_models::apps::AppsListing, crate::server_client::ServerError>,
) {
    panel.update(cx, |panel, cx| panel.answer_bruh_apps_for_test(result, cx));
    cx.run_until_parked();
}

fn set_app_grants(sent: &[ReactiveCommand]) -> Vec<ReactiveCommand> {
    sent.iter()
        .filter(|command| matches!(command, ReactiveCommand::SetAppGrant { .. }))
        .cloned()
        .collect()
}

/// D22: own accounts draw as lines, shared ones and mailboxes as
/// switches; each flip sends one `SetAppGrant` at once and reads the
/// listing again. A Read only bruh says it can't use apps yet, and its
/// switches still send.
#[gpui::test]
fn app_grants_draw_own_lines_and_send_one_command_per_switch(cx: &mut gpui::TestAppContext) {
    use bruhs_models::crew::{AppGrant, APPS_NEED_ASK};
    let (panel, cx) = open(
        cx,
        Some(vault_snapshot(AccessLevel::ReadOnly, CREW_PROTOCOL, &[])),
        BruhTab::Settings,
    );
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.bruh_apps_requests_for_test()),
        vec!["GET /api/apps".to_string()]
    );
    assert!(cx.debug_bounds("desktop-bruh-apps-loading").is_some());
    answer_apps(&panel, cx, Ok(apps_listing(APPS_PROTOCOL)));
    assert!(cx.debug_bounds("desktop-bruh-apps").is_some());
    assert!(cx.debug_bounds("desktop-bruh-apps-off").is_none());
    assert!(cx.debug_bounds("desktop-bruh-apps-need-ask").is_some());
    assert_eq!(
        bruhs_models::crew::apps_unavailable(AccessLevel::ReadOnly, AgentProvider::Claude),
        Some(APPS_NEED_ASK)
    );
    // Its own account is a line; another bruh's never shows.
    assert!(cx.debug_bounds("desktop-bruh-app-own-0").is_some());
    assert!(cx.debug_bounds("desktop-bruh-app-own-1").is_none());
    assert!(cx.debug_bounds("desktop-bruh-app-grant-v1-o").is_none());
    assert!(cx.debug_bounds("desktop-bruh-app-grant-v1-t").is_none());
    assert!(cx.debug_bounds("desktop-bruh-apps-none").is_none());
    // An account that needs attention shows, with its state.
    assert!(cx.debug_bounds("desktop-bruh-app-grant-v1-l").is_some());
    // The section sits under Vault.
    let vault = cx.debug_bounds("desktop-bruh-vault").unwrap();
    let apps = cx.debug_bounds("desktop-bruh-apps").unwrap();
    assert!(apps.top() >= vault.bottom());
    click(cx, "desktop-bruh-app-grant-v1-n");
    let mailbox = AppGrant::Mailbox {
        mailbox_id: "mailbox-v1-gmail".into(),
    };
    assert_eq!(
        set_app_grants(&sent(&panel, cx)),
        vec![ReactiveCommand::SetAppGrant {
            agent_id: "a".into(),
            grant: AppGrant::Token {
                entry_id: "v1-n".into(),
            },
            granted: false,
        }]
    );
    assert!(cx.debug_bounds("desktop-bruh-apps-wait").is_some());
    // Nothing else goes while it waits.
    click(cx, "desktop-bruh-app-grant-mailbox-v1-gmail");
    assert_eq!(set_app_grants(&sent(&panel, cx)).len(), 1);
    let mut after = apps_listing(APPS_PROTOCOL);
    after.bruhs[0].apps.clear();
    panel.update(cx, |panel, cx| {
        panel.answer_bruh_app_flip_for_test(Ok(()), Some(Ok(after)), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-bruh-apps-wait").is_none());
    click(cx, "desktop-bruh-app-grant-mailbox-v1-gmail");
    let grants = set_app_grants(&sent(&panel, cx));
    assert_eq!(
        grants.last(),
        Some(&ReactiveCommand::SetAppGrant {
            agent_id: "a".into(),
            grant: mailbox,
            granted: true,
        })
    );
    assert_eq!(grants.len(), 2);
    // Save never carries app grants.
    assert!(panel
        .read_with(cx, |panel, _| panel.sent_for_test().iter().all(
            |command| matches!(command, ReactiveCommand::SetAppGrant { .. })
        )));
    // A refusal says why; an unanswered flip says it may have landed.
    panel.update(cx, |panel, cx| {
        panel.answer_bruh_app_flip_for_test(Err(refused(reqwest::StatusCode::CONFLICT)), None, cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-bruh-apps-alert").is_some());
    assert_eq!(
        panel.read_with(cx, |panel, _| panel.bruh_apps_requests_for_test()),
        vec![
            "GET /api/apps".to_string(),
            "POST /api/reactive/commands".to_string(),
            "POST /api/reactive/commands".to_string(),
        ]
    );
}

/// D10: protocol 4 shows `apps_reason` and a flip sends nothing.
#[gpui::test]
fn an_older_service_disables_the_apps_section(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(vault_snapshot(AccessLevel::Ask, VAULT_PROTOCOL, &[])),
        BruhTab::Settings,
    );
    // A listing from somewhere still draws its switches, all off.
    answer_apps(&panel, cx, Ok(apps_listing(APPS_PROTOCOL)));
    let reason = bruhs_models::crew::apps_reason(Some(VAULT_PROTOCOL));
    assert!(reason.is_some());
    assert_eq!(panel.read_with(cx, |panel, _| panel.apps_reason()), reason);
    assert!(cx.debug_bounds("desktop-bruh-apps-off").is_some());
    assert!(cx.debug_bounds("desktop-bruh-apps-need-ask").is_none());
    click(cx, "desktop-bruh-app-grant-v1-n");
    assert!(set_app_grants(&sent(&panel, cx)).is_empty());
    // The older server has no listing; the reason already says why.
    answer_apps(&panel, cx, Err(refused(reqwest::StatusCode::NOT_FOUND)));
    assert!(cx.debug_bounds("desktop-bruh-apps-notice").is_none());
    assert!(cx.debug_bounds("desktop-bruh-apps-off").is_some());
    // A listing whose own protocol predates grants turns them off too.
    panel.update(cx, |panel, cx| {
        panel.set_snapshot(vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, &[]), cx)
    });
    answer_apps(&panel, cx, Ok(apps_listing(APPS_PROTOCOL)));
    assert!(cx.debug_bounds("desktop-bruh-apps-off").is_none());
    answer_apps(&panel, cx, Ok(apps_listing(VAULT_PROTOCOL)));
    assert!(cx.debug_bounds("desktop-bruh-apps-off").is_some());
    click(cx, "desktop-bruh-app-grant-v1-n");
    assert!(set_app_grants(&sent(&panel, cx)).is_empty());
}

/// Why the section has no list: a client on another address, or a
/// failure with Refresh. Leaving Settings forgets it.
#[gpui::test]
fn the_apps_section_shows_why_it_has_no_list(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, &[])),
        BruhTab::Settings,
    );
    answer_apps(&panel, cx, Err(refused(reqwest::StatusCode::FORBIDDEN)));
    assert!(cx.debug_bounds("desktop-bruh-apps-notice").is_some());
    assert!(cx.debug_bounds("desktop-bruh-apps-refresh").is_none());
    answer_apps(
        &panel,
        cx,
        Err(refused(reqwest::StatusCode::INTERNAL_SERVER_ERROR)),
    );
    assert!(cx.debug_bounds("desktop-bruh-apps-error").is_some());
    click(cx, "desktop-bruh-apps-refresh");
    assert!(cx.debug_bounds("desktop-bruh-apps-loading").is_some());
    answer_apps(&panel, cx, Ok(bruhs_models::apps::AppsListing::default()));
    assert!(cx.debug_bounds("desktop-bruh-apps-none").is_some());
    panel.update(cx, |panel, cx| panel.set_bruh_tab(BruhTab::Chat, cx));
    cx.run_until_parked();
    panel.update(cx, |panel, cx| panel.set_bruh_tab(BruhTab::Settings, cx));
    cx.run_until_parked();
    assert_eq!(
        panel
            .read_with(cx, |panel, _| panel.bruh_apps_requests_for_test())
            .len(),
        3
    );
}

#[gpui::test]
fn a_look_only_edit_sends_only_set_bruh(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Asleep, Vec::new())),
        BruhTab::Settings,
    );
    click(cx, "desktop-bruh-face-swatch-Pandan");
    click(cx, "desktop-bruh-save");
    assert_eq!(
        sent(&panel, cx),
        vec![ReactiveCommand::SetBruh {
            agent_id: "a".into(),
            look: BruhLook {
                face: BruhColor::Pandan,
                ..BruhLook::default()
            },
            access: BruhAccess::default(),
            effort: None,
        }]
    );
}

#[gpui::test]
fn approval_cards_decide_inline(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::NeedsYou, vec![ask("i1", true)])),
        BruhTab::Chat,
    );
    assert!(cx.debug_bounds("desktop-bruh-deny-i1").is_some());
    click(cx, "desktop-bruh-approve-i1");
    assert_eq!(
        sent(&panel, cx).last(),
        Some(&ReactiveCommand::DecideApproval {
            id: "i1".into(),
            approve: true,
        })
    );
}

#[gpui::test]
fn a_run_awaiting_review_can_run_or_be_dismissed(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::NeedsYou, Vec::new())),
        BruhTab::Chat,
    );
    panel.update(cx, |panel, cx| {
        panel.show_bruh_runs_for_test(vec![run("r1", "awaiting_review")]);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-bruh-dismiss-r1").is_some());
    click(cx, "desktop-bruh-run-r1");
    assert_eq!(
        sent(&panel, cx).last(),
        Some(&ReactiveCommand::ApproveRun { id: "r1".into() })
    );
    click(cx, "desktop-bruh-dismiss-r1");
    assert_eq!(
        sent(&panel, cx).last(),
        Some(&ReactiveCommand::CancelRun { id: "r1".into() })
    );
}

/// A redraw with nothing new reuses the conversation instead of
/// building it again on every frame.
#[gpui::test]
fn the_transcript_is_built_only_when_runs_or_the_snapshot_change(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Working, vec![ask("i1", false)])),
        BruhTab::Chat,
    );
    let lines = |panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext| {
        panel.read_with(cx, |panel, _| {
            Rc::clone(&panel.bruh.as_ref().unwrap().lines)
        })
    };
    let first = lines(&panel, cx);
    assert_eq!(first.len(), 1);
    panel.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(
        Rc::ptr_eq(&first, &lines(&panel, cx)),
        "rebuilt on a redraw"
    );
    panel.update(cx, |panel, cx| {
        panel.show_bruh_runs_for_test(vec![run("r1", "awaiting_review")]);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(lines(&panel, cx).len(), 2, "new runs rebuild it");
    panel.update(cx, |panel, cx| {
        panel.set_snapshot(snapshot(BruhStatus::Working, Vec::new()), cx);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(lines(&panel, cx).len(), 1, "a new snapshot rebuilds it");
}

/// Fix wave B item 1: once the service refuses this client as not the
/// owner's app, the controls that would raise the bruh lock under a
/// notice naming the address; lowering stays open.
#[gpui::test]
fn a_refused_client_locks_only_the_raises(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(vault_snapshot(AccessLevel::Ask, CREW_PROTOCOL, &[])),
        BruhTab::Settings,
    );
    assert!(cx.debug_bounds("desktop-bruh-owner-notice").is_none());
    answer_apps(&panel, cx, Err(refused(reqwest::StatusCode::FORBIDDEN)));
    assert!(cx.debug_bounds("desktop-bruh-owner-notice").is_some());
    let form = |panel: &Entity<ReactiveAutomations>, cx: &mut VisualTestContext| {
        panel.update(cx, |panel, _| {
            let form = panel.bruh_settings_mut().unwrap();
            (form.level, form.send_as_me, form.computer)
        })
    };
    click(cx, "desktop-bruh-send-as-me");
    click(cx, "desktop-bruh-computer");
    click(cx, "desktop-bruh-access-full");
    assert_eq!(form(&panel, cx), (AccessLevel::Ask, false, false));
    click(cx, "desktop-bruh-access-read-only");
    assert_eq!(form(&panel, cx), (AccessLevel::ReadOnly, false, false));
    // Back up to the stored level is no raise.
    click(cx, "desktop-bruh-access-ask-first");
    assert_eq!(form(&panel, cx).0, AccessLevel::Ask);
}

/// Fix wave B item 1: an owner refusal names the address, and an app
/// card can't be decided after it; other cards still can.
#[gpui::test]
fn an_owner_refusal_names_the_address_and_locks_app_cards(cx: &mut gpui::TestAppContext) {
    let mut app = ask("i2", true);
    if let Some(approval) = app.approval.as_mut() {
        approval.tool = bruhs_models::crew::APP_REQUEST_TOOL.into();
    }
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::NeedsYou, vec![ask("i1", true), app])),
        BruhTab::Chat,
    );
    assert!(cx.debug_bounds("desktop-bruh-owner-card-i2").is_none());
    panel.update(cx, |panel, cx| {
        panel.command_failed(
            crate::views::reactive_automations::Scope::General,
            bruhs_models::vault::OWNER_ONLY_CARD.into(),
        );
        cx.notify();
    });
    cx.run_until_parked();
    let (error, server) = panel.read_with(cx, |panel, _| {
        (panel.error.clone(), panel.client.base_url().to_owned())
    });
    let notice = bruhs_models::vault::at_own_address(bruhs_models::vault::OWNER_ONLY_CARD, &server);
    assert!(notice.contains("http://127.0.0.1:"), "{notice}");
    assert_eq!(error.as_deref(), Some(notice.as_str()));
    assert!(cx.debug_bounds("desktop-bruh-owner-card-i2").is_some());
    assert!(cx.debug_bounds("desktop-bruh-owner-card-i1").is_none());
    let before = sent(&panel, cx).len();
    click(cx, "desktop-bruh-approve-i2");
    assert_eq!(
        sent(&panel, cx).len(),
        before,
        "a locked card sends nothing"
    );
    click(cx, "desktop-bruh-approve-i1");
    assert_eq!(
        sent(&panel, cx).last(),
        Some(&ReactiveCommand::DecideApproval {
            id: "i1".into(),
            approve: true,
        })
    );
}

/// Send as me says what it already lets a Full bruh do.
#[gpui::test]
fn send_as_me_explains_what_it_allows(cx: &mut gpui::TestAppContext) {
    let (_, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Asleep, Vec::new())),
        BruhTab::Settings,
    );
    assert!(cx.debug_bounds("desktop-bruh-send-as-me").is_some());
    assert!(cx.debug_bounds("desktop-bruh-send-as-me-hint").is_some());
}

#[gpui::test]
fn an_approval_card_shows_the_full_request(cx: &mut gpui::TestAppContext) {
    let mut long = ask("i2", true);
    if let Some(approval) = long.approval.as_mut() {
        approval.summary = "Run cd x (+1 more line)".into();
        approval.detail = Some("cd x\nrm -rf y".into());
    }
    let (_, cx) = open(
        cx,
        Some(snapshot(BruhStatus::NeedsYou, vec![ask("i1", true), long])),
        BruhTab::Chat,
    );
    assert!(cx.debug_bounds("desktop-bruh-detail-i2").is_some());
    assert!(cx.debug_bounds("desktop-bruh-detail-i1").is_none());
}

#[test]
fn the_sm_breakpoint_reads_the_window_like_the_web_media_query() {
    // A 640px window leaves the page about 392px beside the sidebar; the
    // web's `sm:px-6` and `sm:grid-cols-2` still apply.
    let docked = Layout::of(392.0, 640.0);
    assert_eq!(docked.padding, super::PAGE_WIDE_PADDING_PX);
    assert!(docked.wide);
    let phone = Layout::of(390.0, 390.0);
    assert_eq!(phone.padding, super::PAGE_PADDING_PX);
    assert!(!phone.wide);
    assert_eq!(Layout::of(1032.0, 1280.0).column, super::COLUMN_MAX_PX);
}

#[gpui::test]
fn stop_stays_inside_the_header_on_narrow_pages(cx: &mut gpui::TestAppContext) {
    let mut wide = snapshot(BruhStatus::Working, Vec::new());
    wide.agents[0].instructions =
        "Watch every bill and statement that arrives, and draft the replies.".into();
    let (_panel, cx) = open(cx, Some(wide), BruhTab::Chat);
    for width in [390.0, 640.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.0)));
        cx.run_until_parked();
        let header = cx.debug_bounds("desktop-bruh-header").expect("header");
        let stop = cx.debug_bounds("desktop-bruh-stop").expect("stop");
        assert!(
            header.contains(&stop.origin) && header.contains(&stop.bottom_right()),
            "{width}: stop {stop:?} outside header {header:?}"
        );
    }
}

#[gpui::test]
fn stop_on_the_page_stops_only_this_bruh(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Working, Vec::new())),
        BruhTab::Chat,
    );
    click(cx, "desktop-bruh-stop");
    assert_eq!(
        sent(&panel, cx),
        vec![ReactiveCommand::StopBruh {
            agent_id: "a".into()
        }]
    );
}

#[gpui::test]
fn a_paused_bruh_resumes_and_cannot_chat(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Paused, Vec::new())),
        BruhTab::Chat,
    );
    panel.update_in(cx, |panel, window, cx| {
        let message = panel.bruh.as_ref().unwrap().message.clone().unwrap();
        message.update(cx, |input, cx| input.set_value("hi", window, cx));
        panel.send_bruh_chat(window, cx);
    });
    assert!(sent(&panel, cx).is_empty(), "a paused bruh can't chat");
    click(cx, "desktop-bruh-stop");
    assert_eq!(
        sent(&panel, cx),
        vec![ReactiveCommand::ResumeBruh {
            agent_id: "a".into()
        }]
    );
}

#[gpui::test]
fn the_composer_sends_a_chat_and_clears(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Asleep, Vec::new())),
        BruhTab::Chat,
    );
    let message = panel.update(cx, |panel, _| {
        panel.bruh.as_ref().unwrap().message.clone().unwrap()
    });
    panel.update_in(cx, |_, window, cx| {
        message.update(cx, |input, cx| {
            input.set_value("Pay the water bill", window, cx)
        });
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "desktop-bruh-send");
    assert_eq!(
        sent(&panel, cx),
        vec![ReactiveCommand::Chat {
            agent_id: "a".into(),
            message: "Pay the water bill".into(),
            run_id: None,
        }]
    );
    panel.update(cx, |_, cx| {
        assert_eq!(message.read(cx).value().as_ref(), "")
    });
}

#[gpui::test]
fn an_older_service_keeps_stop_save_and_approvals_off(cx: &mut gpui::TestAppContext) {
    let mut old = snapshot(BruhStatus::NeedsYou, vec![ask("i1", true)]);
    old.protocol = 0;
    let (panel, cx) = open(cx, Some(old), BruhTab::Chat);
    click(cx, "desktop-bruh-stop");
    click(cx, "desktop-bruh-approve-i1");
    panel.update(cx, |panel, cx| panel.set_bruh_tab(BruhTab::Settings, cx));
    cx.run_until_parked();
    click(cx, "desktop-bruh-face-swatch-Pandan");
    click(cx, "desktop-bruh-save");
    assert!(sent(&panel, cx).is_empty());
}

#[gpui::test]
fn a_failed_load_shows_the_error_with_retry(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(cx, None, BruhTab::Chat);
    assert!(cx.debug_bounds("desktop-bruh-loading").is_some());
    panel.update(cx, |panel, cx| {
        panel.load_error = Some("The local server isn't answering.".into());
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-bruh-loading").is_none());
    assert!(cx.debug_bounds("desktop-bruh-load-error").is_some());
    assert!(cx.debug_bounds("desktop-bruh-retry").is_some());
}

#[test]
fn the_computer_tab_sits_after_chat() {
    assert_eq!(
        BruhTab::ALL.map(BruhTab::label),
        ["Chat", "Computer", "Memory", "Routines", "Settings"]
    );
    assert_eq!(BruhTab::Computer.key(), "computer");
}

#[gpui::test]
fn a_missing_bruh_offers_agent_workflows(cx: &mut gpui::TestAppContext) {
    let mut gone = snapshot(BruhStatus::Asleep, Vec::new());
    gone.bruhs.clear();
    let (_panel, cx) = open(cx, Some(gone), BruhTab::Chat);
    assert!(cx.debug_bounds("desktop-bruh-open-workflows").is_some());
    assert!(cx.debug_bounds("desktop-bruh-stop").is_none());
}

#[gpui::test]
fn settings_drop_ask_to_read_only_for_a_codex_model_at_save(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Asleep, Vec::new())),
        BruhTab::Settings,
    );
    click(cx, "desktop-bruh-access-ask-first");
    panel.update_in(cx, |panel, window, cx| {
        let model = panel.bruh_settings_mut().unwrap().model.clone();
        model.update(cx, |input, cx| input.set_value("gpt-5.1-codex", window, cx));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("desktop-bruh-access-ask-first").is_some(),
        "Ask stays drawn, off, until the model is committed"
    );
    click(cx, "desktop-bruh-save");
    let sent = sent(&panel, cx);
    assert!(
        matches!(
            &sent[..],
            [
                ReactiveCommand::Apply {
                    change: ReactiveChange::SaveAgent { agent }
                }
            ] if agent.model == "gpt-5.1-codex" && agent.name == "Ada"
        ),
        "{sent:?}"
    );
    panel.update(cx, |panel, _| {
        assert_eq!(
            panel.bruh_settings_mut().unwrap().level,
            AccessLevel::ReadOnly
        );
    });
}

#[gpui::test]
fn routines_list_only_this_bruh_and_never_rewrite_it(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Asleep, Vec::new())),
        BruhTab::Routines,
    );
    click(cx, "reactive-New automation");
    // The agent fields give way to a note: the routine runs as this bruh.
    assert!(cx.debug_bounds("automation-runs-as-bruh").is_some());
    panel.update_in(cx, |panel, window, cx| {
        let Some(Editor::Automation(editor)) = &mut panel.editor else {
            panic!("automation editor");
        };
        assert_eq!(editor.locked_agent(), Some("a"));
        editor
            .source_mut()
            .value
            .set_value("/tmp/scans", window, cx);
        panel.review_automation(cx);
        let Some(Editor::Automation(editor)) = &panel.editor else {
            panic!("automation editor");
        };
        let review = editor.review().expect("a reviewable routine");
        assert_eq!(review.agent, agent(), "the bruh is sent exactly as saved");
        assert_eq!(review.subscription.agent_id, "a");
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("reactive-Enable automation").is_some());
}

/// `bruh-routine:<agent>:<subscription>` (same-size captures) opens that
/// routine's editor on the Routines tab, its App source filled in as
/// Edit automation fills it; a routine that isn't there opens nothing.
#[gpui::test]
fn the_routine_scene_opens_that_routines_editor(cx: &mut gpui::TestAppContext) {
    use bruhs_models::apps::{AppQuery, PollWatch};
    use bruhs_models::reactive::{BusyPolicy, EventSource, SourceKind, Subscription};
    let mut snapshot = snapshot(BruhStatus::Asleep, Vec::new());
    snapshot.protocol = APPS_PROTOCOL;
    snapshot.sources.push(EventSource {
        id: "src".into(),
        name: "Issues in o/r".into(),
        enabled: true,
        kind: SourceKind::AppPoll {
            app: "github".into(),
            account: "v1-g".into(),
            query: AppQuery::GithubIssues { repo: "o/r".into() },
            poll_ms: 300_000,
        },
    });
    snapshot.subscriptions.push(Subscription {
        id: "sub".into(),
        source_id: "src".into(),
        agent_id: "a".into(),
        instructions: "Triage.".into(),
        enabled: true,
        auto_run: false,
        debounce_ms: 0,
        throttle_ms: 0,
        on_busy: BusyPolicy::Queue,
        webhook_filters: Vec::new(),
        webhook_prompt: None,
        webhook_security: Default::default(),
        webhook_dedupe: Default::default(),
        task_title: None,
        task_conversation: Default::default(),
        task_checkout: Default::default(),
    });
    let (panel, cx) = open(cx, Some(snapshot), BruhTab::Chat);
    let missing = panel.update_in(cx, |panel, window, cx| {
        panel.smoke_edit_routine("a", "nope", window, cx)
    });
    assert!(!missing);
    assert!(panel.read_with(cx, |panel, _| panel.editor.is_none()));
    let opened = panel.update_in(cx, |panel, window, cx| {
        panel.smoke_edit_routine("a", "sub", window, cx)
    });
    cx.run_until_parked();
    assert!(opened);
    panel.update(cx, |panel, cx| {
        assert_eq!(
            panel.bruh.as_ref().map(|page| page.tab),
            Some(BruhTab::Routines)
        );
        let Some(Editor::Automation(editor)) = &mut panel.editor else {
            panic!("automation editor");
        };
        assert_eq!(editor.locked_agent(), Some("a"));
        let form = editor.poll_mut().form(cx);
        assert_eq!(
            (
                form.watch,
                form.account.as_str(),
                form.repo.as_str(),
                form.minutes.as_str()
            ),
            (PollWatch::GithubIssues, "v1-g", "o/r", "5")
        );
    });
}

#[test]
fn a_locked_routine_keeps_the_agent_and_a_free_one_edits_it() {
    let fields = || AgentFields {
        name: "Renamed".into(),
        purpose: "A new job".into(),
        folder: "/elsewhere".into(),
        model: "claude-sonnet-4-6".into(),
        memory: "new memory".into(),
    };
    assert_eq!(with_agent_fields(agent(), fields(), true), Ok(agent()));
    let free = with_agent_fields(agent(), fields(), false).unwrap();
    assert_eq!(
        (free.name.as_str(), free.project_path.as_str(), free.enabled),
        ("Renamed", "/elsewhere", true)
    );
    let blank = AgentFields {
        name: String::new(),
        ..fields()
    };
    assert!(with_agent_fields(agent(), blank, false).is_err());
}

#[test]
fn a_newer_page_updates_runs_in_place_and_older_pages_extend_them() {
    let mut page = RunsPage::default();
    page.take_newest(vec![run("r2", "running"), run("r1", "completed")]);
    assert_eq!(page.oldest.as_deref(), Some("r1"));
    assert!(!page.more);
    page.take_newest(vec![run("r3", "queued"), run("r2", "completed")]);
    let got: Vec<(&str, RunStatus)> = page
        .runs
        .iter()
        .map(|run| (run.id.as_str(), run.status))
        .collect();
    assert_eq!(
        got,
        vec![
            ("r2", RunStatus::Completed),
            ("r1", RunStatus::Completed),
            ("r3", RunStatus::Queued),
        ]
    );
    assert_eq!(
        page.oldest.as_deref(),
        Some("r1"),
        "the newest page keeps the cursor"
    );
    page.take_earlier(vec![run("r0", "completed")]);
    assert_eq!(page.oldest.as_deref(), Some("r0"));
    // A full page may have older runs behind it.
    let full: Vec<ReactiveRun> = (0..HISTORY_LIMIT)
        .map(|n| run(&format!("old{n}"), "completed"))
        .collect();
    page.take_earlier(full);
    assert!(page.more);
    assert_eq!(page.oldest.as_deref(), Some("old49"));
}

#[gpui::test]
fn the_transcript_shows_runs_and_question_cards(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::NeedsYou, vec![ask("q1", false)])),
        BruhTab::Chat,
    );
    let mut answered = run("r1", "completed");
    answered.result = Some("Paid.".into());
    panel.update(cx, |panel, cx| {
        panel.show_bruh_runs_for_test(vec![answered]);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("desktop-bruh-reply-q1").is_some());
    let card = cx.debug_bounds("desktop-bruh-reply-q1").unwrap();
    let log = cx.debug_bounds("desktop-bruh-transcript").unwrap();
    assert!(
        log.contains(&card.center()),
        "the card sits in the transcript"
    );
    panel.update_in(cx, |panel, window, cx| {
        let input = panel.bruh.as_ref().unwrap().replies["q1"].0.clone();
        input.update(cx, |input, cx| input.set_value("Checking", window, cx));
        cx.notify();
    });
    cx.run_until_parked();
    click(cx, "desktop-bruh-reply-q1");
    assert_eq!(
        sent(&panel, cx),
        vec![ReactiveCommand::AnswerOutbox {
            id: "q1".into(),
            message: "Checking".into(),
        }]
    );
}

/// What the bruh answered draws as the thread chat's Markdown; a failed
/// run's error stays as written.
#[gpui::test]
fn answers_draw_as_markdown(cx: &mut gpui::TestAppContext) {
    let (panel, cx) = open(
        cx,
        Some(snapshot(BruhStatus::Asleep, Vec::new())),
        BruhTab::Chat,
    );
    let mut answered = run("r1", "completed");
    answered.result = Some("**Paid** the bill".into());
    let mut failed = run("r2", "failed");
    failed.error = Some("**no** network".into());
    panel.update(cx, |panel, cx| {
        panel.show_bruh_runs_for_test(vec![failed, answered]);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("bruh-md-r1").is_some(), "the answer");
    assert!(cx.debug_bounds("bruh-md-r2").is_none(), "the failed run");
}

/// One crew bubble alone in a window.
struct Prose(gpui::SharedString);

impl gpui::Render for Prose {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<'_, Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        gpui::div().size_full().child(super::prose_bubble(
            "crew-link-test".into(),
            self.0.clone(),
            Layout::of(600.0, 900.0),
            cx,
        ))
    }
}

/// A bruh can write a link to a launcher (a `.command` file, another
/// app's scheme). A click opens only a web or mail link; the rest draw
/// as their text.
#[gpui::test]
fn crew_links_open_only_web_and_mail_addresses(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        bruhs_ui::init(cx);
        theme::apply_bruhs_theme(cx);
    });
    let mut click = |url: &str| {
        let markdown = super::crew_markdown(&format!("[open the full report]({url})"));
        let (_, cx) = cx.add_window_view(|_, _| Prose(markdown));
        cx.run_until_parked();
        let bounds = cx.debug_bounds("crew-link-test").expect("the bubble");
        let on_link = gpui::point(bounds.origin.x + gpui::px(20.0), bounds.center().y);
        cx.simulate_click(on_link, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.opened_url()
    };
    for url in [
        "file:///Users/me/Downloads/run.command",
        "javascript:alert(1)",
        "vscode://file/etc/hosts",
        "x-apple.systempreferences:com.apple.preference.security",
    ] {
        assert_eq!(click(url), None, "{url}");
    }
    assert_eq!(
        click("https://example.com/report").as_deref(),
        Some("https://example.com/report")
    );
}
