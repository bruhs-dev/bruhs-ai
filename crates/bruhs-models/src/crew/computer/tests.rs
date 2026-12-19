use super::*;
use crate::agent::AgentProvider;
use crate::crew::{
    approval_detail, approval_summary, AccessLevel, BruhAccess, Gate, LOCAL_HOST_DENIAL,
};
use crate::local_tools::{ComputerState, Control};
use crate::reactive::{ReactiveAgent, ReactiveSnapshot};

fn access(level: AccessLevel, send_as_me: bool, can_deliver: bool) -> BruhAccess {
    BruhAccess {
        level,
        send_as_me,
        can_deliver,
    }
}

fn call(command: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "command": command })
}

#[test]
fn computer_needs_a_claude_bruh_that_may_act() {
    use AgentProvider::*;
    assert_eq!(
        computer_unavailable(AccessLevel::ReadOnly, Claude),
        Some("Computer needs Ask first or Full access.")
    );
    assert_eq!(
        computer_unavailable(AccessLevel::Full, Codex),
        Some("Computer needs a Claude model.")
    );
    // The provider comes first: a level change can't fix it.
    assert_eq!(
        computer_unavailable(AccessLevel::ReadOnly, Codex),
        Some("Computer needs a Claude model.")
    );
    assert_eq!(computer_unavailable(AccessLevel::Ask, Claude), None);
    assert!(computer_on(
        true,
        &access(AccessLevel::Full, false, false),
        Claude
    ));
    assert!(!computer_on(
        false,
        &access(AccessLevel::Full, false, false),
        Claude
    ));
    assert!(!computer_on(
        true,
        &access(AccessLevel::ReadOnly, false, false),
        Claude
    ));
    assert!(!computer_on(
        true,
        &access(AccessLevel::Full, false, false),
        Codex
    ));
}

#[test]
fn pages_are_told_apart_by_host() {
    let pull = Some("https://github.com/o/r/pull/1");
    assert!(same_page_host(
        pull,
        Some("https://GitHub.com:443/o/r/pull/2")
    ));
    assert!(!same_page_host(pull, Some("https://shop.test/")));
    assert!(!same_page_host(pull, None));
    assert!(same_page_host(None, Some("")));
    assert!(same_page_host(None, None));
}

#[test]
fn the_browser_gate_follows_the_level_and_the_forge_rule() {
    use serde_json::json;
    let claude = AgentProvider::Claude;
    let ask = access(AccessLevel::Ask, false, false);
    let full = access(AccessLevel::Full, false, false);
    let shop = Some("https://shop.test/cart");
    let pull = Some("https://github.com/o/r/pull/1");
    let click = call(json!({"action": "click", "selector": "#buy"}));
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &call(json!({"action": "snapshot"})),
            shop,
            None
        ),
        Gate::Allow
    );
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &call(json!({"action": "navigate", "url": "https://a.test"})),
            None,
            None
        ),
        Gate::Approve
    );
    assert_eq!(
        browser_gate(&ask, claude, true, &click, shop, None),
        Gate::Approve
    );
    assert_eq!(
        browser_gate(
            &full,
            claude,
            true,
            &call(json!({"action": "navigate", "url": "https://github.com/o/r"})),
            None,
            None
        ),
        Gate::Allow
    );
    assert_eq!(
        browser_gate(&full, claude, true, &click, shop, None),
        Gate::Allow
    );
    assert_eq!(
        browser_gate(&full, claude, true, &click, pull, None),
        Gate::Approve
    );
    assert_eq!(
        browser_gate(
            &access(AccessLevel::Full, true, false),
            claude,
            true,
            &click,
            Some("https://gist.github.com/x"),
            None
        ),
        Gate::Approve
    );
    assert_eq!(
        browser_gate(
            &access(AccessLevel::Full, true, true),
            claude,
            true,
            &click,
            Some("https://gitlab.com/x"),
            None
        ),
        Gate::Allow
    );
    assert_eq!(
        browser_gate(
            &full,
            claude,
            true,
            &call(json!({"action": "navigate", "url": "http://127.1:3001/"})),
            None,
            None
        ),
        Gate::Deny(LOCAL_HOST_DENIAL)
    );
    assert!(matches!(
        browser_gate(
            &full,
            claude,
            true,
            &call(json!({"action": "navigate", "url": "file:///etc/passwd"})),
            None,
            None
        ),
        Gate::Deny(_)
    ));
    assert_eq!(
        browser_gate(
            &full,
            claude,
            false,
            &call(json!({"action": "snapshot"})),
            shop,
            None
        ),
        Gate::Deny(COMPUTER_OFF_DENIAL)
    );
    assert_eq!(
        browser_gate(
            &full,
            claude,
            true,
            &call(json!({"action": "evaluate", "expression": "document.cookie"})),
            shop,
            None
        ),
        Gate::Deny(NOT_FOR_BRUHS)
    );
    for action in ["console", "network"] {
        assert_eq!(
            browser_gate(
                &full,
                claude,
                true,
                &call(json!({"action": action})),
                shop,
                None
            ),
            Gate::Deny(NOT_FOR_BRUHS),
            "{action}"
        );
    }
    assert_eq!(
        browser_gate(
            &full,
            claude,
            true,
            &call(json!({"action": "teleport"})),
            shop,
            None
        ),
        Gate::Deny(UNKNOWN_BROWSER_ACTION)
    );
    assert_eq!(
        browser_gate(
            &full,
            AgentProvider::Codex,
            true,
            &call(json!({"action": "snapshot"})),
            shop,
            None
        ),
        Gate::Deny("Computer needs a Claude model.")
    );
    assert!(matches!(
        browser_gate(
            &full,
            claude,
            true,
            &call(json!({"action": "click_at", "x": 9000, "y": 1})),
            shop,
            None
        ),
        Gate::Deny(_)
    ));
    // Read only gets nothing, not even a snapshot.
    assert_eq!(
        browser_gate(
            &access(AccessLevel::ReadOnly, true, true),
            claude,
            true,
            &call(json!({"action": "snapshot"})),
            shop,
            None
        ),
        Gate::Deny("Computer needs Ask first or Full access.")
    );
    // A forge page asks at Ask, whatever the switches say.
    assert_eq!(
        browser_gate(
            &access(AccessLevel::Ask, true, true),
            claude,
            true,
            &click,
            pull,
            None
        ),
        Gate::Approve
    );
    // The forge rule reads the page's host, not its port, case or login.
    for page in [
        "https://GitHub.com:443/o/r",
        "https://user:pw@github.com/o/r",
        "https://github.com./o/r",
    ] {
        assert_eq!(
            browser_gate(&full, claude, true, &click, Some(page), None),
            Gate::Approve,
            "{page}"
        );
    }
}

#[test]
fn input_on_an_unknown_page_follows_the_forge_rule() {
    use serde_json::json;
    let claude = AgentProvider::Claude;
    let click = call(json!({"action": "click", "selector": "#buy"}));
    assert_eq!(
        browser_gate(
            &access(AccessLevel::Full, false, false),
            claude,
            true,
            &click,
            None,
            None
        ),
        Gate::Approve
    );
    assert_eq!(
        browser_gate(
            &access(AccessLevel::Full, true, true),
            claude,
            true,
            &click,
            None,
            None
        ),
        Gate::Allow
    );
    assert_eq!(
        browser_gate(
            &access(AccessLevel::Full, false, false),
            claude,
            true,
            &click,
            Some("about:blank"),
            None
        ),
        Gate::Allow
    );
}

#[test]
fn forge_hosts_are_the_hosts_and_their_subdomains() {
    assert!(is_forge_host("github.com:443") && is_forge_host("API.GitLab.com.:8443"));
    assert!(!is_forge_host("shop.test:443"));
    assert!(
        is_forge_host("github.com")
            && is_forge_host("api.github.com")
            && is_forge_host("GitLab.com")
    );
    assert!(!is_forge_host("notgithub.com") && !is_forge_host("github.com.evil.test"));
}

#[test]
fn the_computer_tab_offers_what_the_state_allows() {
    let running = ComputerState {
        agent_id: "a".into(),
        session_id: Some("s".into()),
        url: Some("https://a.test/".into()),
        ..Default::default()
    };
    assert_eq!(
        computer_controls(None, true, true, false),
        ComputerControls {
            open: true,
            ..Default::default()
        }
    );
    assert_eq!(
        computer_controls(Some(&running), true, true, false),
        ComputerControls {
            close: true,
            take: true,
            ..Default::default()
        }
    );
    assert!(computer_controls(Some(&running), true, true, true).window);
    let held = ComputerState {
        control: Control::Owner,
        ..running.clone()
    };
    assert_eq!(
        computer_controls(Some(&held), true, true, false),
        ComputerControls {
            close: true,
            hand_back: true,
            navigate: true,
            input: true,
            ..Default::default()
        }
    );
    assert!(computer_controls(Some(&held), true, true, true).window);
    let headed = ComputerState {
        headed: true,
        ..held.clone()
    };
    assert_eq!(
        computer_controls(Some(&headed), true, true, true),
        ComputerControls {
            close: true,
            hand_back: true,
            ..Default::default()
        }
    );
    assert_eq!(
        computer_controls(Some(&running), false, true, true),
        ComputerControls::default()
    );
    assert_eq!(
        computer_controls(Some(&running), true, false, true),
        ComputerControls::default()
    );
    let on = ComputerGate {
        name: "Ada".into(),
        switched_on: true,
        ready: true,
        ..ComputerGate::default()
    };
    let off = ComputerGate {
        switched_on: false,
        ..on.clone()
    };
    assert_eq!(
        computer_status_line(&off, None),
        "Computer is off. Turn it on in Settings."
    );
    assert_eq!(
        computer_status_line(&on, None),
        "The browser is closed. Ada opens it on its next step, or you can open it now."
    );
    assert_eq!(
        computer_status_line(&on, Some(&running)),
        "Ada has the browser."
    );
    assert_eq!(
        computer_status_line(&on, Some(&held)),
        "You have control. Ada waits until you hand it back."
    );
    assert_eq!(
        computer_status_line(&on, Some(&headed)),
        "The browser is open in a window on this computer. Hand back when you're done."
    );
    // A newer service's control: the tab still reads, and offers Close.
    let newer = ComputerState {
        control: Control::Other,
        ..running
    };
    assert_eq!(
        computer_controls(Some(&newer), true, true, true),
        ComputerControls {
            close: true,
            ..Default::default()
        }
    );
    assert_eq!(
        computer_status_line(&on, Some(&newer)),
        "Ada's browser is open."
    );
    let failed = ComputerState {
        agent_id: "a".into(),
        error: Some("Install Chrome to give a bruh a browser.".into()),
        ..Default::default()
    };
    assert_eq!(
        computer_status_line(&on, Some(&failed)),
        "Install Chrome to give a bruh a browser."
    );
    assert_eq!(
        computer_controls(Some(&failed), true, true, true),
        ComputerControls {
            open: true,
            ..Default::default()
        }
    );
}

fn crew(level: AccessLevel, model: &str, computer: bool) -> ReactiveSnapshot {
    use crate::crew::{BruhLook, BruhStatus};
    ReactiveSnapshot {
        agents: vec![ReactiveAgent {
            id: "a".into(),
            name: "Ada".into(),
            instructions: String::new(),
            memory: String::new(),
            model: model.into(),
            project_path: String::new(),
            enabled: true,
        }],
        bruhs: vec![BruhState {
            agent_id: "a".into(),
            name: "Ada".into(),
            look: BruhLook::default(),
            access: access(level, false, false),
            effort: None,
            status: BruhStatus::Asleep,
            next_wake_ms: None,
            unread: 0,
            computer,
            vault: Vec::new(),
            apps: Vec::new(),
            mail: Vec::new(),
        }],
        ..ReactiveSnapshot::default()
    }
}

#[test]
fn the_gate_reads_the_bruh_and_the_service() {
    use crate::crew::CREW_PROTOCOL;
    let current = Some(CREW_PROTOCOL);
    let full = crew(AccessLevel::Full, "claude-sonnet-4-6", true);
    let gate = computer_gate(Some(&full), "a", current);
    assert_eq!(
        gate,
        ComputerGate {
            name: "Ada".into(),
            switched_on: true,
            blocked: None,
            ready: true,
            reason: None,
        }
    );
    assert!(gate.on() && gate.works());
    // An agent the snapshot doesn't list counts as Claude.
    let mut unlisted = full.clone();
    unlisted.agents.clear();
    assert!(computer_gate(Some(&unlisted), "a", current).on());
    let codex = crew(AccessLevel::Full, "gpt-5-codex", true);
    let gate = computer_gate(Some(&codex), "a", current);
    assert_eq!(gate.blocked, Some(NEEDS_CLAUDE));
    assert!(!gate.on());
    let old = computer_gate(Some(&full), "a", Some(2));
    assert!(old.on() && !old.works());
    assert_eq!(old.reason, computer_reason(Some(2)));
    assert_eq!(
        computer_gate(None, "a", current),
        ComputerGate {
            ready: true,
            ..ComputerGate::default()
        }
    );
}

/// Computer is on, but the bruh's level or model can't have one: the
/// tab says why, not to turn on a switch that is already on.
#[test]
fn a_switched_on_but_blocked_computer_says_why() {
    use crate::crew::CREW_PROTOCOL;
    let current = Some(CREW_PROTOCOL);
    let read_only = crew(AccessLevel::ReadOnly, "claude-sonnet-4-6", true);
    assert_eq!(
        computer_status_line(&computer_gate(Some(&read_only), "a", current), None),
        "Computer needs Ask first or Full access."
    );
    let codex = crew(AccessLevel::Full, "gpt-5-codex", true);
    assert_eq!(
        computer_status_line(&computer_gate(Some(&codex), "a", current), None),
        NEEDS_CLAUDE
    );
    // Stored off: turn it on in Settings, whatever else blocks it.
    let off = crew(AccessLevel::ReadOnly, "claude-sonnet-4-6", false);
    assert_eq!(
        computer_status_line(&computer_gate(Some(&off), "a", current), None),
        "Computer is off. Turn it on in Settings."
    );
    // An older service's notice comes first.
    assert_eq!(
        computer_status_line(&computer_gate(Some(&read_only), "a", Some(2)), None),
        computer_reason(Some(2)).unwrap()
    );
    assert_eq!(
        computer_status_line(&computer_gate(Some(&read_only), "a", None), None),
        "",
        "an unknown service says nothing yet"
    );
}

#[test]
fn the_hint_follows_the_controls_and_focus() {
    let input = ComputerControls {
        input: true,
        ..ComputerControls::default()
    };
    let take = ComputerControls {
        take: true,
        ..ComputerControls::default()
    };
    let headed = ComputerState {
        headed: true,
        ..ComputerState::default()
    };
    assert_eq!(computer_hint(input, None, true), Some(LIVE_VIEW_HINT));
    assert_eq!(computer_hint(input, None, false), None);
    assert_eq!(
        computer_hint(ComputerControls::default(), Some(&headed), false),
        Some(USE_THE_WINDOW)
    );
    assert_eq!(computer_hint(take, None, false), Some(TAKE_CONTROL_FIRST));
    assert_eq!(computer_hint(ComputerControls::default(), None, true), None);
}

/// A system that runs no bruh browser offers nothing to open.
#[test]
fn an_unsupported_computer_offers_nothing() {
    let unsupported = ComputerState {
        agent_id: "a".into(),
        error: Some(COMPUTER_UNSUPPORTED.into()),
        unsupported: true,
        ..ComputerState::default()
    };
    assert_eq!(
        computer_controls(Some(&unsupported), true, true, true),
        ComputerControls::default()
    );
    let gate = ComputerGate {
        name: "Ada".into(),
        switched_on: true,
        ready: true,
        ..ComputerGate::default()
    };
    assert_eq!(
        computer_status_line(&gate, Some(&unsupported)),
        COMPUTER_UNSUPPORTED
    );
}

#[test]
fn save_drops_set_computer_for_an_older_service() {
    use crate::crew::{current_settings, CREW_PROTOCOL};
    let snapshot = crew(AccessLevel::Full, "claude-sonnet-4-6", false);
    let (agent, state) = (&snapshot.agents[0], &snapshot.bruhs[0]);
    let mut edited = current_settings(&snapshot, "a").unwrap();
    edited.computer = true;
    let current = settings_commands_for(Some(CREW_PROTOCOL), agent, state, &edited);
    assert_eq!(current, settings_commands(agent, state, &edited));
    assert!(current
        .iter()
        .any(|command| matches!(command, ReactiveCommand::SetComputer { on: true, .. })));
    for protocol in [Some(2), None] {
        assert!(settings_commands_for(protocol, agent, state, &edited).is_empty());
    }
    edited.name = "Bea".into();
    assert_eq!(
        settings_commands_for(Some(2), agent, state, &edited).len(),
        1,
        "other edits still go"
    );
}

#[test]
fn the_poll_matches_on_both_apps() {
    assert_eq!(COMPUTER_POLL_MS, 5_000);
}

#[test]
fn browser_cards_say_what_the_bruh_would_do_where() {
    use serde_json::json;
    let on = |command: serde_json::Value| json!({"command": command, "page_url": "https://shop.test/cart"});
    assert_eq!(
        approval_summary(
            BRUH_BROWSER_TOOL,
            &json!({"command": {"action": "navigate", "url": "https://a.test/x"}})
        ),
        "Open https://a.test/x"
    );
    assert_eq!(
        approval_summary(
            BRUH_BROWSER_TOOL,
            &on(json!({"action": "click", "selector": "#buy"}))
        ),
        "Click #buy on shop.test"
    );
    assert_eq!(
        approval_summary(
            BRUH_BROWSER_TOOL,
            &on(json!({"action": "click_at", "x": 120, "y": 340}))
        ),
        "Click at 120, 340 on shop.test"
    );
    assert_eq!(
        approval_summary(
            BRUH_BROWSER_TOOL,
            &on(json!({"action": "type", "text": "hello"}))
        ),
        "Type on shop.test"
    );
    assert_eq!(
        approval_detail(
            BRUH_BROWSER_TOOL,
            &on(json!({"action": "type", "text": "hello"}))
        )
        .as_deref(),
        Some("hello")
    );
    assert_eq!(
        approval_summary(
            BRUH_BROWSER_TOOL,
            &on(json!({"action": "key", "key": "Enter"}))
        ),
        "Press Enter on shop.test"
    );
    assert_eq!(
        approval_summary(
            BRUH_BROWSER_TOOL,
            &on(json!({"action": "fill", "selector": "#email", "text": "a@b.test"}))
        ),
        "Fill #email on shop.test"
    );
    assert_eq!(
        approval_detail(
            BRUH_BROWSER_TOOL,
            &on(json!({"action": "fill", "selector": "#email", "text": "a@b.test"}))
        )
        .as_deref(),
        Some("a@b.test")
    );
    assert_eq!(
        approval_detail(
            BRUH_BROWSER_TOOL,
            &json!({"command": {"action": "navigate", "url": "https://a.test/x"}})
        ),
        None
    );
    assert_eq!(
        approval_summary(
            BRUH_BROWSER_TOOL,
            &json!({"command": {"action": "click", "selector": "#buy"}})
        ),
        "Click #buy"
    );
    let long = format!("https://a.test/?q={}", "x".repeat(300));
    let open = json!({"command": {"action": "navigate", "url": long}});
    assert!(approval_summary(BRUH_BROWSER_TOOL, &open).ends_with('…'));
    assert_eq!(
        approval_detail(BRUH_BROWSER_TOOL, &open).as_deref(),
        Some(long.as_str())
    );
}

#[test]
fn deleting_a_bruh_says_what_goes_with_it() {
    assert_eq!(
            delete_bruh_confirm("Ada"),
            "Delete Ada? Its chat, memory, browser, own vault entries and private work folder go with it. A folder you chose stays."
        );
    assert_eq!(
        delete_agent_line("Ada"),
        "Delete Ada, its subscriptions and its private folder and browser."
    );
    let snapshot = crew(AccessLevel::Full, "claude-sonnet-4-6", false);
    assert_eq!(
        delete_agent_line_for(Some(&snapshot), "a"),
        delete_agent_line("Ada")
    );
    // An agent the app hasn't loaded is named by its id.
    assert_eq!(delete_agent_line_for(None, "zz"), delete_agent_line("zz"));
    assert_eq!(
            handed_back_note("https://a.test/"),
            "The owner used your computer and handed it back. It is now on https://a.test/. Take a snapshot before you act."
        );
}

#[test]
fn the_computer_waits_for_a_current_service() {
    use crate::crew::{ServiceNotice, CREW_PROTOCOL};
    assert_eq!(computer_reason(None), None, "unknown: nothing to say yet");
    assert_eq!(computer_reason(Some(CREW_PROTOCOL)), None);
    assert_eq!(
        computer_reason(Some(2)),
        Some(ServiceNotice::ServingOld.message())
    );
}

/// Another app turned the Computer on while the owner had other edits:
/// the switch follows it, so Save can't turn it off again.
#[test]
fn a_computer_switch_left_alone_never_puts_back_an_older_value() {
    let (on, off) = (true, false);
    // Left alone: it follows the stored value.
    assert_eq!(computer_switch_follows(off, off, on, false), Some(on));
    // Changed here: the owner's value stays.
    assert_eq!(computer_switch_follows(on, off, off, false), None);
    // Off: always the stored value.
    assert_eq!(computer_switch_follows(on, off, off, true), Some(off));
    // The owner turned it on, then another app did too: that becomes
    // what the form was filled from, so one click turns it off again
    // and stays off.
    assert_eq!(computer_switch_follows(on, off, on, false), Some(on));
    assert_eq!(computer_switch_follows(off, on, on, false), None);
}

#[test]
fn the_computer_switch_says_why_it_is_off() {
    use crate::crew::{ServiceNotice, CREW_PROTOCOL};
    let current = Some(CREW_PROTOCOL);
    let claude = AgentProvider::Claude;
    assert_eq!(
        computer_switch_reason(AccessLevel::ReadOnly, claude, current, false),
        Some("Computer needs Ask first or Full access.")
    );
    assert_eq!(
        computer_switch_reason(AccessLevel::Full, AgentProvider::Codex, current, false),
        Some(NEEDS_CLAUDE)
    );
    assert_eq!(
        computer_switch_reason(AccessLevel::Full, claude, Some(2), false),
        Some(ServiceNotice::ServingOld.message())
    );
    // The reason the owner can fix in Settings comes first.
    assert_eq!(
        computer_switch_reason(AccessLevel::ReadOnly, claude, Some(2), true),
        Some("Computer needs Ask first or Full access.")
    );
    assert_eq!(
        computer_switch_reason(AccessLevel::Full, claude, current, false),
        None
    );
    assert_eq!(
        computer_switch_reason(AccessLevel::Ask, claude, current, false),
        None
    );
    assert_eq!(
        computer_switch_reason(AccessLevel::Ask, claude, None, false),
        None
    );
    // A system that runs no bruh browser comes last.
    assert_eq!(
        computer_switch_reason(AccessLevel::Ask, claude, current, true),
        Some(COMPUTER_UNSUPPORTED)
    );
    assert_eq!(
        computer_switch_reason(AccessLevel::Full, claude, Some(2), true),
        Some(ServiceNotice::ServingOld.message())
    );
}

#[test]
fn the_computer_switch_is_off_for_the_model_level_or_service_only() {
    use crate::crew::CREW_PROTOCOL;
    let current = Some(CREW_PROTOCOL);
    let claude = AgentProvider::Claude;
    assert!(!computer_switch_off(AccessLevel::Full, claude, current));
    assert!(computer_switch_off(AccessLevel::ReadOnly, claude, current));
    assert!(computer_switch_off(
        AccessLevel::Full,
        AgentProvider::Codex,
        current
    ));
    assert!(computer_switch_off(AccessLevel::Full, claude, Some(2)));
    assert!(
        computer_switch_off(AccessLevel::Full, claude, None),
        "an unknown service counts as not yet"
    );
}

#[test]
fn a_granted_login_fills_on_its_own_origin_without_asking() {
    use crate::vault::SecretField;
    use serde_json::json;
    let target = LoginTarget {
        login_id: "v1-a".into(),
        name: "Shop".into(),
        url: "https://shop.test/in".into(),
        origin: "https://shop.test".into(),
        fields: vec![SecretField::Username, SecretField::Password],
    };
    let fill = |field: &str| json!({"command": {"action": "fill", "selector": "#f", "secret": {"login_id": "v1-a", "field": field}}});
    let ask = access(AccessLevel::Ask, false, false);
    let claude = AgentProvider::Claude;
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &fill("password"),
            Some("https://shop.test/in"),
            Some(&target)
        ),
        Gate::Allow
    );
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &fill("password"),
            Some("https://evil.test/in"),
            Some(&target)
        ),
        Gate::Deny(LOGIN_WRONG_ORIGIN)
    );
    // Same host, another scheme or port: another origin.
    for page in ["http://shop.test/in", "https://shop.test:8443/in"] {
        assert_eq!(
            browser_gate(
                &ask,
                claude,
                true,
                &fill("password"),
                Some(page),
                Some(&target)
            ),
            Gate::Deny(LOGIN_WRONG_ORIGIN),
            "{page}"
        );
    }
    assert_eq!(
        browser_gate(&ask, claude, true, &fill("password"), None, Some(&target)),
        Gate::Deny(PAGE_UNKNOWN)
    );
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &fill("totp"),
            Some("https://shop.test/"),
            Some(&target)
        ),
        Gate::Deny(LOGIN_NO_FIELD)
    );
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &fill("password"),
            Some("https://shop.test/"),
            None
        ),
        Gate::Deny(LOGIN_NOT_GRANTED)
    );
    let other = LoginTarget {
        login_id: "v1-b".into(),
        ..target.clone()
    };
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &fill("password"),
            Some("https://shop.test/"),
            Some(&other)
        ),
        Gate::Deny(LOGIN_NOT_GRANTED)
    );
    // The forge rule doesn't apply to the fill.
    let github = LoginTarget {
        origin: "https://github.com".into(),
        ..target.clone()
    };
    assert_eq!(
        browser_gate(
            &access(AccessLevel::Full, false, false),
            claude,
            true,
            &fill("password"),
            Some("https://github.com/login"),
            Some(&github)
        ),
        Gate::Allow
    );
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            false,
            &fill("password"),
            Some("https://shop.test/"),
            Some(&target)
        ),
        Gate::Deny(COMPUTER_OFF_DENIAL)
    );
    // Codex bruhs and read only bruhs get nothing.
    assert_eq!(
        browser_gate(
            &ask,
            AgentProvider::Codex,
            true,
            &fill("password"),
            Some("https://shop.test/"),
            Some(&target)
        ),
        Gate::Deny(NEEDS_CLAUDE)
    );
    assert_eq!(
        browser_gate(
            &ask,
            AgentProvider::Codex,
            true,
            &json!({"command": {"action": "logins"}}),
            None,
            None
        ),
        Gate::Deny(NEEDS_CLAUDE)
    );
    assert_eq!(
        browser_gate(
            &access(AccessLevel::ReadOnly, false, false),
            claude,
            true,
            &fill("password"),
            Some("https://shop.test/"),
            Some(&target)
        ),
        Gate::Deny(NEEDS_ASK_OR_FULL)
    );
    // Text with a secret, or submit with text, never reaches the kind rules.
    let both = json!({"command": {"action": "fill", "selector": "#f", "text": "x",
            "secret": {"login_id": "v1-a", "field": "password"}}});
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &both,
            Some("https://shop.test/"),
            Some(&target)
        ),
        Gate::Deny(FILL_TEXT_OR_SECRET)
    );
    let submit =
        json!({"command": {"action": "fill", "selector": "#f", "text": "x", "submit": true}});
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &submit,
            Some("https://shop.test/"),
            Some(&target)
        ),
        Gate::Deny(SUBMIT_NEEDS_SECRET)
    );
    // A text fill keeps the input rules.
    let text = json!({"command": {"action": "fill", "selector": "#f", "text": "x"}});
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &text,
            Some("https://shop.test/"),
            Some(&target)
        ),
        Gate::Approve
    );
    assert_eq!(
        browser_gate(
            &ask,
            claude,
            true,
            &json!({"command": {"action": "logins"}}),
            None,
            None
        ),
        Gate::Allow
    );
    assert_eq!(approval_detail(BRUH_BROWSER_TOOL, &fill("password")), None);
    let mut on_shop = fill("password");
    on_shop["page_url"] = json!("https://shop.test/in");
    assert_eq!(
        approval_summary(BRUH_BROWSER_TOOL, &on_shop),
        "Fill #f from the vault on shop.test"
    );
    assert_eq!(
        approval_summary(BRUH_BROWSER_TOOL, &json!({"command": {"action": "logins"}})),
        "List vault logins"
    );
}

/// D10: a password goes only into a password field; a username into a
/// plain text kind; a code into text, tel, number or password.
#[test]
fn each_vault_field_takes_only_its_own_input_types() {
    assert_eq!(secret_input_types(SecretField::Password), ["password"]);
    assert_eq!(
        secret_input_types(SecretField::Username),
        ["text", "email", "tel", "search"]
    );
    assert_eq!(
        secret_input_types(SecretField::Totp),
        ["text", "tel", "number", "password"]
    );
    assert!(stays_out_of_addresses(SecretField::Password));
    assert!(stays_out_of_addresses(SecretField::Totp));
    assert!(!stays_out_of_addresses(SecretField::Username));
}

/// On a filled document a selector's match count can read the value
/// back: through an attribute the page mirrors it into, or a value
/// state. Only exact matches on attributes nobody mirrors a value into
/// stay; escapes, comments and anything that doesn't parse go.
#[test]
fn selectors_that_could_read_a_filled_value_are_named() {
    for probe in [
        r#"#p[value^="a"]"#,
        "#p:valid",
        "#p:INVALID",
        "#p:user-valid",
        "#p:user-invalid",
        "form:has(#p:placeholder-shown)",
        "#c:in-range",
        "#c:out-of-range",
        "#p:blank",
        "#p:autofill",
        "#p:-webkit-autofill",
        r"#p:v\61lid",
        "#p:/**/valid",
        "[value^=a]",
        "#p[value]",
        r#"#p[Value="x"]"#,
        "[data-value=x]",
        "[type^=p]",
        "[type~=p]",
        "[type$=d]",
        "[type*=s]",
        "[lang|=en]",
        "[x|value]",
        "[*|value=x]",
        "[aria-valuetext=a]",
        "[aria-valuenow=1]",
        "[title=x]",
        r#"[name="a]"]"#,
        r#"[name="a\"b"]"#,
        r#"[name="open"#,
        "[name=]",
        "[name=a b]",
        "[name=a x]",
        "[name",
        "input]",
        r#"#p"x"#,
        r#"[placeholder=":valid"]"#,
    ] {
        assert!(selector_reads_values(probe), "{probe}");
    }
    for plain in [
        "#p",
        "form .password > input",
        "input:nth-of-type(2)",
        "#validate",
        "input[type=password]",
        r#"input[name="password"]"#,
        "[name='Passwd']",
        "button[type=submit]",
        r#"[id="a:b"]"#,
        "[TYPE=password i]",
        r#"[ type = "email" s ]"#,
        "form[role=form] input[autocomplete=current-password]",
        r#"[aria-label="Sign in"][data-testid=login]"#,
        "label[for=user]",
        "[inputmode=numeric]",
        "input[placeholder]",
    ] {
        assert!(!selector_reads_values(plain), "{plain}");
    }
    assert!(!SELECTOR_AFTER_FILL.is_empty() && !FILL_GET_FORM.is_empty());
}

#[test]
fn the_unknown_action_reply_names_every_bruh_action() {
    for action in crate::local_tools::BRUH_BROWSER_ACTIONS {
        assert!(UNKNOWN_BROWSER_ACTION.contains(action), "{action}");
    }
}

#[test]
fn app_copy_has_no_dashes_bullets_or_middle_dots() {
    for copy in [
        COMPUTER_HINT,
        LIVE_VIEW_HINT,
        COMPUTERS_FULL,
        TURN_ON_IN_SETTINGS,
        TAKE_CONTROL_FIRST,
        USE_THE_WINDOW,
    ] {
        assert!(
            !copy.contains(['–', '—', '•', '·']) && !copy.contains(" - "),
            "{copy}"
        );
    }
}
