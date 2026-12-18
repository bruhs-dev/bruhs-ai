use super::*;

mod claude_completion;
mod codex_completion;

#[test]
fn unattended_turns_remove_interactive_integrations_and_elevated_access() {
    let turn = AgentTurn::new(
        ThreadId::new_v4(),
        "event",
        "/tmp",
        "sonnet",
        AgentProvider::Claude,
        PermissionMode::BypassPermissions,
    )
    .unattended();
    assert_eq!(turn.permission_mode, PermissionMode::Plan);
    assert_eq!(turn.thread_access, ThreadAccess::Off);
    for provider in [AgentProvider::Claude, AgentProvider::Codex] {
        let mut options = ProviderQueryOptions::for_turn(
            provider,
            "event",
            "/tmp",
            "test",
            PermissionMode::BypassPermissions,
            None,
            None,
        );
        restrict_unattended(&mut options, &BruhAccess::default(), false, &[], false);
        let environment = match &options {
            ProviderQueryOptions::Claude(options) => &options.env,
            ProviderQueryOptions::Codex(options) => &options.env,
            ProviderQueryOptions::External(_) => panic!("expected a managed provider"),
        };
        for key in ["USER", "USERNAME"] {
            if let Ok(value) = std::env::var(key) {
                assert!(
                    environment
                        .iter()
                        .any(|(name, actual)| name == key && actual == &value),
                    "Unattended login must retain the account identity {key}"
                );
            }
        }
        match options {
            ProviderQueryOptions::Claude(options) => {
                assert!(!options.inherit_env);
                for key in ["DISABLE_TELEMETRY", "DISABLE_ERROR_REPORTING"] {
                    assert!(options.env.contains(&(key.into(), "1".into())));
                }
                assert_eq!(options.tools, claude_sdk_rs::Tools::ReadOnly);
                assert_eq!(
                    options.permission_mode,
                    Some(claude_sdk_rs::PermissionMode::Plan)
                );
                assert_eq!(options.setting_sources, Some(Vec::new()));
                assert!(options.mcp_config.is_none());
                let settings: serde_json::Value =
                    serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
                assert!(settings.get("hooks").is_none());
                assert!(settings["permissions"].get("allow").is_none());
            }
            ProviderQueryOptions::Codex(options) => {
                assert!(!options.inherit_env);
                assert!(options.ignore_user_config);
                assert_eq!(
                    options.access,
                    codex_sdk_rs::CodexAccess::Sandboxed {
                        sandbox: codex_sdk_rs::SandboxMode::ReadOnly,
                        approval: codex_sdk_rs::ApprovalPolicy::Never
                    }
                );
                assert!(!options.enable_web_search);
                assert_eq!(options.config.len(), 5);
                assert!(options
                    .config
                    .contains(&codex_sdk_rs::ConfigOverride::disable_analytics()));
                assert!(options
                    .config
                    .iter()
                    .any(|entry| entry.key() == "mcp_servers" && entry.value() == "{}"));
            }
            ProviderQueryOptions::External(_) => panic!("expected a managed provider"),
        }
    }
}

fn bruh_access(level: AccessLevel, can_deliver: bool) -> BruhAccess {
    BruhAccess {
        level,
        can_deliver,
        ..Default::default()
    }
}

/// The `--settings` an unattended Claude turn at `access` runs with.
fn unattended_claude(access: &BruhAccess) -> (claude_sdk_rs::QueryOptions, serde_json::Value) {
    let mut options = options(
        AgentProvider::Claude,
        PermissionMode::BypassPermissions,
        None,
    );
    restrict_unattended(&mut options, access, false, &[], false);
    let options = claude(options);
    let settings = serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
    (options, settings)
}

#[test]
fn unattended_access_sets_claude_tools_modes_and_deny_rules() {
    let reads = claude_sdk_rs::Tools::Allow(
        UNATTENDED_READ_TOOLS
            .iter()
            .map(|t| t.to_string())
            .collect(),
    );
    for (level, can_deliver, mode, tools, push_rule) in [
        (
            AccessLevel::ReadOnly,
            false,
            PermissionMode::Plan,
            claude_sdk_rs::Tools::ReadOnly,
            true,
        ),
        (
            AccessLevel::Ask,
            false,
            PermissionMode::Default,
            reads.clone(),
            true,
        ),
        // Full runs in Default mode too: every edit reaches the gate.
        (
            AccessLevel::Full,
            false,
            PermissionMode::Default,
            reads.clone(),
            true,
        ),
        (
            AccessLevel::Full,
            true,
            PermissionMode::Default,
            reads,
            false,
        ),
    ] {
        let access = bruh_access(level, can_deliver);
        let turn = AgentTurn::new(
            ThreadId::new_v4(),
            "event",
            "/tmp",
            "sonnet",
            AgentProvider::Claude,
            PermissionMode::BypassPermissions,
        )
        .unattended_with(access.clone());
        assert_eq!(turn.permission_mode, mode, "{level:?}");
        assert_eq!(turn.unattended_access, access);
        assert!(turn.unattended && turn.lean);
        assert_eq!(turn.thread_access, ThreadAccess::Off);

        let (options, settings) = unattended_claude(&access);
        assert_eq!(options.tools, tools, "{level:?}");
        assert_eq!(
            options.permission_mode,
            Some(claude_permission_mode(mode)),
            "{level:?}"
        );
        assert!(options.permission_prompts, "{level:?} must route asks");
        assert!(!options.inherit_env);
        assert_eq!(options.setting_sources, Some(Vec::new()));
        assert!(options.mcp_config.is_none());
        // No MCP servers at any level: not the user's, a `.mcp.json` the
        // bruh wrote, or claude.ai connectors.
        assert!(options.strict_mcp_config, "{level:?} starts MCP servers");
        assert!(settings.get("hooks").is_none());
        assert!(settings["permissions"].get("allow").is_none());
        let deny: Vec<&str> = settings["permissions"]["deny"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        assert!(deny.contains(&"mcp__*"), "{level:?}");
        assert_eq!(
            deny.contains(&"Bash(git push:*)"),
            push_rule,
            "{level:?} can_deliver={can_deliver}"
        );
        // Only Full's shell runs without asking, so only it is sandboxed.
        assert_eq!(
            settings.get("sandbox").is_some(),
            level == AccessLevel::Full,
            "{level:?}"
        );
    }
}

/// F18: a Full bruh's shell runs in Claude's bash sandbox, confined to
/// its working folder, failing closed where the sandbox can't start, and
/// with no unsandboxed fallback. Every command still reaches the bruh's
/// permission gate. Forge hosts are reachable only with Can deliver on.
#[test]
fn unattended_full_claude_confines_its_shell_to_the_working_folder() {
    for can_deliver in [false, true] {
        let access = bruh_access(AccessLevel::Full, can_deliver);
        assert!(unattended_shell_confined(&access, AgentProvider::Claude));
        let (_, settings) = unattended_claude(&access);
        let sandbox = &settings["sandbox"];
        assert_eq!(sandbox["enabled"], true);
        assert_eq!(sandbox["failIfUnavailable"], true);
        assert_eq!(sandbox["allowUnsandboxedCommands"], false);
        assert_eq!(sandbox["autoAllowBashIfSandboxed"], false);
        let (open, closed) = if can_deliver {
            ("allowedDomains", "deniedDomains")
        } else {
            ("deniedDomains", "allowedDomains")
        };
        let hosts: Vec<&str> = sandbox["network"][open]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect();
        assert_eq!(hosts, FORGE_HOSTS, "can_deliver={can_deliver}");
        assert!(sandbox["network"].get(closed).is_none());
    }
    for (level, provider) in [
        (AccessLevel::Ask, AgentProvider::Claude),
        (AccessLevel::ReadOnly, AgentProvider::Claude),
        (AccessLevel::Full, AgentProvider::Codex),
        (AccessLevel::Full, AgentProvider::Cursor),
    ] {
        assert!(
            !unattended_shell_confined(&bruh_access(level, true), provider),
            "{level:?} on {provider:?}"
        );
    }
}

/// The prefix deny rules miss `git -C dir push`, so delivery must not
/// rest on them: the sandbox sends every command through the gate, which
/// denies it, and the forge hosts stay unreachable without Can deliver.
#[test]
fn a_confined_full_shell_still_cannot_deliver_without_can_deliver() {
    let push = serde_json::json!({"command": "git -C repo push origin main"});
    let run = |access: &BruhAccess, input: &serde_json::Value| {
        bruhs_models::crew::permission_gate(
            access,
            AgentProvider::Claude,
            "Bash",
            input,
            "/tmp/work",
            unattended_shell_confined(access, AgentProvider::Claude),
        )
    };
    let without = bruh_access(AccessLevel::Full, false);
    let (_, settings) = unattended_claude(&without);
    assert_eq!(settings["sandbox"]["autoAllowBashIfSandboxed"], false);
    assert_eq!(
        run(&without, &push),
        Gate::Deny(bruhs_models::crew::DELIVERY_DENIAL)
    );
    assert_eq!(
        run(&without, &serde_json::json!({"command": "cargo test"})),
        Gate::Allow
    );
    assert!(settings["sandbox"]["network"]["deniedDomains"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("github.com")));
    assert_eq!(
        run(&bruh_access(AccessLevel::Full, true), &push),
        Gate::Allow
    );
}

/// A bruh with its Computer on starts one MCP server, the workbench
/// helper bound to it, and nothing pre-approves its tool: every browser
/// call reaches the permission handler and the gate.
#[test]
fn a_bruh_turn_with_computer_gets_only_the_browser_server_and_no_preapproval() {
    let full = bruh_access(AccessLevel::Full, true);
    let browser = crate::workbench_tools::BruhTools {
        agent_id: "a".into(),
        browser: true,
        apps: false,
        mail: false,
    };
    for level in [AccessLevel::Ask, AccessLevel::Full] {
        let access = bruh_access(level, true);
        let mut options = options(
            AgentProvider::Claude,
            PermissionMode::BypassPermissions,
            None,
        );
        restrict_unattended(&mut options, &access, true, &[], false);
        // A server already there is replaced, not merged.
        if let ProviderQueryOptions::Claude(o) = &mut options {
            o.mcp_config =
                Some(serde_json::json!({"mcpServers":{"other":{"command":"other"}}}).to_string());
        }
        crate::workbench_tools::configure_bruh(&mut options, &browser).unwrap();
        let options = claude(options);
        let config: serde_json::Value =
            serde_json::from_str(options.mcp_config.as_deref().unwrap()).unwrap();
        let servers = config["mcpServers"].as_object().unwrap();
        assert_eq!(
            servers.keys().collect::<Vec<_>>(),
            ["bruhs_workbench"],
            "{level:?}"
        );
        let server = &servers["bruhs_workbench"];
        assert_eq!(server["env"]["BRUHS_WORKBENCH_BRUH"], "a");
        assert_eq!(server["env"]["BRUHS_WORKBENCH_BRUH_TOOLS"], "browser");
        assert_eq!(server["args"], serde_json::json!(["--workbench-mcp"]));
        // Only the endpoint, the bruh and its tools: no thread, project
        // or mode scope.
        let mut env: Vec<_> = server["env"].as_object().unwrap().keys().collect();
        env.sort();
        assert_eq!(
            env,
            [
                "BRUHS_WORKBENCH_BRUH",
                "BRUHS_WORKBENCH_BRUH_TOOLS",
                "BRUHS_WORKBENCH_URL"
            ]
        );
        assert!(options.strict_mcp_config);
        // Pre-approved read tools only, never `ReadOnly`, which drops
        // every server.
        assert_eq!(
            options.tools,
            claude_sdk_rs::Tools::Allow(UNATTENDED_READ_TOOLS.map(String::from).to_vec()),
            "{level:?}"
        );
        let settings: serde_json::Value =
            serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
        assert!(!settings["permissions"]["deny"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("mcp__*")));
    }
    // A Computer needs Claude: other providers get no browser server.
    let mut codex = self::options(
        AgentProvider::Codex,
        PermissionMode::BypassPermissions,
        None,
    );
    restrict_unattended(&mut codex, &full, true, &[], false);
    let error = crate::workbench_tools::configure_bruh(&mut codex, &browser).unwrap_err();
    assert_eq!(error.to_string(), bruhs_models::crew::NEEDS_CLAUDE);
    assert!(codex_mcp_servers(&codex).is_empty());
}

/// The `mcp_servers.*` overrides a Codex turn carries.
fn codex_mcp_servers(options: &ProviderQueryOptions) -> Vec<String> {
    match options {
        ProviderQueryOptions::Codex(o) => o
            .config
            .iter()
            .map(|entry| entry.key().to_string())
            .filter(|key| key.starts_with("mcp_servers."))
            .collect(),
        _ => Vec::new(),
    }
}

/// A bruh never reads a browser profile, at any level and with its
/// Computer on or off (the profile outlives Computer off): the Read and
/// Edit deny rules hold for Read, Grep, Glob and the edit tools, and
/// Claude's sandbox adds them to Full's shell.
#[test]
fn every_bruh_turn_denies_the_hidden_folders() {
    let hidden = [
        std::path::PathBuf::from("/data/bruhs/a/browser"),
        std::path::PathBuf::from("/data/bruhs/*/browser-cache/"),
    ];
    for level in [AccessLevel::ReadOnly, AccessLevel::Ask, AccessLevel::Full] {
        for computer in [false, true] {
            let mut options = options(
                AgentProvider::Claude,
                PermissionMode::BypassPermissions,
                None,
            );
            restrict_unattended(
                &mut options,
                &bruh_access(level, true),
                computer,
                &hidden,
                false,
            );
            let options = claude(options);
            let settings: serde_json::Value =
                serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
            let deny = settings["permissions"]["deny"].as_array().unwrap();
            for rule in [
                "Read(//data/bruhs/a/browser/**)",
                "Edit(//data/bruhs/a/browser/**)",
                "Read(//data/bruhs/*/browser-cache/**)",
                "Edit(//data/bruhs/*/browser-cache/**)",
            ] {
                assert!(
                    deny.contains(&serde_json::json!(rule)),
                    "{level:?} computer={computer}: {rule}"
                );
            }
        }
    }
}

/// BNLE-83: a Codex bruh turn is kept out of the same folders, at every
/// level, through its permission profile, not only a Claude one.
#[test]
fn every_codex_bruh_turn_denies_the_hidden_folders() {
    let hidden = [
        std::path::PathBuf::from("/data/core/imports"),
        std::path::PathBuf::from("/data/core/backups"),
        std::path::PathBuf::from("/data/bruhs/*/browser"),
    ];
    for level in [AccessLevel::ReadOnly, AccessLevel::Ask, AccessLevel::Full] {
        let mut options = options(AgentProvider::Codex, PermissionMode::Default, None);
        restrict_unattended(
            &mut options,
            &bruh_access(level, true),
            false,
            &hidden,
            false,
        );
        let options = codex(options);
        assert_eq!(options.deny_read, hidden, "{level:?}");
        assert!(
            matches!(options.access, codex_sdk_rs::CodexAccess::Sandboxed { .. }),
            "{level:?}"
        );
    }
}

/// Every bruh turn, at every level, is denied reading and editing the
/// vault folders it is given (a path with spaces kept whole) and running
/// `security` or `op`, and reading `/proc`.
#[test]
fn every_bruh_turn_denies_the_vault_folders() {
    let hidden = [
        std::path::PathBuf::from("/Users/a/Library/Application Support/bruhs-ai/credentials"),
        std::path::PathBuf::from("/Users/a/.config/op"),
    ];
    for level in [AccessLevel::ReadOnly, AccessLevel::Ask, AccessLevel::Full] {
        for can_deliver in [false, true] {
            let mut options = options(
                AgentProvider::Claude,
                PermissionMode::BypassPermissions,
                None,
            );
            restrict_unattended(
                &mut options,
                &bruh_access(level, can_deliver),
                false,
                &hidden,
                false,
            );
            let options = claude(options);
            let settings: serde_json::Value =
                serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
            let deny = settings["permissions"]["deny"].as_array().unwrap();
            let rules = [
                "Read(//Users/a/Library/Application Support/bruhs-ai/credentials/**)",
                "Edit(//Users/a/Library/Application Support/bruhs-ai/credentials/**)",
                "Read(//Users/a/.config/op/**)",
                "Edit(//Users/a/.config/op/**)",
            ];
            for rule in rules
                .into_iter()
                .chain(bruhs_models::crew::VAULT_DENY_RULES)
            {
                assert!(
                    deny.contains(&serde_json::json!(rule)),
                    "{level:?} can_deliver={can_deliver}: {rule}"
                );
            }
        }
    }
}

#[test]
fn without_computer_a_bruh_turn_starts_no_servers_and_denies_app_tools() {
    for level in [AccessLevel::Ask, AccessLevel::Full] {
        let mut options = options(
            AgentProvider::Claude,
            PermissionMode::BypassPermissions,
            None,
        );
        restrict_unattended(&mut options, &bruh_access(level, true), false, &[], false);
        let options = claude(options);
        assert!(options.mcp_config.is_none(), "{level:?}");
        assert!(options.strict_mcp_config, "{level:?}");
        let settings: serde_json::Value =
            serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
        assert!(
            settings["permissions"]["deny"]
                .as_array()
                .unwrap()
                .contains(&serde_json::json!("mcp__*")),
            "{level:?}"
        );
    }
}

/// D18 and ruling F27: a bruh with a vault key keeps its connection
/// tool denied; with Computer off, every other app tool is left to the
/// gate instead of the blanket rule, so `request_secret` can run.
#[test]
fn a_bruh_with_vault_keys_denies_only_the_connection_tool() {
    let deny = |computer: bool, secrets: bool| {
        let mut options = options(
            AgentProvider::Claude,
            PermissionMode::BypassPermissions,
            None,
        );
        restrict_unattended(
            &mut options,
            &bruh_access(AccessLevel::Full, true),
            computer,
            &[],
            secrets,
        );
        let settings: serde_json::Value =
            serde_json::from_str(claude(options).settings.as_deref().unwrap()).unwrap();
        settings["permissions"]["deny"].as_array().unwrap().clone()
    };
    let connection = serde_json::json!("mcp__bruhs_secrets__request_connection");
    let blanket = serde_json::json!("mcp__*");
    let proc_rule = serde_json::json!("Read(//proc/**)");
    for computer in [false, true] {
        let with = deny(computer, true);
        assert!(with.contains(&connection), "{computer}");
        assert!(!with.contains(&blanket), "{computer}");
        assert!(with.contains(&proc_rule), "{computer}");
        let without = deny(computer, false);
        assert!(!without.contains(&connection), "{computer}");
        assert_eq!(without.contains(&blanket), !computer);
        // Without keys the settings are what they were.
        let mut expected = without.clone();
        expected.retain(|rule| rule != &blanket);
        let mut keyed = with.clone();
        keyed.retain(|rule| rule != &connection);
        assert_eq!(keyed, expected, "{computer}");
    }
}

/// Only an unattended Claude turn at Ask or Full whose bruh has a key
/// gets the broker.
#[test]
fn only_a_keyed_claude_bruh_at_ask_or_full_gets_the_key_tool() {
    let turn = |provider: AgentProvider, level: AccessLevel, keys: bool| {
        AgentTurn::new(
            ThreadId::new_v4(),
            "go",
            "/tmp",
            "model",
            provider,
            PermissionMode::Plan,
        )
        .unattended_with(bruh_access(level, false))
        .bruh_secrets(keys)
    };
    for level in [AccessLevel::Ask, AccessLevel::Full] {
        assert!(bruh_secret_tools(&turn(AgentProvider::Claude, level, true)));
        assert!(!bruh_secret_tools(&turn(
            AgentProvider::Claude,
            level,
            false
        )));
    }
    assert!(!bruh_secret_tools(&turn(
        AgentProvider::Claude,
        AccessLevel::ReadOnly,
        true
    )));
    assert!(!bruh_secret_tools(&turn(
        AgentProvider::Codex,
        AccessLevel::Full,
        true
    )));
    // An attended turn never gets a bruh's keys.
    let attended = AgentTurn::new(
        ThreadId::new_v4(),
        "go",
        "/tmp",
        "model",
        AgentProvider::Claude,
        PermissionMode::Default,
    )
    .bruh_secrets(true);
    assert!(!bruh_secret_tools(&attended));
}

/// A bruh turn with app tools starts the workbench helper bound to the
/// bruh and naming its tools, lifts the blanket `mcp__*` deny for it and
/// keeps every vault deny rule; at Read only it starts no server.
#[test]
fn bruh_tools_open_the_mcp_deny_only_for_the_helper() {
    use crate::workbench_tools::BruhTools;
    let apps = BruhTools {
        agent_id: "a".into(),
        browser: false,
        apps: true,
        mail: false,
    };
    let turn = |provider: AgentProvider, level: AccessLevel| {
        AgentTurn::new(
            ThreadId::new_v4(),
            "go",
            "/tmp",
            "model",
            provider,
            PermissionMode::Plan,
        )
        .unattended_with(bruh_access(level, false))
        .bruh_tools(Some(apps.clone()))
    };
    let configure = |turn: &AgentTurn| {
        let mut options = options(turn.provider, PermissionMode::BypassPermissions, None);
        let tools = bruh_tool_set(turn);
        let configured = restrict_bruh_turn(
            &mut options,
            &turn.unattended_access,
            tools.as_ref(),
            &[],
            false,
        );
        (tools, configured, options)
    };

    let full = turn(AgentProvider::Claude, AccessLevel::Full);
    let (tools, configured, options) = configure(&full);
    assert_eq!(tools.as_ref(), Some(&apps));
    assert!(matches!(configured, Some(Ok(()))));
    let options = claude(options);
    let settings: serde_json::Value =
        serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
    let deny = settings["permissions"]["deny"].as_array().unwrap();
    assert!(!deny.contains(&serde_json::json!("mcp__*")));
    for rule in bruhs_models::crew::VAULT_DENY_RULES {
        assert!(deny.contains(&serde_json::json!(rule)), "{rule}");
    }
    let config: serde_json::Value =
        serde_json::from_str(options.mcp_config.as_deref().unwrap()).unwrap();
    let servers = config["mcpServers"].as_object().unwrap();
    assert_eq!(servers.keys().collect::<Vec<_>>(), ["bruhs_workbench"]);
    let env = &servers["bruhs_workbench"]["env"];
    assert_eq!(env["BRUHS_WORKBENCH_BRUH"], "a");
    assert_eq!(env["BRUHS_WORKBENCH_BRUH_TOOLS"], "apps");
    assert!(options.strict_mcp_config);
    // Nothing pre-approves the app tools: every call reaches the gate.
    assert_eq!(
        options.tools,
        claude_sdk_rs::Tools::Allow(UNATTENDED_READ_TOOLS.map(String::from).to_vec())
    );

    // Read only, Codex or an attended turn: no helper, no lifted deny.
    let read_only = turn(AgentProvider::Claude, AccessLevel::ReadOnly);
    let (tools, configured, options) = configure(&read_only);
    assert_eq!(tools, None);
    assert!(configured.is_none());
    let options = claude(options);
    assert_eq!(options.tools, claude_sdk_rs::Tools::ReadOnly);
    assert!(options.mcp_config.is_none());
    let settings: serde_json::Value =
        serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
    assert!(settings["permissions"]["deny"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("mcp__*")));
    assert_eq!(
        bruh_tool_set(&turn(AgentProvider::Codex, AccessLevel::Full)),
        None
    );
    let attended = AgentTurn::new(
        ThreadId::new_v4(),
        "go",
        "/tmp",
        "model",
        AgentProvider::Claude,
        PermissionMode::Default,
    )
    .bruh_tools(Some(apps.clone()));
    assert_eq!(bruh_tool_set(&attended), None);
    // A set with no tool in it starts nothing.
    let empty = AgentTurn {
        bruh_tools: Some(BruhTools {
            apps: false,
            ..apps.clone()
        }),
        ..turn(AgentProvider::Claude, AccessLevel::Full)
    };
    assert_eq!(bruh_tool_set(&empty), None);
}

#[test]
fn unattended_turns_keep_every_proxy_variable() {
    let env = unattended_environment(|key| {
        matches!(
            key,
            "http_proxy"
                | "HTTPS_PROXY"
                | "no_proxy"
                | "ALL_PROXY"
                | "SECRET_TOKEN"
                | "https_proxy"
                | "all_proxy"
                | "HTTP_PROXY"
                | "NO_PROXY"
                | "PATH"
        )
        .then(|| format!("v-{key}"))
    });
    let keys: Vec<_> = env.iter().map(|(key, _)| key.as_str()).collect();
    for key in [
        "http_proxy",
        "https_proxy",
        "no_proxy",
        "all_proxy",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "ALL_PROXY",
        "PATH",
    ] {
        assert!(keys.contains(&key), "{key}");
    }
    assert!(!keys.contains(&"SECRET_TOKEN"));
    assert!(env.iter().all(|(key, value)| value == &format!("v-{key}")));
    // Nothing else that looks like a proxy rides along.
    let proxies: Vec<_> = keys
        .iter()
        .filter(|key| key.to_ascii_lowercase().contains("proxy"))
        .collect();
    assert_eq!(proxies.len(), 8, "{proxies:?}");
}

#[test]
fn unattended_full_codex_writes_only_in_its_workspace() {
    let sandbox = |level| {
        let mut options = options(
            AgentProvider::Codex,
            PermissionMode::BypassPermissions,
            None,
        );
        restrict_unattended(&mut options, &bruh_access(level, true), false, &[], false);
        codex(options).access
    };
    assert_eq!(
        sandbox(AccessLevel::Full),
        CodexAccess::Sandboxed {
            sandbox: SandboxMode::WorkspaceWrite,
            approval: ApprovalPolicy::Never,
        }
    );
    for level in [AccessLevel::Ask, AccessLevel::ReadOnly] {
        assert_eq!(
            sandbox(level),
            CodexAccess::Sandboxed {
                sandbox: SandboxMode::ReadOnly,
                approval: ApprovalPolicy::Never,
            },
            "{level:?}"
        );
    }
    let turn = |level| {
        AgentTurn::new(
            ThreadId::new_v4(),
            "event",
            "/tmp",
            "gpt-5.5",
            AgentProvider::Codex,
            PermissionMode::BypassPermissions,
        )
        .unattended_with(bruh_access(level, false))
    };
    let ask = turn(AccessLevel::Ask);
    assert_eq!(ask.permission_mode, PermissionMode::Plan);
    assert_eq!(ask.unattended_access.level, AccessLevel::ReadOnly);
    let full = turn(AccessLevel::Full);
    assert_eq!(full.permission_mode, PermissionMode::AcceptEdits);
    assert_eq!(full.unattended_access.level, AccessLevel::Full);
    let other = AgentTurn::new(
        ThreadId::new_v4(),
        "event",
        "/tmp",
        "default",
        AgentProvider::Cursor,
        PermissionMode::BypassPermissions,
    )
    .unattended_with(bruh_access(AccessLevel::Full, true));
    assert_eq!(other.permission_mode, PermissionMode::Plan);
    assert_eq!(other.unattended_access.level, AccessLevel::ReadOnly);
}
use futures_util::StreamExt;

fn options(
    provider: AgentProvider,
    mode: PermissionMode,
    session_id: Option<&str>,
) -> ProviderQueryOptions {
    let model = match provider {
        AgentProvider::Claude => "claude-sonnet-4-6",
        AgentProvider::Codex => "gpt-5.5",
        _ => "default",
    };
    ProviderQueryOptions::for_turn(provider, "hi", "/tmp", model, mode, None, session_id)
}

fn claude(options: ProviderQueryOptions) -> claude_sdk_rs::QueryOptions {
    match options {
        ProviderQueryOptions::Claude(o) => o,
        ProviderQueryOptions::Codex(_) | ProviderQueryOptions::External(_) => {
            panic!("expected claude options")
        }
    }
}

fn codex(options: ProviderQueryOptions) -> codex_sdk_rs::QueryOptions {
    match options {
        ProviderQueryOptions::Codex(o) => o,
        ProviderQueryOptions::Claude(_) | ProviderQueryOptions::External(_) => {
            panic!("expected codex options")
        }
    }
}

/// A thread's context (a meeting) is added to Claude Code's own system
/// prompt, never swapped in for it: replacing it saved ~3.8k tokens a
/// turn but dropped the CLI's tool-use guidance.
#[test]
fn claude_thread_context_is_appended_not_replacing_the_cli_prompt() {
    let o = claude(ProviderQueryOptions::for_turn(
        AgentProvider::Claude,
        "hi",
        "/tmp",
        "opus",
        PermissionMode::Default,
        Some("meeting notes"),
        None,
    ));
    let context = o.append_system_prompt.as_deref().unwrap();
    assert!(context.starts_with("meeting notes\n\n"));
    assert!(context.contains(bruhs_models::logic::rich_response::RESPONSE_INSTRUCTIONS));
    assert_eq!(o.system_prompt, None);
}

/// Codex gets the context once, in the first prompt of a new session,
/// and leaves the user's `developer_instructions` alone.
#[test]
fn codex_thread_context_opens_a_new_session_only() {
    let build = |session: Option<&str>| {
        codex(ProviderQueryOptions::for_turn(
            AgentProvider::Codex,
            "hi",
            "/tmp",
            "gpt-5.5",
            PermissionMode::Default,
            Some("meeting notes"),
            session,
        ))
    };
    let new = build(None);
    assert!(new
        .prompt
        .ends_with("<thread_context>\nmeeting notes\n</thread_context>\n\nhi"));
    assert!(new
        .prompt
        .contains(bruhs_models::logic::rich_response::RESPONSE_INSTRUCTIONS));
    assert!(new
        .config
        .iter()
        .all(|entry| entry.key() != "developer_instructions"));
    let resumed = build(Some("thr-1")).prompt;
    assert!(!resumed.contains("meeting notes"), "already in the session");
    assert!(resumed.contains(bruhs_models::logic::rich_response::RESPONSE_INSTRUCTIONS));
    assert!(resumed.ends_with("\n\nhi"));
}

/// Measured on CLI 2.1.319: a turn with two requests whose `result.usage`
/// summed to 96.4k while the window held 49.2k. Only the per-request
/// event says how full the window is.
#[test]
fn claude_window_comes_from_the_last_request_not_the_turn_sum() {
    let request: claude_sdk_rs::UsageInfo = serde_json::from_value(serde_json::json!({
        "input_tokens": 2, "cache_read_input_tokens": 47_261, "cache_creation_input_tokens": 1_928,
    }))
    .unwrap();
    let QueryEvent::Usage(usage) =
        map_claude_event(claude_sdk_rs::QueryEvent::Usage(request), false)
    else {
        panic!("usage event");
    };
    assert_eq!(usage.context_tokens, Some(49_191));

    let total: claude_sdk_rs::UsageInfo = serde_json::from_value(serde_json::json!({
        "input_tokens": 4, "cache_read_input_tokens": 74_003, "cache_creation_input_tokens": 22_447,
    }))
    .unwrap();
    assert_eq!(
        UsageInfo::from(total).context_tokens,
        None,
        "a sum is no window"
    );
}

/// A lean Claude turn loads no settings files, so none of the plugins,
/// skills or MCP servers they enable (−31.7% on a trivial turn in the
/// home directory, measured); claude.ai connectors still load. A lean
/// Codex turn keeps the user's config and drops only plugins (−25.6%).
#[test]
fn lean_turns_skip_claude_settings_files_and_codex_plugins() {
    let mut lean = options(AgentProvider::Claude, PermissionMode::Default, None);
    apply_lean_context(&mut lean, true);
    assert_eq!(claude(lean).setting_sources, Some(Vec::new()));

    let mut full = options(AgentProvider::Claude, PermissionMode::Default, None);
    apply_lean_context(&mut full, false);
    assert_eq!(claude(full).setting_sources, None);

    let mut codex_turn = options(AgentProvider::Codex, PermissionMode::Default, None);
    apply_lean_context(&mut codex_turn, true);
    let mut codex_turn = codex(codex_turn);
    assert!(!codex_turn.ignore_user_config, "the user's config stays");
    let overrides = |o: &codex_sdk_rs::QueryOptions| {
        o.config
            .iter()
            .map(|c| format!("{}={}", c.key(), c.value()))
            .collect::<Vec<_>>()
    };
    let expected = ["analytics.enabled=false", "features.plugins=false"];
    assert_eq!(overrides(&codex_turn), expected);
    lean_codex(&mut codex_turn);
    assert_eq!(overrides(&codex_turn), expected, "once");

    let mut full_codex = options(AgentProvider::Codex, PermissionMode::Default, None);
    apply_lean_context(&mut full_codex, false);
    assert_eq!(overrides(&codex(full_codex)), ["analytics.enabled=false"]);
}

#[test]
fn untrusted_workspaces_isolate_claude_project_settings_and_mcp() {
    let mut untrusted = options(AgentProvider::Claude, PermissionMode::Default, None);
    apply_workspace_trust_flag(&mut untrusted, false);
    let untrusted_opts = claude(untrusted);
    assert_eq!(untrusted_opts.setting_sources, Some(vec!["user".into()]));
    assert!(untrusted_opts.strict_mcp_config);

    // Lean turns keep `Some([])` rather than widening to `user`.
    let mut lean = options(AgentProvider::Claude, PermissionMode::Default, None);
    apply_lean_context(&mut lean, true);
    apply_workspace_trust_flag(&mut lean, false);
    let lean_opts = claude(lean);
    assert_eq!(lean_opts.setting_sources, Some(Vec::new()));
    assert!(lean_opts.strict_mcp_config);

    // Trusted workspaces keep normal settings/MCP resolution.
    let mut trusted = options(AgentProvider::Claude, PermissionMode::Default, None);
    apply_workspace_trust_flag(&mut trusted, true);
    let trusted_opts = claude(trusted);
    assert_eq!(trusted_opts.setting_sources, None);
    assert!(!trusted_opts.strict_mcp_config);
}

/// A lean turn skips the settings files, so the safety parts come back
/// through `--settings`: a deny rule there held even in bypass mode
/// (measured on CLI 2.1.319).
#[test]
fn lean_turns_keep_the_users_permission_rules_and_hooks() {
    let user = serde_json::json!({
        "permissions": {"defaultMode": "acceptEdits", "deny": ["Read(~/.ssh/**)"], "allow": ["Bash(ls:*)"]},
        "hooks": {"PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "guard"}]}]},
        "enabledPlugins": {"example-plugin@x": true},
    });
    let local = serde_json::json!({"permissions": {"deny": ["Read(~/.ssh/**)", "Read(./.env)"]}});
    let mut options = claude_sdk_rs::QueryOptions::new("hi");
    lean_claude_settings(&mut options, &[user, local]);
    assert_eq!(options.setting_sources, Some(Vec::new()));
    let settings: serde_json::Value =
        serde_json::from_str(options.settings.as_deref().unwrap()).unwrap();
    assert_eq!(
        settings["permissions"]["deny"],
        serde_json::json!(["Read(~/.ssh/**)", "Read(./.env)"])
    );
    assert_eq!(
        settings["permissions"]["allow"],
        serde_json::json!(["Bash(ls:*)"])
    );
    assert!(
        settings["permissions"].get("defaultMode").is_none(),
        "bruhs picks the mode"
    );
    assert!(settings.get("enabledPlugins").is_none(), "plugins stay off");
    assert_eq!(settings["hooks"]["PreToolUse"][0]["matcher"], "Bash");

    let mut bare = claude_sdk_rs::QueryOptions::new("hi");
    lean_claude_settings(
        &mut bare,
        &[serde_json::json!({"permissions": {"defaultMode": "plan"}})],
    );
    assert_eq!(bare.settings, None, "nothing to carry");
}

/// The reviewer runs with no prompts, so an inherited `allow` rule would
/// let it write: it gets deny rules, the write tools and guard hooks only.
#[test]
fn a_reviewer_gets_deny_rules_and_guards_but_never_allow_rules() {
    let user = serde_json::json!({
        "permissions": {"allow": ["Edit", "Bash(git commit:*)"], "deny": ["Read(~/.ssh/**)"]},
        "hooks": {"PreToolUse": [{"matcher": "Bash"}], "Stop": [{"matcher": ""}]},
    });
    let project = serde_json::json!({"permissions": {"deny": ["Read(./.env)"]}});
    let settings: serde_json::Value =
        serde_json::from_str(&reviewer_settings(&[user, project])).unwrap();
    assert_eq!(
        settings["permissions"]["deny"],
        serde_json::json!([
            "Edit",
            "Write",
            "NotebookEdit",
            "Read(~/.ssh/**)",
            "Read(./.env)"
        ])
    );
    assert!(settings["permissions"].get("allow").is_none());
    assert_eq!(
        settings["hooks"]["PreToolUse"],
        serde_json::json!([{"matcher": "Bash"}])
    );
    assert!(
        settings["hooks"].get("Stop").is_none(),
        "no side-effect hooks"
    );
}

#[test]
fn full_context_opt_out_reads_only_one() {
    assert!(lean_context_allowed(None));
    assert!(lean_context_allowed(Some("0")));
    assert!(!lean_context_allowed(Some("1")));
}

/// Real `turn.completed` numbers from codex-cli 0.166: 19,956 input of
/// which 13,184 cached. The context is 19,956, not 33,140.
#[test]
fn codex_cached_tokens_are_not_counted_twice() {
    let codex: codex_sdk_rs::UsageInfo = serde_json::from_value(serde_json::json!({
        "input_tokens": 19_956,
        "cached_input_tokens": 13_184,
        "output_tokens": 10,
        "context_input_tokens": 19_956,
    }))
    .unwrap();
    let usage = UsageInfo::from(codex);
    assert_eq!(usage.input_tokens, 6_772);
    assert_eq!(usage.cache_read_input_tokens, 13_184);
    assert_eq!(
        bruhs_models::logic::compact::context_tokens(
            usage.input_tokens,
            usage.cache_read_input_tokens,
            usage.cache_creation_input_tokens,
        ),
        19_956
    );
    assert_eq!(usage.context_tokens, Some(19_956));
}

#[test]
fn claude_options_carry_resume() {
    let o = claude(options(
        AgentProvider::Claude,
        PermissionMode::Default,
        Some("sess-1"),
    ));
    assert_eq!(o.resume.as_deref(), Some("sess-1"));
}

#[test]
fn codex_options_carry_resume() {
    let o = codex(options(
        AgentProvider::Codex,
        PermissionMode::Default,
        Some("thr-9"),
    ));
    assert_eq!(o.session, codex_sdk_rs::Session::Resume("thr-9".into()));
}

/// The provider comes from the turn, never from the model name: a bare
/// Claude alias like `opus` used to be sent to Codex.
#[test]
fn the_turn_picks_the_provider_not_the_model_name() {
    let o = ProviderQueryOptions::for_turn(
        AgentProvider::Claude,
        "hi",
        "/tmp",
        "opus",
        PermissionMode::Default,
        None,
        None,
    );
    assert_eq!(claude(o).model.as_deref(), Some("opus"));
}

#[test]
fn claude_prompts_unless_bypassing() {
    for (mode, prompts) in [
        (PermissionMode::Default, true),
        (PermissionMode::AcceptEdits, true),
        (PermissionMode::Plan, true),
        (PermissionMode::BypassPermissions, false),
    ] {
        let o = claude(options(AgentProvider::Claude, mode, None));
        assert_eq!(o.permission_prompts, prompts, "mode {mode:?}");
        assert!(o.accept_input, "a Claude turn can be steered");
        assert_eq!(
            o.tools,
            claude_sdk_rs::Tools::CliDefault,
            "no blanket allow-list"
        );
    }
}

#[test]
fn permission_modes_map_to_typed_provider_settings() {
    let read_only = CodexAccess::Sandboxed {
        sandbox: SandboxMode::ReadOnly,
        approval: ApprovalPolicy::Never,
    };
    for (mode, claude_mode, codex_mode) in [
        (
            PermissionMode::Default,
            claude_sdk_rs::PermissionMode::Default,
            read_only,
        ),
        (
            PermissionMode::AcceptEdits,
            claude_sdk_rs::PermissionMode::AcceptEdits,
            CodexAccess::Sandboxed {
                sandbox: SandboxMode::WorkspaceWrite,
                approval: ApprovalPolicy::Never,
            },
        ),
        (
            PermissionMode::Plan,
            claude_sdk_rs::PermissionMode::Plan,
            read_only,
        ),
        (
            PermissionMode::BypassPermissions,
            claude_sdk_rs::PermissionMode::BypassPermissions,
            CodexAccess::DangerouslyUnsandboxed,
        ),
    ] {
        assert_eq!(claude_permission_mode(mode), claude_mode, "{mode:?}");
        assert_eq!(
            claude(options(AgentProvider::Claude, mode, None)).permission_mode,
            Some(claude_mode),
            "{mode:?}"
        );
        assert_eq!(codex_access(mode), codex_mode, "{mode:?}");
        assert_eq!(
            codex(options(AgentProvider::Codex, mode, None)).access,
            codex_mode,
            "{mode:?}"
        );
    }
}

/// Codex cannot ask the user (`codex exec` has no approval channel), so
/// "ask before acting" must not become "write without asking".
#[test]
fn codex_default_mode_cannot_write() {
    assert_eq!(
        codex_access(PermissionMode::Default),
        CodexAccess::Sandboxed {
            sandbox: SandboxMode::ReadOnly,
            approval: ApprovalPolicy::Never,
        }
    );
    assert_ne!(
        codex_access(PermissionMode::Default),
        CodexAccess::default()
    );
}

#[test]
fn new_codex_threads_are_saved_so_they_can_be_resumed() {
    let o = codex(options(AgentProvider::Codex, PermissionMode::Default, None));
    assert_eq!(o.session, codex_sdk_rs::Session::New);
}

#[test]
fn claude_runs_drop_an_inherited_api_key_unless_opted_in() {
    let oauth_only = claude_query_options("hi", false);
    assert!(oauth_only
        .env_remove
        .iter()
        .any(|key| key == "ANTHROPIC_API_KEY"));
    let with_key = claude_query_options("hi", true);
    assert!(!with_key
        .env_remove
        .iter()
        .any(|key| key == "ANTHROPIC_API_KEY"));
}

#[test]
fn claude_runs_drop_a_parent_agent_session() {
    for keep_api_key in [false, true] {
        let options = claude_query_options("hi", keep_api_key);
        for key in PARENT_SESSION_ENV {
            assert!(
                options.env_remove.iter().any(|removed| removed == key),
                "{key}"
            );
        }
    }
}

#[test]
fn provider_turns_disable_builtin_analytics() {
    let claude = claude_query_options("hi", true);
    for key in ["DISABLE_TELEMETRY", "DISABLE_ERROR_REPORTING"] {
        assert!(claude.env.contains(&(key.into(), "1".into())));
    }

    let codex = codex(ProviderQueryOptions::for_turn(
        AgentProvider::Codex,
        "hi",
        "/tmp",
        "model",
        PermissionMode::Default,
        None,
        None,
    ));
    assert!(codex
        .config
        .iter()
        .any(|entry| entry.key() == "analytics.enabled" && entry.value() == "false"));
}

#[test]
fn both_providers_remove_service_client_secrets_from_child_environments() {
    let claude = claude_query_options("hi", true);
    let codex = codex(ProviderQueryOptions::for_turn(
        AgentProvider::Codex,
        "hi",
        "/tmp",
        "model",
        PermissionMode::Default,
        None,
        None,
    ));
    for key in crate::connections::PRIVATE_ENV {
        assert!(claude.env_remove.iter().any(|removed| removed == key));
        assert!(codex.env_remove.iter().any(|removed| removed == key));
    }
}

#[test]
fn transient_codex_stream_errors_do_not_end_the_turn() {
    let event = map_codex_event(
        codex_sdk_rs::QueryEvent::StreamError("Reconnecting... 1/5".into()),
        "gpt-5.5",
    );
    assert!(
        matches!(&event, QueryEvent::Raw(v) if v["type"] == "error" && v["message"] == "Reconnecting... 1/5"),
        "{event:?}"
    );
    assert!(!is_error_event(&event));
}

#[tokio::test]
async fn resolving_unknown_permission_is_an_error() {
    let orch = AgentOrchestrator::new(Arc::new(BackgroundTaskRegistry::new()));
    assert!(matches!(
        orch.resolve_permission("nope", PermissionDecision::Allow)
            .await,
        Err(PermissionResolveError::UnknownRequest)
    ));
    assert!(orch
        .pending_permissions(&ThreadId::new_v4())
        .await
        .is_empty());
}

#[test]
fn a_fresh_session_does_not_resume_a_remembered_one() {
    assert_eq!(
        session_to_resume(true, Some("requested".into()), Some("remembered".into())),
        None
    );
    assert_eq!(
        session_to_resume(false, Some("requested".into()), Some("remembered".into())).as_deref(),
        Some("requested")
    );
    assert_eq!(
        session_to_resume(false, None, Some("remembered".into())).as_deref(),
        Some("remembered")
    );
    assert_eq!(session_to_resume(false, None, None), None);
}

#[test]
fn selected_effort_reaches_the_native_provider() {
    let mut claude_opts = options(AgentProvider::Claude, PermissionMode::Default, None);
    apply_effort(&mut claude_opts, Some("high"));
    assert_eq!(claude(claude_opts).effort.as_deref(), Some("high"));

    let mut unset = options(AgentProvider::Claude, PermissionMode::Default, None);
    apply_effort(&mut unset, None);
    assert_eq!(claude(unset).effort, None);

    let mut unknown = options(AgentProvider::Claude, PermissionMode::Default, None);
    apply_effort(&mut unknown, Some("minimal"));
    assert_eq!(claude(unknown).effort, None);

    for level in bruhs_models::logic::run_place::CLAUDE_EFFORTS {
        let mut codex_opts = options(AgentProvider::Codex, PermissionMode::Default, None);
        apply_effort(&mut codex_opts, Some(level));
        let ProviderQueryOptions::Codex(codex_opts) = codex_opts else {
            panic!("expected Codex options");
        };
        assert!(codex_opts
            .config
            .contains(&codex_sdk_rs::ConfigOverride::reasoning_effort(level)));
    }

    for level in [None, Some("nope"), Some("ultra")] {
        let mut codex_opts = options(AgentProvider::Codex, PermissionMode::Default, None);
        apply_effort(&mut codex_opts, level);
        let ProviderQueryOptions::Codex(codex_opts) = codex_opts else {
            panic!("expected Codex options");
        };
        assert!(codex_opts
            .config
            .iter()
            .all(|entry| entry.key() != "model_reasoning_effort"));
    }

    let turn = unstartable_turn(&ThreadId::new_v4()).effort(Some("xhigh"));
    assert_eq!(turn.effort.as_deref(), Some("xhigh"));
    assert_eq!(turn.effort(Some("nope")).effort, None);
}

#[test]
fn no_session_means_no_resume() {
    let o = claude(options(
        AgentProvider::Claude,
        PermissionMode::Default,
        None,
    ));
    assert!(o.resume.is_none());
}

/// A Claude turn whose working directory does not exist: the CLI cannot
/// be spawned, so these tests never run a real `claude`.
fn unstartable_turn(thread_id: &ThreadId) -> AgentTurn {
    let missing = std::env::temp_dir()
        .join(format!("bruhs-missing-{}", bruhs_models::Uuid::new_v4()))
        .to_string_lossy()
        .into_owned();
    AgentTurn::new(
        thread_id.clone(),
        "hi",
        missing,
        "claude-sonnet-4-6",
        AgentProvider::Claude,
        PermissionMode::Plan,
    )
}

#[tokio::test]
async fn a_second_send_while_streaming_is_rejected() {
    let orch = AgentOrchestrator::new(Arc::new(BackgroundTaskRegistry::new()));
    let thread = ThreadId::new_v4();
    assert_eq!(orch.thread_status(&thread), ThreadStatus::Idle);

    let _stream = orch.send_message(unstartable_turn(&thread), None).unwrap();
    assert_eq!(orch.thread_status(&thread), ThreadStatus::Streaming);
    match orch.send_message(unstartable_turn(&thread), None) {
        Err(SendMessageError::ThreadBusy(id)) => assert_eq!(id, thread),
        Err(error) => panic!("unexpected concurrent-send refusal: {error}"),
        Ok(_) => panic!("a concurrent send must be refused"),
    }

    // Other threads are unaffected.
    let other = ThreadId::new_v4();
    assert!(orch.send_message(unstartable_turn(&other), None).is_ok());
}

#[tokio::test]
async fn the_thread_is_idle_once_the_provider_ends() {
    let orch = AgentOrchestrator::new(Arc::new(BackgroundTaskRegistry::new()));
    let thread = ThreadId::new_v4();
    let mut stream = orch.send_message(unstartable_turn(&thread), None).unwrap();

    let mut events = Vec::new();
    while let Some(event) = stream.next().await {
        events.push(event);
    }
    assert!(
        matches!(
            events.as_slice(),
            [OrchestratorEvent::Query(QueryEvent::Error(_))]
        ),
        "{events:?}"
    );
    // The caller still holds the finished stream; the thread is free.
    assert_eq!(orch.thread_status(&thread), ThreadStatus::Idle);
    assert!(orch.send_message(unstartable_turn(&thread), None).is_ok());
}

#[tokio::test]
async fn dropping_the_stream_frees_the_thread_at_once() {
    let orch = AgentOrchestrator::new(Arc::new(BackgroundTaskRegistry::new()));
    let thread = ThreadId::new_v4();
    let stream = orch.send_message(unstartable_turn(&thread), None).unwrap();
    drop(stream);
    assert_eq!(orch.thread_status(&thread), ThreadStatus::Idle);

    assert!(orch.send_message(unstartable_turn(&thread), None).is_ok());
}

/// A guard from an abandoned turn, dropped after a newer turn started,
/// must leave the newer turn running.
#[test]
fn a_stale_guard_does_not_release_a_newer_turn() {
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let thread = ThreadId::new_v4();
    lock_sessions(&sessions).insert(
        thread.clone(),
        ThreadSession {
            process_id: None,
            status: ThreadStatus::Streaming,
            turn: 2,
            session: None,
        },
    );
    let guard = |turn| TurnGuard {
        sessions: Arc::clone(&sessions),
        thread_id: thread.clone(),
        turn,
    };
    drop(guard(1));
    assert_eq!(
        lock_sessions(&sessions)[&thread].status,
        ThreadStatus::Streaming
    );
    drop(guard(2));
    assert_eq!(lock_sessions(&sessions)[&thread].status, ThreadStatus::Idle);
}

/// The producer of turn `turn` on `thread`, as `send_message` builds it.
pub(super) fn turn_context(
    sessions: &Sessions,
    registry: &Arc<BackgroundTaskRegistry>,
    thread: &ThreadId,
    turn: u64,
) -> (TurnContext, mpsc::Receiver<OrchestratorEvent>) {
    let (tx, rx) = mpsc::channel(16);
    let context = TurnContext {
        model: "test".into(),
        requested_speed: Default::default(),
        usage_receipt: "test".into(),
        media_project: "/tmp".into(),
        response_text: Mutex::new(String::new()),
        _guard: TurnGuard {
            sessions: Arc::clone(sessions),
            thread_id: thread.clone(),
            turn,
        },
        tx,
        registry: Arc::clone(registry),
        sessions: Arc::clone(sessions),
        owner: TurnOwner {
            thread_id: thread.clone(),
            turn,
        },
        provider: AgentProvider::Claude,
        tasks: Mutex::new(Vec::new()),
        tool_tasks: Mutex::new(HashMap::new()),
        status_checks: Mutex::new(std::collections::HashSet::new()),
        pending_commands: Mutex::new(HashMap::new()),
        task_status_checks: Mutex::new(HashMap::new()),
    };
    (context, rx)
}

fn background_bash(id: &str) -> QueryEvent {
    QueryEvent::ToolCall {
        id: id.into(),
        tool: "Bash".into(),
        input: serde_json::json!({ "command": "sleep 60", "run_in_background": true }),
    }
}

#[test]
fn permission_ticket_rejects_reused_ids_and_questions_without_consuming_them() {
    let make = || PermissionTicket(Arc::new(()));
    let ticket = make();
    let mut pending = PermissionMap::from([(
        "same-id".into(),
        PendingPermission {
            owner: TurnOwner {
                thread_id: ThreadId::new_v4(),
                turn: 2,
            },
            ticket: ticket.clone(),
            input: serde_json::json!({"file_path":"b"}),
            can_answer: false,
            question_files: vec![],
            events: mpsc::channel(1).0,
            responder: (),
        },
    )]);
    assert!(matches!(
        take_tool(&mut pending, "same-id", Some(&make())),
        Err(PermissionResolveError::UnknownRequest)
    ));
    let thread = pending["same-id"].owner.thread_id.clone();
    assert!(pending_question(&pending, &thread, "same-id", Some(&ticket)).is_err());
    pending.get_mut("same-id").unwrap().can_answer = true;
    assert!(pending_question(&pending, &thread, "same-id", Some(&make())).is_err());
    assert!(pending_question(&pending, &ThreadId::new_v4(), "same-id", Some(&ticket)).is_err());
    assert!(pending_question(&pending, &thread, "same-id", Some(&ticket)).is_ok());
    assert!(matches!(
        take_tool(&mut pending, "same-id", Some(&ticket)),
        Err(PermissionResolveError::Question(_))
    ));
    pending.get_mut("same-id").unwrap().can_answer = false;
    assert_eq!(
        take_tool(&mut pending, "same-id", Some(&ticket))
            .unwrap()
            .input["file_path"],
        "b"
    );
    assert!(pending.is_empty());
}

/// An abandoned turn's producer may tear down after the next turn on the
/// thread has started. It must release only what it created itself: the
/// newer turn's permission prompt, session and background tasks stay.
#[tokio::test]
async fn an_abandoned_turn_tears_down_only_its_own_state() {
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let registry = Arc::new(BackgroundTaskRegistry::new());
    let thread = ThreadId::new_v4();
    lock_sessions(&sessions).insert(
        thread.clone(),
        ThreadSession {
            process_id: None,
            status: ThreadStatus::Streaming,
            turn: 1,
            session: None,
        },
    );
    let (old, _old_rx) = turn_context(&sessions, &registry, &thread, 1);
    assert!(old.forward(background_bash("old-task")).await);

    // The client abandons turn 1 and turn 2 starts on the same thread.
    {
        let mut guard = lock_sessions(&sessions);
        let session = guard.get_mut(&thread).unwrap();
        session.turn = 2;
        session.status = ThreadStatus::Streaming;
        drop(guard);
    }
    let (new, _new_rx) = turn_context(&sessions, &registry, &thread, 2);
    new.register_process(Some(42));
    old.register_process(Some(41));
    assert_eq!(lock_sessions(&sessions)[&thread].process_id, Some(42));
    assert!(new.forward(background_bash("new-task")).await);
    new.remember_session(&QueryEvent::Init {
        session_id: "new-session".into(),
        model: None,
        tools: Vec::new(),
        mcp_servers: Vec::new(),
    });
    let mut permissions: PermissionMap<()> = HashMap::new();
    for (id, owner) in [("old-prompt", &old.owner), ("new-prompt", &new.owner)] {
        permissions.insert(
            id.into(),
            PendingPermission {
                owner: owner.clone(),
                ticket: PermissionTicket(Arc::new(())),
                input: serde_json::Value::Null,
                can_answer: false,
                question_files: Vec::new(),
                events: mpsc::channel(1).0,
                responder: (),
            },
        );
    }

    // Now the old producer notices it was abandoned and tears down.
    old.remember_session(&QueryEvent::Result {
        result: String::new(),
        session_id: "old-session".into(),
        duration_ms: 0,
        usage: UsageInfo::default(),
        is_error: false,
    });
    release_turn_permissions(&mut permissions, &old.owner);
    old.finish(false);

    assert_eq!(
        permissions.keys().collect::<Vec<_>>(),
        [&"new-prompt".to_string()]
    );
    assert_eq!(
        lock_sessions(&sessions)[&thread].session,
        Some((AgentProvider::Claude, "new-session".into()))
    );
    let statuses: HashMap<String, crate::models::TaskStatus> = registry
        .get_by_thread(thread.as_str())
        .into_iter()
        .map(|task| (task.id.clone(), task.status))
        .collect();
    let old_ids = old.tasks.lock().unwrap().clone();
    assert!(old_ids.is_empty(), "finish settles the turn's tasks once");
    let new_ids = new.tasks.lock().unwrap().clone();
    assert_eq!(new_ids.len(), 1);
    assert_eq!(statuses[&new_ids[0]], crate::models::TaskStatus::Running);
    assert_eq!(
        statuses
            .iter()
            .filter(|(id, _)| **id != new_ids[0])
            .map(|(_, status)| status.clone())
            .collect::<Vec<_>>(),
        [crate::models::TaskStatus::Killed]
    );
}

#[tokio::test]
async fn swarm_and_async_subagents_stay_running_after_turn_ends_until_killed_or_idle() {
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let registry = Arc::new(BackgroundTaskRegistry::new());
    let thread = ThreadId::new_v4();

    // Turn 1 spawns two sharded swarm workers and an async Antigravity subagent.
    let (turn1, _rx1) = turn_context(&sessions, &registry, &thread, 1);
    assert!(
        turn1
            .forward(QueryEvent::ToolCall {
                id: "sw-1".into(),
                tool: "swarm".into(),
                input: serde_json::json!({
                    "action": "add",
                    "name": "builder",
                    "tasks": ["crate-a", "crate-b"],
                    "brief": "Implement features",
                    "model": "gemini-4-neon"
                }),
            })
            .await
    );
    assert!(
        turn1
            .forward(QueryEvent::ToolCall {
                id: "sub-1".into(),
                tool: "invoke_subagent".into(),
                input: serde_json::json!({
                    "Role": "Codebase Researcher",
                    "TypeName": "research",
                    "Prompt": "Survey workspace"
                }),
            })
            .await
    );
    assert!(
        turn1
            .forward(QueryEvent::ToolResult {
                tool_use_id: "sub-1".into(),
                content: r#"{"conversationId":"conv-42"}"#.into(),
                is_error: false,
            })
            .await
    );
    // Also spawn a synchronous Claude Task subagent that finishes in-turn.
    assert!(
        turn1
            .forward(QueryEvent::ToolCall {
                id: "sync-1".into(),
                tool: "Task".into(),
                input: serde_json::json!({ "description": "Quick check" }),
            })
            .await
    );
    assert!(
        turn1
            .forward(QueryEvent::ToolResult {
                tool_use_id: "sync-1".into(),
                content: "All good".into(),
                is_error: false,
            })
            .await
    );

    // Turn 1 ends normally while teamwork & async subagent keep running.
    turn1.finish(true);
    assert!(
        registry.has_running_for_thread(thread.as_str()),
        "thread stays Working while async swarm/subagent tasks run"
    );
    let running: Vec<_> = registry
        .get_by_thread(thread.as_str())
        .into_iter()
        .filter(|t| t.status == TaskStatus::Running)
        .collect();
    assert_eq!(running.len(), 3);
    assert_eq!(
        running.iter().filter(|t| t.kind == TaskKind::Swarm).count(),
        2
    );
    assert_eq!(
        running
            .iter()
            .filter(|t| t.kind == TaskKind::Subagent)
            .count(),
        1
    );

    // Turn 2 checks swarm status (builder-1 waiting) and kills builder-2 + subagent.
    let (turn2, _rx2) = turn_context(&sessions, &registry, &thread, 2);
    assert!(
        turn2
            .forward(QueryEvent::ToolCall {
                id: "st-1".into(),
                tool: "swarm".into(),
                input: serde_json::json!({ "action": "status" }),
            })
            .await
    );
    assert!(
            turn2
                .forward(QueryEvent::ToolResult {
                    tool_use_id: "st-1".into(),
                    content: r#"{"members":[{"name":"builder-1","state":"waiting"},{"name":"builder-2","state":"working"}]}"#.into(),
                    is_error: false,
                })
                .await
        );
    assert!(
        turn2
            .forward(QueryEvent::ToolCall {
                id: "kill-1".into(),
                tool: "swarm".into(),
                input: serde_json::json!({ "action": "kill", "name": "builder-2" }),
            })
            .await
    );
    assert!(
        turn2
            .forward(QueryEvent::ToolCall {
                id: "kill-sub".into(),
                tool: "manage_subagents".into(),
                input: serde_json::json!({ "Action": "kill", "ConversationIds": ["conv-42"] }),
            })
            .await
    );
    turn2.finish(true);

    assert!(
        !registry.has_running_for_thread(thread.as_str()),
        "all workers and subagents have finished or been killed"
    );
}

#[tokio::test]
async fn backgrounded_run_command_stays_working_until_wakeup_or_kill() {
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    let registry = Arc::new(BackgroundTaskRegistry::new());
    let thread = ThreadId::new_v4();

    // A run_command with WaitMsBeforeAsync=10000 spills over into a background task.
    let (turn1, _rx1) = turn_context(&sessions, &registry, &thread, 1);
    assert!(
        turn1
            .forward(QueryEvent::ToolCall {
                id: "cmd-1".into(),
                tool: "run_command".into(),
                input: serde_json::json!({
                    "CommandLine": "cargo test -p bruhs-models",
                    "WaitMsBeforeAsync": 10000,
                    "toolSummary": "Run tests and clippy"
                }),
            })
            .await
    );
    assert!(
            turn1
                .forward(QueryEvent::ToolResult {
                    tool_use_id: "cmd-1".into(),
                    content: "Tool is running as a background task with task id: conv-1/task-186\nTask logs are available at: file:///tmp/task-186.log".into(),
                    is_error: false,
                })
                .await
        );
    // Coordinator ends its turn while waiting for the background command.
    turn1.finish(true);

    assert!(registry.has_running_for_thread(thread.as_str()));
    let running = registry.get_by_thread(thread.as_str());
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].label, "Run tests and clippy");
    assert_eq!(running[0].status, TaskStatus::Running);
    assert_eq!(
        running[0].meta["external_task_id"].as_str(),
        Some("conv-1/task-186")
    );
    assert_eq!(
        running[0].meta["log_path"].as_str(),
        Some("/tmp/task-186.log")
    );

    // Next turn arrives with the reactive wakeup notification.
    reconcile_prompt_completions(
        &registry,
        thread.as_str(),
        r#"Task id "conv-1/task-186" finished with result: Command exited with code 0."#,
    );
    assert!(!registry.has_running_for_thread(thread.as_str()));
    let settled = registry.get_by_thread(thread.as_str());
    assert_eq!(settled[0].status, TaskStatus::Exited);
    assert_eq!(settled[0].exit_code, Some(0));
}
