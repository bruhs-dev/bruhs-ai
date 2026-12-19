use super::*;

/// The preamble with no app or mail tools, as p1 to p4 wrote it.
fn preamble(
    name: &str,
    access: &BruhAccess,
    level: AccessLevel,
    computer: bool,
    vault_logins: bool,
    vault_keys: &[String],
) -> String {
    let tools = PreambleTools {
        computer,
        vault_logins,
        vault_keys,
        apps: &[],
        mail: &[],
    };
    run_preamble(name, access, level, &tools)
}

use crate::crew::{BRUH_SEND_RULE, MAIL_BODY_MAX_BYTES};
use serde_json::json;

fn full(can_deliver: bool) -> BruhAccess {
    BruhAccess {
        level: AccessLevel::Full,
        can_deliver,
        ..Default::default()
    }
}

#[test]
fn the_gate_table_follows_the_spec() {
    let ask = BruhAccess {
        level: AccessLevel::Ask,
        ..Default::default()
    };
    assert_eq!(
        gate(&ask, AccessLevel::Ask, GatedAction::Write),
        Gate::Approve
    );
    assert_eq!(
        gate(&full(false), AccessLevel::Full, GatedAction::Write),
        Gate::Allow
    );
    assert_eq!(
        gate(
            &BruhAccess::default(),
            AccessLevel::ReadOnly,
            GatedAction::Write
        ),
        Gate::Deny(READ_ONLY_DENIAL)
    );
    assert_eq!(
        gate(&full(false), AccessLevel::Full, GatedAction::Delivery),
        Gate::Deny(DELIVERY_DENIAL)
    );
    assert_eq!(
        gate(&full(true), AccessLevel::Full, GatedAction::Delivery),
        Gate::Allow
    );
    let ask_deliver = BruhAccess {
        can_deliver: true,
        ..ask
    };
    assert_eq!(
        gate(&ask_deliver, AccessLevel::Ask, GatedAction::Delivery),
        Gate::Deny(DELIVERY_DENIAL)
    );
    assert_eq!(
        gate(&full(false), AccessLevel::Full, GatedAction::SendAsOwner),
        Gate::Approve
    );
    let send = BruhAccess {
        send_as_me: true,
        ..full(false)
    };
    assert_eq!(
        gate(&send, AccessLevel::Full, GatedAction::SendAsOwner),
        Gate::Allow
    );
    assert_eq!(
        gate(
            &BruhAccess {
                send_as_me: true,
                ..ask
            },
            AccessLevel::Ask,
            GatedAction::SendAsOwner
        ),
        Gate::Approve
    );
    assert_eq!(
        gate(
            &BruhAccess::default(),
            AccessLevel::ReadOnly,
            GatedAction::SendAsOwner
        ),
        Gate::Deny(READ_ONLY_DENIAL)
    );
    assert_eq!(
        gate(
            &BruhAccess::default(),
            AccessLevel::ReadOnly,
            GatedAction::Read
        ),
        Gate::Allow
    );
    // The effective level, not the stored one, decides.
    assert_eq!(
        gate(&full(true), AccessLevel::ReadOnly, GatedAction::Write),
        Gate::Deny(READ_ONLY_DENIAL)
    );
    assert_eq!(
        gate(&full(true), AccessLevel::ReadOnly, GatedAction::Delivery),
        Gate::Deny(DELIVERY_DENIAL)
    );
}

#[test]
fn codex_runs_an_ask_bruh_read_only() {
    assert_eq!(
        effective_level(AccessLevel::Ask, AgentProvider::Codex),
        AccessLevel::ReadOnly
    );
    assert_eq!(
        effective_level(AccessLevel::Full, AgentProvider::Codex),
        AccessLevel::Full
    );
    assert_eq!(
        effective_level(AccessLevel::Full, AgentProvider::Grok),
        AccessLevel::ReadOnly
    );
    assert_eq!(
        effective_level(AccessLevel::Ask, AgentProvider::Claude),
        AccessLevel::Ask
    );
    assert!(level_unavailable(AccessLevel::Ask, AgentProvider::Codex).is_some());
    assert_eq!(
        level_unavailable(AccessLevel::Ask, AgentProvider::Claude),
        None
    );
    assert_eq!(
        level_unavailable(AccessLevel::Full, AgentProvider::Codex),
        None
    );
    assert_eq!(
        level_unavailable(AccessLevel::Full, AgentProvider::OpenCode),
        Some("Only Claude and Codex bruhs can do more than read.")
    );
    assert_eq!(
        level_unavailable(AccessLevel::ReadOnly, AgentProvider::Cursor),
        None
    );
    let input = serde_json::json!({"file_path": "/w/x"});
    let ask = BruhAccess {
        level: AccessLevel::Ask,
        ..Default::default()
    };
    assert_eq!(
        permission_gate(&ask, AgentProvider::Codex, "Edit", &input, "/w", true),
        Gate::Deny(READ_ONLY_DENIAL)
    );
}

#[test]
fn writes_outside_the_working_folder_always_ask() {
    let input = serde_json::json!({"file_path": "/work/bruh/notes.md"});
    assert_eq!(
        permission_gate(
            &full(false),
            AgentProvider::Claude,
            "Edit",
            &input,
            "/work/bruh",
            false
        ),
        Gate::Allow
    );
    for path in [
        "/etc/hosts",
        "/work/bruh/../other/x",
        "/work/bruh-evil/x",
        "notes.md",
    ] {
        let input = serde_json::json!({"file_path": path});
        assert_eq!(
            permission_gate(
                &full(false),
                AgentProvider::Claude,
                "Write",
                &input,
                "/work/bruh",
                true
            ),
            Gate::Approve,
            "{path}"
        );
    }
    let notebook = serde_json::json!({"notebook_path": "/work/bruh/./a.ipynb"});
    assert_eq!(
        permission_gate(
            &full(false),
            AgentProvider::Claude,
            "NotebookEdit",
            &notebook,
            "/work/bruh/",
            false
        ),
        Gate::Allow
    );
    assert_eq!(
        permission_gate(
            &full(true),
            AgentProvider::Claude,
            "mcp__x__y",
            &serde_json::json!({}),
            "/work/bruh",
            true
        ),
        Gate::Deny(APP_TOOL_DENIAL)
    );
    assert_eq!(
        permission_gate(
            &BruhAccess::default(),
            AgentProvider::Claude,
            "mcp__x__y",
            &serde_json::json!({}),
            "/work/bruh",
            true
        ),
        Gate::Deny(READ_ONLY_DENIAL)
    );
    assert_eq!(
        permission_gate(
            &BruhAccess::default(),
            AgentProvider::Claude,
            "Edit",
            &input,
            "/work/bruh",
            true
        ),
        Gate::Deny(READ_ONLY_DENIAL)
    );
    assert_eq!(
        permission_gate(
            &full(true),
            AgentProvider::Claude,
            "WebFetch",
            &serde_json::json!({}),
            "/work/bruh",
            true
        ),
        Gate::Approve
    );
}

#[test]
fn inside_folder_is_lexical_and_strict() {
    assert!(inside_folder("/a/b/c", "/a/b"));
    assert!(inside_folder("/a//b/./c", "/a/b/"));
    assert!(inside_folder("/a/b", "/a/b"));
    assert!(!inside_folder("/a/bc", "/a/b"));
    assert!(!inside_folder("/a/b/../c", "/a/b"));
    assert!(!inside_folder("/a/b/c", "/a/../a/b"));
    assert!(!inside_folder("b/c", "/a"));
    assert!(!inside_folder("/a/b", "a"));
    assert!(!inside_folder("/a/b", ""));
    assert!(!inside_folder("/a/b", "/"));
}

#[test]
fn reads_are_allowed_at_every_level() {
    let ask = BruhAccess {
        level: AccessLevel::Ask,
        ..Default::default()
    };
    let input = serde_json::json!({"file_path": "/etc/hosts", "pattern": "x"});
    for access in [BruhAccess::default(), ask, full(false)] {
        for tool in ["Read", "Grep", "Glob", "LS"] {
            for provider in [
                AgentProvider::Claude,
                AgentProvider::Codex,
                AgentProvider::Grok,
            ] {
                assert_eq!(
                    permission_gate(&access, provider, tool, &input, "/w", false),
                    Gate::Allow,
                    "{tool} {:?} {provider:?}",
                    access.level
                );
            }
        }
    }
}

#[test]
fn full_bash_asks_unless_the_shell_is_confined() {
    let input = serde_json::json!({"command": "cargo test"});
    assert_eq!(
        permission_gate(
            &full(false),
            AgentProvider::Claude,
            "Bash",
            &input,
            "/w",
            true
        ),
        Gate::Allow
    );
    assert_eq!(
        permission_gate(
            &full(false),
            AgentProvider::Claude,
            "Bash",
            &input,
            "/w",
            false
        ),
        Gate::Approve
    );
    let ask = BruhAccess {
        level: AccessLevel::Ask,
        ..Default::default()
    };
    assert_eq!(
        permission_gate(&ask, AgentProvider::Claude, "Bash", &input, "/w", true),
        Gate::Approve
    );
    assert_eq!(
        permission_gate(
            &BruhAccess::default(),
            AgentProvider::Claude,
            "Bash",
            &input,
            "/w",
            true
        ),
        Gate::Deny(READ_ONLY_DENIAL)
    );
}

#[test]
fn forge_commands_ask_even_at_full_with_can_deliver() {
    let gate = |access: &BruhAccess, command: &str| {
        permission_gate(
            access,
            AgentProvider::Claude,
            "Bash",
            &serde_json::json!({"command": command}),
            "/w",
            true,
        )
    };
    for command in [
        "gh issue comment 3 --body hi",
        "gh api -X POST repos/a/b/issues",
        "cargo test && gh pr comment 4 -b ok",
        "sudo /usr/bin/gh release create v1",
        "sh -c 'gh issue create'",
        "glab issue note 2 -m hi",
        "curl -X POST https://api.github.com/repos/a/b/issues",
        "wget --post-data=x https://GitLab.com/api/v4/projects",
        "git -c alias.x='!gh issue comment 3 -b hi' x",
        "git -c alias.y='!curl -X POST https://api.github.com/x' y",
        "git -c 'alias.z=!sh post.sh' z",
        "git config alias.p '!gh api -X POST x' && git p",
    ] {
        assert!(is_forge_command(command), "{command}");
        assert_eq!(gate(&full(true), command), Gate::Approve, "{command}");
        assert_eq!(gate(&full(false), command), Gate::Approve, "{command}");
    }
    let send_as_me = BruhAccess {
        send_as_me: true,
        ..full(true)
    };
    assert_eq!(gate(&send_as_me, "gh issue comment 3 -b hi"), Gate::Allow);
    // Delivery itself follows Can deliver; git over a forge URL is not a forge command.
    for command in [
        "git push",
        "gh pr create --fill",
        "git clone https://github.com/a/b",
        "git -C repo status",
        "cargo test",
        "echo github",
    ] {
        assert!(!is_forge_command(command), "{command}");
        assert_eq!(gate(&full(true), command), Gate::Allow, "{command}");
    }
    assert_eq!(
        gate(&BruhAccess::default(), "gh issue list"),
        Gate::Deny(READ_ONLY_DENIAL)
    );
}

#[test]
fn the_send_as_me_hint_names_the_forges_without_dashes() {
    assert!(SEND_AS_ME_HINT.contains("GitHub") && SEND_AS_ME_HINT.contains("Full access"));
    assert!(SEND_AS_ME_HINT.contains("sends email, posts through your plugins"));
    assert!(!SEND_AS_ME_HINT.contains(['–', '—', '•', '·']) && !SEND_AS_ME_HINT.contains(" - "));
}

/// WebFetch of this computer is denied at every level with the same
/// reason, like the browser; another site still asks first.
#[test]
fn web_fetch_never_reaches_this_computer() {
    let levels = [
        BruhAccess::default(),
        BruhAccess {
            level: AccessLevel::Ask,
            ..BruhAccess::default()
        },
        full(true),
        full(false),
    ];
    let fetch = |access: &BruhAccess, url: &str| {
        permission_gate(
            access,
            AgentProvider::Claude,
            "WebFetch",
            &serde_json::json!({"url": url, "prompt": "Read it"}),
            "/w",
            true,
        )
    };
    for url in [
        "http://127.0.0.1:3001/api/reactive/agents/a/computer",
        "https://bruhs.localhost/api/reactive/agents/a/computer",
        "http://[::1]/",
        "http://0x7f000001/",
        "http://localhost:8080",
        "https://user@127.0.0.1/x",
    ] {
        assert!(is_local_url(url), "{url}");
        for access in &levels {
            assert_eq!(
                fetch(access, url),
                Gate::Deny(LOCAL_HOST_DENIAL),
                "{url} {:?}",
                access.level
            );
        }
    }
    assert!(!is_local_url("https://example.com/localhost"));
    let host = |tool: &str, input: serde_json::Value| network_host(tool, &input);
    assert_eq!(
        host(
            "WebFetch",
            serde_json::json!({"url": "https://Api.Example.com:8443/x"})
        )
        .as_deref(),
        Some("api.example.com")
    );
    assert_eq!(
        host(
            "SandboxNetworkAccess",
            serde_json::json!({"host": "[::1]:3001"})
        )
        .as_deref(),
        Some("::1")
    );
    assert_eq!(
        host(
            "SandboxNetworkAccess",
            serde_json::json!({"host": "cdn.example"})
        )
        .as_deref(),
        Some("cdn.example")
    );
    assert_eq!(host("Bash", serde_json::json!({"command": "curl x"})), None);
    assert_eq!(fetch(&full(true), "https://example.com/"), Gate::Approve);
}

#[test]
fn this_computer_is_never_reachable() {
    for host in [
        "localhost",
        "LOCALHOST.",
        "bruhs.localhost",
        "localhost:3001",
        "127.0.0.1",
        "127.8.9.10",
        "127.1",
        "2130706433",
        "0x7f000001",
        "0177.0.0.1",
        "0.0.0.0",
        "0",
        "::1",
        "[::1]",
        "[::1]:3001",
        "::",
        "::ffff:127.0.0.1",
        "127.0.0.1:3001",
    ] {
        assert!(is_local_host(host), "{host}");
        for access in [full(true), full(false)] {
            assert_eq!(
                permission_gate(
                    &access,
                    AgentProvider::Claude,
                    "SandboxNetworkAccess",
                    &serde_json::json!({"host": host}),
                    "/w",
                    true,
                ),
                Gate::Deny(LOCAL_HOST_DENIAL),
                "{host}"
            );
        }
    }
    for host in [
        "example.com",
        "localhost.example.com",
        "128.0.0.1",
        "10.0.0.1",
        "1.2.3.4",
        "::2",
        "github.com",
        "0x7f.example",
    ] {
        assert!(!is_local_host(host), "{host}");
    }
    assert_eq!(
        permission_gate(
            &full(false),
            AgentProvider::Claude,
            "SandboxNetworkAccess",
            &serde_json::json!({"host": "example.com"}),
            "/w",
            true,
        ),
        Gate::Approve
    );
}

#[test]
fn chained_delivery_commands_are_still_delivery() {
    for command in [
        "git push origin main",
        "cd repo && git push",
        "FOO=1 gh pr merge 3",
        "make; glab mr create",
        "cargo test\ngit push",
        "make & git push",
        "echo $(git push)",
        "git -C repo push",
        "  gh pr create --fill",
    ] {
        assert!(is_delivery_command(command), "{command}");
        let input = serde_json::json!({"command": command});
        for confined in [true, false] {
            assert_eq!(
                permission_gate(
                    &full(false),
                    AgentProvider::Claude,
                    "Bash",
                    &input,
                    "/w",
                    confined
                ),
                Gate::Deny(DELIVERY_DENIAL)
            );
        }
    }
    for command in [
        "git status && cargo test",
        "echo git push",
        "gh pr view 3",
        "git pushd",
        "",
    ] {
        assert!(!is_delivery_command(command), "{command}");
    }
    let push = serde_json::json!({"command": "git push"});
    assert_eq!(
        permission_gate(
            &full(true),
            AgentProvider::Claude,
            "Bash",
            &push,
            "/w",
            true
        ),
        Gate::Allow
    );
    // Delivery allowed still needs a confined shell for the rest of the line.
    for command in ["git push", "rm -rf ~/x && git push"] {
        let input = serde_json::json!({"command": command});
        assert_eq!(
            permission_gate(
                &full(true),
                AgentProvider::Claude,
                "Bash",
                &input,
                "/w",
                false
            ),
            Gate::Approve,
            "{command}"
        );
    }
    let ask_deliver = BruhAccess {
        level: AccessLevel::Ask,
        can_deliver: true,
        ..Default::default()
    };
    assert_eq!(
        permission_gate(
            &ask_deliver,
            AgentProvider::Claude,
            "Bash",
            &push,
            "/w",
            true
        ),
        Gate::Deny(DELIVERY_DENIAL)
    );
    assert_eq!(
        claude_deny_rules(&full(true), AccessLevel::Full),
        VAULT_DENY_RULES.to_vec()
    );
    assert_eq!(
        claude_deny_rules(&full(false), AccessLevel::Full),
        [DELIVERY_DENY_RULES.as_slice(), VAULT_DENY_RULES.as_slice()].concat()
    );
}

#[test]
fn a_command_summary_never_hides_lines_silently() {
    let summary =
        |command: &str| approval_summary("Bash", &serde_json::json!({"command": command}));
    assert_eq!(summary("cargo test"), "Run cargo test");
    assert_eq!(summary("\n  \ncargo test\n"), "Run cargo test");
    assert_eq!(summary("cd x\n\nrm -rf y"), "Run cd x (+1 more line)");
    assert_eq!(summary("a\nb\nc\n"), "Run a (+2 more lines)");
    let long = summary(&format!("{}\nrm -rf /", "x".repeat(400)));
    assert!(long.ends_with("… (+1 more line)"), "{long}");
}

#[test]
fn approval_details_hold_the_whole_call_up_to_4_kb() {
    let detail = |tool: &str, input: serde_json::Value| approval_detail(tool, &input);
    assert_eq!(
        detail("Bash", serde_json::json!({"command": "cargo test"})),
        None
    );
    assert_eq!(
        detail("Bash", serde_json::json!({"command": "cd x\nrm -rf y"})).as_deref(),
        Some("cd x\nrm -rf y")
    );
    assert_eq!(
        detail("SandboxNetworkAccess", serde_json::json!({"host": "a.com"})),
        None
    );
    assert_eq!(
        detail(
            "Write",
            serde_json::json!({"file_path": "/w/a", "content": "hi"})
        )
        .as_deref(),
        Some("hi")
    );
    assert_eq!(
        detail(
            "Edit",
            serde_json::json!({"file_path": "/w/a", "old_string": "a", "new_string": "b"})
        )
        .as_deref(),
        Some("Replace:\na\nWith:\nb")
    );
    assert_eq!(detail("WebFetch", serde_json::json!({})), None);
    assert_eq!(
        detail("WebFetch", serde_json::json!({"url": "https://a.com"})).as_deref(),
        Some("{\n  \"url\": \"https://a.com\"\n}")
    );
    let huge = format!("é{}", "x".repeat(10_000));
    let cut = detail("Write", serde_json::json!({"content": huge})).unwrap();
    assert!(cut.ends_with(DETAIL_CUT_NOTE));
    assert!(cut.len() <= DETAIL_MAX_BYTES + DETAIL_CUT_NOTE.len() + 2);
    assert!(cut.starts_with('é'));
}

#[test]
fn approvals_have_short_summaries_and_stable_fingerprints() {
    let input = serde_json::json!({"command": "cargo test\nsecond line"});
    assert_eq!(
        approval_summary("Bash", &input),
        "Run cargo test (+1 more line)"
    );
    assert_eq!(
        approval_summary("Edit", &serde_json::json!({"file_path": "/w/a.rs"})),
        "Edit /w/a.rs"
    );
    assert_eq!(
        approval_summary("Write", &serde_json::json!({"file_path": "/w/a.rs"})),
        "Write /w/a.rs"
    );
    assert_eq!(
        approval_summary("WebFetch", &serde_json::json!({})),
        "WebFetch"
    );
    assert_eq!(
        approval_summary(
            "WebFetch",
            &serde_json::json!({"url": "https://example.com/a", "prompt": "Summarize"})
        ),
        "Fetch https://example.com/a"
    );
    assert_eq!(
        approval_summary(
            "SandboxNetworkAccess",
            &serde_json::json!({"host": "example.com"})
        ),
        "Reach example.com"
    );
    assert_eq!(
        approval_fingerprint("Bash", &input),
        approval_fingerprint("Bash", &input.clone())
    );
    assert_ne!(
        approval_fingerprint("Bash", &input),
        approval_fingerprint("Bash", &serde_json::json!({"command": "ls"}))
    );
    assert_ne!(
        approval_fingerprint("Bash", &input),
        approval_fingerprint("Write", &input)
    );
    let fingerprint = approval_fingerprint("Bash", &input);
    assert_eq!(fingerprint.len(), 64);
    assert!(fingerprint
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    let long = approval_summary("Edit", &serde_json::json!({"file_path": "x".repeat(400)}));
    assert_eq!(long.chars().count(), 200);
    assert!(long.ends_with('…'));
}

#[test]
fn the_preamble_names_the_bruh_and_its_access() {
    let text = preamble("Penny", &full(false), AccessLevel::Full, false, false, &[]);
    assert!(text.starts_with("Your name is Penny."));
    assert!(
        text.contains("without asking")
            && text.contains("Never push, merge or open pull requests.")
    );
    assert!(
        !preamble("Penny", &full(true), AccessLevel::Full, false, false, &[])
            .contains("Never push")
    );
    assert_eq!(
            preamble("Penny", &BruhAccess::default(), AccessLevel::ReadOnly, false, false, &[]),
            "Your name is Penny.\n\
             Access: read only. You can read files in your working folder but change nothing. Produce a reviewable answer or draft.\n\
             Never push, merge or open pull requests.\n\
             Never send messages in the owner's name."
        );
    let ask = preamble(
        "Penny",
        &BruhAccess {
            level: AccessLevel::Ask,
            can_deliver: true,
            ..Default::default()
        },
        AccessLevel::Ask,
        false,
        false,
        &[],
    );
    assert!(ask.contains("Access: ask first.") && ask.contains("Never push"));
    assert!(
        preamble("Penny", &full(true), AccessLevel::Full, false, false, &[])
            .ends_with("Never send messages in the owner's name.")
    );
}

#[test]
fn local_addresses_include_mapped_and_unspecified_forms() {
    for ip in [
        "127.0.0.1",
        "::1",
        "0.0.0.0",
        "::",
        "::ffff:127.0.0.1",
        "0.1.2.3",
    ] {
        assert!(is_local_ip(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["10.0.0.1", "192.168.1.2", "8.8.8.8", "2001:db8::1"] {
        assert!(!is_local_ip(ip.parse().unwrap()), "{ip}");
    }
}

#[test]
fn the_run_preamble_mentions_the_browser_only_when_on() {
    let full = BruhAccess {
        level: AccessLevel::Full,
        ..Default::default()
    };
    let on = preamble("Ada", &full, AccessLevel::Full, true, false, &[]);
    assert!(on.contains("the local_browser tool"));
    let lines: Vec<&str> = on.lines().collect();
    assert!(lines[1].starts_with("Access: full."), "{on}");
    assert_eq!(
            lines[2],
            "You have your own browser, the local_browser tool. It keeps its logins between runs. If the owner takes control, your next step waits until they hand it back."
        );
    assert!(
        !preamble("Ada", &full, AccessLevel::Full, false, false, &[]).contains("local_browser")
    );
}

#[test]
fn raising_access_is_any_step_up() {
    let at = |level, send_as_me, can_deliver| BruhAccess {
        level,
        send_as_me,
        can_deliver,
    };
    let ask = at(AccessLevel::Ask, false, false);
    for new in [
        at(AccessLevel::Full, false, false),
        at(AccessLevel::Ask, true, false),
        at(AccessLevel::Ask, false, true),
        at(AccessLevel::ReadOnly, true, false),
    ] {
        assert!(raises_access(&ask, &new), "{new:?}");
    }
    for new in [
        ask.clone(),
        at(AccessLevel::ReadOnly, false, false),
        BruhAccess::default(),
    ] {
        assert!(!raises_access(&ask, &new), "{new:?}");
    }
    let full = at(AccessLevel::Full, true, true);
    assert!(!raises_access(&full, &at(AccessLevel::Ask, false, true)));
    assert!(!raises_access(&full, &full));
}

#[test]
fn other_pages_lock_owner_cards_only() {
    let card = |tool: &str| super::super::ApprovalRequest {
        tool: tool.into(),
        summary: String::new(),
        fingerprint: String::new(),
        state: super::super::ApprovalState::default(),
        detail: None,
    };
    for tool in [BRUH_SECRET_TOOL, APP_REQUEST_TOOL, SEND_MAIL_TOOL] {
        assert!(locks_card(true, Some(&card(tool))), "{tool}");
        assert!(!locks_card(false, Some(&card(tool))), "{tool}");
    }
    assert!(!locks_card(true, Some(&card("Bash"))));
    assert!(!locks_card(true, None));
}

/// Fix wave B item 1: a page on another address locks only what would
/// raise the stored bruh, never what the form shows now; the owner's
/// own app locks nothing.
#[test]
fn other_pages_lock_only_the_controls_that_raise() {
    use AccessLevel::{Ask, Full, ReadOnly};
    let ask = BruhAccess {
        level: Ask,
        send_as_me: true,
        can_deliver: false,
    };
    let locks = RaiseLocks::new(true, &ask, false);
    assert!(locks.any());
    assert_eq!(
        [ReadOnly, Ask, Full].map(|level| locks.level(level, Ask)),
        [false, false, true]
    );
    // An unsaved raise the form shows can be taken back.
    assert!(!locks.level(Full, Full) && !locks.level(Ask, Full));
    // Send as me is stored on, so turning it off and back stays open.
    assert!(!locks.send_as_me(false) && !locks.send_as_me(true));
    assert!(locks.can_deliver(false) && !locks.can_deliver(true));
    assert!(locks.computer(false) && !locks.computer(true));
    assert!(!RaiseLocks::new(true, &ask, true).computer(false));

    let owner = RaiseLocks::new(false, &BruhAccess::default(), false);
    assert!(!owner.any());
    assert!(
        !owner.level(Full, ReadOnly)
            && !owner.send_as_me(false)
            && !owner.can_deliver(false)
            && !owner.computer(false)
    );
}

/// Final review A1 I3: the browser's input is a write, never a card, so
/// a Computer bruh is told never to send from it whatever its send line
/// says, Send as me and app grants included.
#[test]
fn a_computer_bruh_never_sends_from_its_browser() {
    let apps = ["Stripe".to_string()];
    let boxes = ["me@x.test".to_string()];
    for (level, send_as_me) in [
        (AccessLevel::Full, true),
        (AccessLevel::Full, false),
        (AccessLevel::Ask, false),
        (AccessLevel::ReadOnly, false),
    ] {
        let access = BruhAccess {
            level,
            send_as_me,
            can_deliver: true,
        };
        for (granted, mail) in [(&apps[..], &boxes[..]), (&[][..], &[][..])] {
            let with = |computer| {
                run_preamble(
                    "Pix",
                    &access,
                    level,
                    &PreambleTools {
                        computer,
                        vault_logins: true,
                        vault_keys: &[],
                        apps: granted,
                        mail,
                    },
                )
            };
            let on = with(true);
            assert!(on.contains(BROWSER_NEVER_SEND_PREAMBLE), "{on}");
            assert!(!with(false).contains("from your browser"), "{level:?}");
        }
    }
}

#[test]
fn the_preamble_mentions_vault_logins_only_when_usable() {
    let full = BruhAccess {
        level: AccessLevel::Full,
        ..Default::default()
    };
    let on = preamble("Ada", &full, AccessLevel::Full, true, true, &[]);
    assert!(on.contains("You never see the values."), "{on}");
    assert!(on.contains(VAULT_PREAMBLE), "{on}");
    // Ruling A2 I1: submit only in a sign-in form the bruh didn't type
    // in; Enter otherwise goes through `key`.
    assert!(VAULT_PREAMBLE.contains("sign-in form"), "{VAULT_PREAMBLE}");
    assert!(VAULT_PREAMBLE.contains("`key`"), "{VAULT_PREAMBLE}");
    assert!(
        !VAULT_PREAMBLE.contains("presses Enter"),
        "{VAULT_PREAMBLE}"
    );
    assert!(!preamble("Ada", &full, AccessLevel::Full, true, false, &[]).contains("vault"));
    assert!(!preamble("Ada", &full, AccessLevel::Full, false, true, &[]).contains("vault"));
}

#[test]
fn the_vault_key_tool_passes_the_gate_and_its_card_shows_the_command() {
    let none = serde_json::json!({});
    for (access, level) in [
        (full(false), AccessLevel::Full),
        (full(false), AccessLevel::Ask),
    ] {
        let access = BruhAccess { level, ..access };
        assert_eq!(
            permission_gate(
                &access,
                AgentProvider::Claude,
                BRUH_SECRET_TOOL,
                &none,
                "/w",
                false
            ),
            Gate::Allow,
            "{level:?}"
        );
        assert_eq!(
            permission_gate(
                &access,
                AgentProvider::Claude,
                "mcp__bruhs_secrets__request_connection",
                &none,
                "/w",
                false
            ),
            Gate::Deny(APP_TOOL_DENIAL),
            "{level:?}"
        );
    }
    // Read only, and every runtime but Claude, gets no vault key.
    assert_eq!(
        permission_gate(
            &BruhAccess::default(),
            AgentProvider::Claude,
            BRUH_SECRET_TOOL,
            &none,
            "/w",
            false
        ),
        Gate::Deny(READ_ONLY_DENIAL)
    );
    assert_eq!(
        permission_gate(
            &full(false),
            AgentProvider::Codex,
            BRUH_SECRET_TOOL,
            &none,
            "/w",
            false
        ),
        Gate::Deny(APP_TOOL_DENIAL)
    );

    // The card names the variable that gets the key and the folder the
    // command runs in (ruling V Task 11 I2), and says it runs as the
    // owner (I3).
    let call = serde_json::json!({
        "name": "K", "reason": "Ship it.", "env_var": "CARGO_TARGET_DIR",
        "command": ["cargo", "build"], "cwd": "/work/pix",
    });
    assert_eq!(
        approval_summary(BRUH_SECRET_TOOL, &call),
        "Use K as $CARGO_TARGET_DIR in /work/pix: cargo build"
    );
    assert_eq!(
            approval_detail(BRUH_SECRET_TOOL, &call).as_deref(),
            Some(
                "Runs as you, outside the bruh's sandbox. A script the bruh can edit can do anything you can.\n\n\
                 Folder: /work/pix\nVariable: $CARGO_TARGET_DIR\nCommand:\ncargo\nbuild"
            )
        );
    assert!(vault_key_card_fits(&call));
    // A line break or control character in an argument can't hide the
    // rest of the command on the card.
    let tricky = serde_json::json!({
        "name": "K\u{1b}", "env_var": "K", "cwd": "/w",
        "command": ["sh", "-c", "true\nrm -rf /"],
    });
    assert_eq!(
        approval_summary(BRUH_SECRET_TOOL, &tricky),
        "Use K\\u{1b} as $K in /w: sh -c true (+1 more line)"
    );
    assert!(approval_detail(BRUH_SECRET_TOOL, &tricky)
        .unwrap()
        .ends_with("Command:\nsh\n-c\ntrue\\nrm -rf /"));
    // A command too long to show whole is refused, never cut.
    let long = serde_json::json!({
        "name": "K", "env_var": "K", "cwd": "/w",
        "command": ["echo", "x".repeat(DETAIL_MAX_BYTES)],
    });
    assert!(!vault_key_card_fits(&long));
    assert!(!vault_key_card_fits(
        &serde_json::json!({"command": ["true"]})
    ));
}

#[test]
fn the_preamble_names_vault_keys_only_when_offered() {
    let full = BruhAccess {
        level: AccessLevel::Full,
        ..Default::default()
    };
    let keys = ["API_KEY".to_owned(), "DEPLOY_KEY".to_owned()];
    let on = preamble("Ada", &full, AccessLevel::Full, false, false, &keys);
    assert!(
        on.contains(&format!(
            "Vault keys you may use: API_KEY, DEPLOY_KEY. {SECRET_PREAMBLE}"
        )),
        "{on}"
    );
    // 19b, final review A1 M1: Bruhs asks for each use as the call is
    // made, so the bruh doesn't ask in chat first.
    assert_eq!(
            SECRET_PREAMBLE,
            "For a command that needs one, call request_secret with the key's name. Bruhs asks the owner for each use as you make the call; don't ask in chat first."
        );
    assert!(
        !preamble("Ada", &full, AccessLevel::Full, false, false, &[]).contains("request_secret")
    );
}

/// A program word of many stars can't stall the gate: the glob match
/// is iterative, not a search over every split.
#[test]
fn a_word_of_many_stars_is_checked_quickly() {
    let started = std::time::Instant::now();
    for stars in [40, 200, 5000] {
        let word = format!("{}x", "*".repeat(stars));
        assert!(!is_vault_command(&word), "{stars}");
        assert!(is_vault_command(
            &format!("{}y", "*".repeat(stars)).replace('y', "op")
        ));
    }
    assert!(glob_matches(b"s*c?r[iI]t*", b"security"));
    assert!(!glob_matches(b"s*c?r[iI]t*x", b"security"));
    assert!(glob_matches(b"*", b"op") && !glob_matches(b"o", b"op"));
    // Ruling A2 M1: a `[` with no `]` after it never scans the rest.
    let brackets = "[".repeat(200_000);
    assert!(!is_vault_command(&brackets));
    assert!(!glob_matches(brackets.as_bytes(), b"op"));
    assert!(glob_matches(b"[[o]p", b"op") && !glob_matches(b"[o", b"op"));
    // Rereview M4: a `]` first in a class is one of its members.
    for word in ["[]s]ecurity", "[!]x]ecurity", "[^]x]ecurity", "o[]]"] {
        let name: &[u8] = if word.ends_with("ecurity") {
            b"security"
        } else {
            b"op"
        };
        assert!(glob_matches(word.as_bytes(), name), "{word}");
    }
    assert!(!glob_matches(b"[]s]ecurity", b"s]ecurity"));
    assert!(glob_matches(b"[]ecurity", b"[]ecurity"));
    let classes = "[]".repeat(100_000);
    assert!(!is_vault_command(&classes));
    // About 30 ms in a debug build. The bound leaves room for a loaded
    // gate; a quadratic scan of 200,000 brackets or a backtracking
    // star search would take minutes.
    let elapsed = started.elapsed();
    assert!(elapsed < std::time::Duration::from_secs(2), "{elapsed:?}");
}

#[test]
fn vault_commands_and_folders_are_refused_at_every_level() {
    let deep = format!("{}ls", "$(".repeat(40));
    let refused = [
        "security find-generic-password -s bruhs-ai-secrets -w",
        "/usr/bin/security dump-keychain",
        "/usr/bin/[]s]ecurity dump-keychain",
        "[]o]p read op://v/i/f",
        "sh -c \"op read op://P/I/password\"",
        "FOO=1 env op item get x",
        "ls && sudo security export",
        // Wrappers, quoting, substitution and pipelines.
        "env -i PATH=/usr/bin security list-keychains",
        "sudo -u root -E /usr/bin/security find-internet-password",
        "command security dump-keychain",
        "exec op read op://P/I/password",
        "nohup op signin",
        "time nice -n 5 security find-generic-password",
        "echo x | xargs -n 1 op read",
        "printf x | xargs op read",
        "bash -c 'cd /tmp && security dump-keychain'",
        "zsh -lc \"op whoami\"",
        "'security' dump-keychain",
        "\"/usr/bin/security\" dump-keychain",
        "s\"ecur\"ity dump-keychain",
        "\\op read x",
        "SECURITY dump-keychain",
        "echo $(security find-generic-password -w)",
        "x=`op read op://P/I/password`",
        "cat <(op read op://P/I/password)",
        "op read x | pbcopy",
        "cat file | /opt/homebrew/bin/op inject",
        "timeout 5 security dump-keychain",
        "if security dump-keychain; then echo y; fi",
        "! op whoami",
        "eval \"op read x\"",
        "/usr/bin/secur* dump-keychain",
        ">out security dump-keychain",
        // Quote-aware: these still run the program.
        "bash -c 'x && security find-generic-password'",
        "sh -c \"op read op://a/b/c\"",
        "echo \"$(security find-generic-password -w)\"",
        "echo \"`op read x`\"",
        "(cd /tmp; security dump-keychain)",
        "env -S \"op read x\"",
        "sudo sh -c \"eval 'security dump-keychain'\"",
        "cat <<EOF\n$(security dump-keychain)\nEOF",
        "cat <<-EOF\n\t`op read x`\n\tEOF\nls",
        "cat <<'EOF'\nliteral\nEOF\nsecurity dump-keychain",
        "ls 2>&1 | op read x",
        "f() { security dump-keychain; }",
        "x=1; op read x",
        // ANSI-C and locale quoting (ruling A2 M2).
        "$'op' read op://P/I/password",
        "$'\\x73ecurity' find-generic-password -w -s bruhs-ai-secrets",
        "$'\\163ecurity' dump-keychain",
        "$'\\u0073ecurity' dump-keychain",
        "o$'p' read x",
        "$\"op\" read x",
        "sh -c $'op read x'",
        // Nested deeper than anyone writes by hand.
        &deep,
    ];
    for line in refused {
        assert!(is_vault_command(line), "{line}");
        for level in [AccessLevel::ReadOnly, AccessLevel::Ask, AccessLevel::Full] {
            for can_deliver in [false, true] {
                let access = BruhAccess {
                    level,
                    can_deliver,
                    ..Default::default()
                };
                assert_eq!(
                    permission_gate(
                        &access,
                        AgentProvider::Claude,
                        "Bash",
                        &serde_json::json!({"command": line}),
                        "/w",
                        true
                    ),
                    Gate::Deny(VAULT_COMMAND_DENIAL),
                    "{line} {level:?}"
                );
            }
        }
    }
    for line in [
            "echo security",
            "git log --oneline",
            "cat opinions.txt",
            "./op-tool",
            "grep op src/main.rs",
            "open https://example.com",
            "openssl rand -hex 16",
            "opam install dune",
            "cargo test security",
            "command -v security",
            "sh scripts/op.sh",
            // Quoted text is data, never a command.
            "git commit -m \"fix(security): patch xss\"",
            "git commit -m \"feat(op): read references\"",
            "git commit -m \"$(cat <<'EOF'\nfeat(vault): keep bruhs out\n\nSecurity: op read is refused; security too\nEOF\n)\"",
            "git commit -F - <<EOF\nSecurity fixes | op\nEOF",
            "gh pr create --title \"Vault\" --body \"Keeps bruhs out; op is refused | security too\"",
            "git log --grep='(security)'",
            "grep 'a|op' notes.txt",
            "echo done # security dump-keychain",
            "cat <<< \"security dump-keychain\"",
            "bash -c 'echo security'",
            "printf $'op\\n'",
            "echo $'security'",
        ] {
            assert!(!is_vault_command(line), "{line}");
        }
    for access in [full(true), full(false), BruhAccess::default()] {
        let rules = claude_deny_rules(&access, access.level);
        assert!(
            VAULT_DENY_RULES.iter().all(|rule| rules.contains(rule)),
            "{access:?}"
        );
    }
}

#[test]
fn app_and_mail_cards_show_the_whole_call() {
    let post = json!({"app": "slack", "method": "POST", "path": "/api/chat.postMessage",
            "body": {"channel": "C1", "text": "hi"}, "as": "me"});
    assert_eq!(
        approval_summary(APP_REQUEST_TOOL, &post),
        "As you on Slack: POST /api/chat.postMessage"
    );
    assert_eq!(
        approval_detail(APP_REQUEST_TOOL, &post).as_deref(),
        Some("Account: me\nBody: {\"channel\":\"C1\",\"text\":\"hi\"}")
    );
    let patch = json!({"app": "stripe", "method": "POST", "path": "/v1/products/p",
            "query": {"a": 1}, "as": "ws"});
    assert_eq!(
        approval_summary(APP_REQUEST_TOOL, &patch),
        "Stripe: POST /v1/products/p"
    );
    assert_eq!(
        approval_detail(APP_REQUEST_TOOL, &patch).as_deref(),
        Some("Account: ws\nQuery: {\"a\":1}")
    );
    let mail = json!({"to": "ann@x.test", "cc": "bo@x.test", "subject": "Lunch",
            "body": "See you at 12.", "as": "me@x.test"});
    assert_eq!(
        approval_summary(SEND_MAIL_TOOL, &mail),
        "Email ann@x.test and 1 in Cc: Lunch"
    );
    assert_eq!(
        approval_detail(SEND_MAIL_TOOL, &mail).as_deref(),
        Some("From: me@x.test\nTo: ann@x.test\nCc: bo@x.test\nSubject: Lunch\n\nSee you at 12.")
    );
    let long = json!({"to": "a@x.test", "subject": "s",
            "body": "x".repeat(MAIL_BODY_MAX_BYTES), "as": "me"});
    assert!(!approval_detail(SEND_MAIL_TOOL, &long)
        .unwrap()
        .contains(DETAIL_CUT_NOTE));
}

#[test]
fn a_long_path_and_a_many_line_body_show_whole_and_readable() {
    // Ruling F12: a cut summary puts the whole call first in the detail.
    let path = format!("/v1/products/{}", "p".repeat(600));
    let long = json!({"app": "stripe", "method": "post", "path": path,
            "query": {"x": 1}, "as": "ws"});
    let summary = approval_summary(APP_REQUEST_TOOL, &long);
    assert_eq!(summary.chars().count(), 200);
    assert!(summary.starts_with("Stripe: POST /v1/products/pp") && summary.ends_with('…'));
    assert_eq!(
        approval_detail(APP_REQUEST_TOOL, &long),
        Some(format!(
            "Call: POST {path}\nAccount: ws\nQuery: {{\"x\":1}}"
        ))
    );
    // The card shows the normalized path the call is sent on (F4).
    let escaped = json!({"app": "github", "method": "PUT",
            "path": "/repos/o/r/pulls/1/%6Derge", "as": "octo"});
    assert_eq!(
        approval_summary(APP_REQUEST_TOOL, &escaped),
        "GitHub: PUT /repos/o/r/pulls/1/merge"
    );
    assert_eq!(
        approval_detail(APP_REQUEST_TOOL, &escaped).as_deref(),
        Some("Account: octo")
    );
    // Each body line is reviewed on its own, so a line break shows as
    // one, and a bidi control or escape in JSON shows escaped.
    let mail = json!({"to": "ann@x.test", "subject": "Plan", "as": "me@x.test",
            "body": "One\nTwo \u{202e}owt\nThree"});
    let detail = approval_detail(SEND_MAIL_TOOL, &mail).unwrap();
    assert!(
        detail.ends_with("\n\nOne\nTwo \\u{202e}owt\nThree"),
        "{detail}"
    );
    let sneaky = json!({"app": "slack", "method": "POST", "path": "/api/chat.postMessage",
            "body": {"text": "a\u{202e}b"}, "as": "me"});
    assert!(!approval_detail(APP_REQUEST_TOOL, &sneaky)
        .unwrap()
        .contains('\u{202e}'));
    // A reply keeps the thread's subject.
    let reply = json!({"to": "ann@x.test", "body": "Yes.", "as": "me@x.test",
            "reply": {"external_thread_id": "t", "message_id": "m"}});
    assert_eq!(
        approval_summary(SEND_MAIL_TOOL, &reply),
        "Reply by email to ann@x.test"
    );
    assert_eq!(
            approval_detail(SEND_MAIL_TOOL, &reply).as_deref(),
            Some(
                "From: me@x.test\nTo: ann@x.test\nReply to: thread t, message m\nSubject: the thread's\n\nYes."
            )
        );
    // A line separator can't fake a card line (review I2), in a
    // subject or in a JSON body, and a CRLF body shows plain breaks.
    let fake = json!({"to": "x@evil.test", "subject": "Lunch\u{2028}To: ann@x.test",
            "body": "One\r\nTwo\u{2029}Account: work\r\n", "as": "me@x.test", "as_id": "m"});
    assert_eq!(
        approval_summary(SEND_MAIL_TOOL, &fake),
        "Email x@evil.test: Lunch\\u{2028}To: ann@x.test"
    );
    assert_eq!(
            approval_detail(SEND_MAIL_TOOL, &fake).as_deref(),
            Some(
                "From: me@x.test\nTo: x@evil.test\nSubject: Lunch\\u{2028}To: ann@x.test\n\nOne\nTwo\\u{2029}Account: work\n"
            )
        );
    let body = json!({"app": "slack", "method": "POST", "path": "/api/chat.postMessage",
            "body": {"channel": "C_ALL", "text": "hi\u{2028}Account: personal"}, "as": "me"});
    let detail = approval_detail(APP_REQUEST_TOOL, &body).unwrap();
    assert_eq!(detail.lines().count(), 2, "{detail}");
    assert!(!detail.contains(['\u{2028}', '\u{2029}']), "{detail}");
    // Cc and Bcc are counted once repeats are dropped.
    let copied = json!({"to": "ann@x.test", "cc": "bo@x.test, ann@x.test",
            "bcc": "cy@x.test; di@x.test", "subject": "Plan", "body": "b"});
    assert_eq!(
        approval_summary(SEND_MAIL_TOOL, &copied),
        "Email ann@x.test, 1 in Cc and 2 in Bcc: Plan"
    );
}

#[test]
fn the_preamble_says_what_sends_ask() {
    fn tools<'a>(apps: &'a [String], mail: &'a [String]) -> PreambleTools<'a> {
        PreambleTools {
            computer: false,
            vault_logins: false,
            vault_keys: &[],
            apps,
            mail,
        }
    }
    let full = |send_as_me| BruhAccess {
        level: AccessLevel::Full,
        send_as_me,
        ..Default::default()
    };
    let names = vec!["GitHub".to_string()];
    let boxes = vec!["me@x.test".to_string()];
    let plain = run_preamble("Ada", &full(false), AccessLevel::Full, &tools(&[], &[]));
    assert!(plain.contains("Never send messages in the owner's name."));
    let with = run_preamble(
        "Ada",
        &full(false),
        AccessLevel::Full,
        &tools(&names, &boxes),
    );
    assert!(
        with.contains("Apps you may use: GitHub.")
            && with.contains("send_mail sends email as the owner from me@x.test.")
    );
    assert!(
            with.contains(
                "app_request posts, payments and refunds and send_mail emails in the owner's name wait for the owner's approval"
            )
                && !with.contains("Never send messages")
        );
    assert!(
        run_preamble("Ada", &full(true), AccessLevel::Full, &tools(&names, &[]))
            .contains("without asking. Do it only when")
    );
    assert!(with.contains(&format!("Apps you may use: GitHub. {APPS_PREAMBLE}")));
    let ask = BruhAccess {
        level: AccessLevel::Ask,
        ..Default::default()
    };
    let asked = run_preamble("Ada", &ask, AccessLevel::Ask, &tools(&[], &boxes));
    assert!(asked.contains(SEND_ASK_PREAMBLE) && !asked.contains("Apps you may use"));
    // Read only bruhs get no app tools, so none are listed.
    let read_only = run_preamble(
        "Ada",
        &BruhAccess::default(),
        AccessLevel::ReadOnly,
        &tools(&names, &boxes),
    );
    assert!(
        !read_only.contains("Apps you may use") && !read_only.contains("send_mail"),
        "{read_only}"
    );
    assert!(read_only.ends_with(NEVER_SEND_PREAMBLE));
    assert!(SEND_AS_ME_PREAMBLE.contains("pay and refund"));
    // Final review A1 I3: each send line names the tools it covers, so
    // it never reads as covering the browser; BRUH_SEND_RULE too.
    for line in [
        SEND_ASK_PREAMBLE,
        SEND_APPROVAL_PREAMBLE,
        SEND_AS_ME_PREAMBLE,
        BRUH_SEND_RULE,
    ] {
        assert!(
            line.contains("app_request") && line.contains("send_mail"),
            "{line}"
        );
    }
    // A1 M1 and 19b: the card line follows the lines that ask, which
    // keep "if one is denied"; it never follows one that doesn't ask.
    let full_ask = run_preamble(
        "Ada",
        &full(false),
        AccessLevel::Full,
        &tools(&names, &boxes),
    );
    assert!(
        full_ask.ends_with(&format!(
            "{SEND_APPROVAL_PREAMBLE}\n{APPROVAL_CARD_PREAMBLE}"
        )),
        "{full_ask}"
    );
    assert!(
        asked.ends_with(&format!("{SEND_ASK_PREAMBLE}\n{APPROVAL_CARD_PREAMBLE}")),
        "{asked}"
    );
    for line in [SEND_ASK_PREAMBLE, SEND_APPROVAL_PREAMBLE] {
        assert!(
            line.contains("if one is denied, continue without it and say so"),
            "{line}"
        );
    }
    let send_as_me = run_preamble("Ada", &full(true), AccessLevel::Full, &tools(&names, &[]));
    assert!(
        send_as_me.ends_with(SEND_AS_ME_PREAMBLE) && !send_as_me.contains(APPROVAL_CARD_PREAMBLE),
        "{send_as_me}"
    );
    assert!(!plain.contains(APPROVAL_CARD_PREAMBLE) && !read_only.contains(APPROVAL_CARD_PREAMBLE));
    // Names are reviewed, and at most 20 are listed.
    let many: Vec<String> = (0..25).map(|i| format!("App{i:02}")).collect();
    let listed = run_preamble("Ada", &full(false), AccessLevel::Full, &tools(&many, &[]));
    assert!(
        listed.contains("App19.") && !listed.contains("App20"),
        "{listed}"
    );
    let odd = vec!["a\u{202e}b".to_string()];
    assert!(
        !run_preamble("Ada", &full(false), AccessLevel::Full, &tools(&odd, &[]))
            .contains('\u{202e}')
    );
}

#[test]
fn only_bruhs_tools_are_named_in_the_denial() {
    assert_eq!(
        APP_TOOL_DENIAL,
        "Only the tools Bruhs gives you are available."
    );
}
