use super::*;

const CODEX: AgentProvider = AgentProvider::Codex;
const CLAUDE: AgentProvider = AgentProvider::Claude;

use mac_paths_seen_2026_12_17_with_home_renamed::*;

mod mac_paths_seen_2026_12_17_with_home_renamed {
    pub(super) const CLAUDE_LAUNCHER: &str = "/Users/ada/.local/bin/claude";
    pub(super) const CLAUDE_NATIVE: &str = "/Users/ada/.local/share/claude/versions/bundles/2.1.352@ab4ef419b2ae.6a33f865/claude.app/Contents/MacOS/claude";
    pub(super) const CODEX_CASK_LINK: &str = "/opt/homebrew/bin/codex";
    pub(super) const CODEX_CASK: &str = "/opt/homebrew/Caskroom/codex/0.177.1/bin/codex";
    pub(super) const NVM_PREFIX: &str = "/Users/ada/.nvm/versions/node/v26.13.0";
    pub(super) const NVM_CLAUDE_LINK: &str = "/Users/ada/.nvm/versions/node/v26.13.0/bin/claude";
    pub(super) const NVM_CLAUDE: &str = "/Users/ada/.nvm/versions/node/v26.13.0/lib/node_modules/@anthropic-ai/claude-code/bin/claude.exe";
    pub(super) const PNPM_HOME: &str = "/Users/ada/Library/pnpm";
    pub(super) const PNPM_ROOT: &str = "/Users/ada/Library/pnpm/global/5/node_modules";
}

#[test]
fn versions_are_found_in_cli_output() {
    let found = |text: &str| Version::find(text).map(|v| v.to_string());
    assert_eq!(found("2.1.319 (Claude Code)").as_deref(), Some("2.1.319"));
    assert_eq!(found("codex-cli 0.166.0\n").as_deref(), Some("0.166.0"));
    assert_eq!(found("0.167.0,abc123").as_deref(), Some("0.167.0"));
    assert_eq!(found("v1.2.3-beta.1+sha").as_deref(), Some("1.2.3-beta.1"));
    assert_eq!(found("@openai/codex@0.2.0").as_deref(), Some("0.2.0"));
    assert!(Version::find("Claude Code").is_none());
    assert!(Version::find("build 12").is_none());
}

#[test]
fn versions_order_numerically_with_prereleases_first() {
    assert!(is_newer("0.167.0", "0.166.0"));
    assert!(is_newer("2.1.320", "2.1.319"));
    assert!(is_newer("2.10.0", "2.9.9"));
    assert!(is_newer("1.0.0", "1.0.0-rc.1"));
    assert!(!is_newer("1.0.0-rc.1", "1.0.0"));
    assert!(!is_newer("2.1.319", "2.1.319 (Claude Code)"));
    assert!(!is_newer("1.2", "1.2.0"));
    assert!(!is_newer("garbage", "1.0.0"));
    assert!(!is_newer("1.0.0", "garbage"));
}

#[test]
fn tiers_follow_how_bruhs_fails() {
    assert!(
        Compat::Blocked < Compat::Partial && Compat::Partial < Compat::Ready,
        "ready, then chats with gaps, then no chats: the order an update must never go down"
    );
    assert_eq!(compat(CLAUDE, "2.1.352 (Claude Code)"), Some(Compat::Ready));
    assert_eq!(compat(CLAUDE, "2.1.248"), Some(Compat::Ready));
    assert_eq!(compat(CLAUDE, "2.1.247"), Some(Compat::Partial));
    assert_eq!(compat(CLAUDE, "2.1.221"), Some(Compat::Partial));
    assert_eq!(compat(CLAUDE, "2.1.220"), Some(Compat::Blocked));
    assert_eq!(compat(CODEX, "codex-cli 0.177.1"), Some(Compat::Ready));
    assert_eq!(compat(CODEX, "0.161.0"), Some(Compat::Ready));
    assert_eq!(compat(CODEX, "0.160.1"), Some(Compat::Blocked));
    assert_eq!(compat(CODEX, "0.43.0"), Some(Compat::Blocked));
    assert_eq!(compat(CODEX, "not a version"), None);
    assert!(!Compat::Ready.warns());
    assert_eq!(Compat::Partial.title(), "Some Bruhs features are off");
    assert_eq!(
        Compat::Blocked.title(),
        "Bruhs can't run chats on this version"
    );
}

#[test]
fn compat_copy_says_what_breaks_and_what_fixes_it() {
    assert_eq!(compat_message(CLAUDE, Compat::Ready, "2.1.352"), "");
    assert_eq!(
        compat_message(CLAUDE, Compat::Partial, "2.1.200"),
        "Chats run on Claude Code 2.1.200, but some Bruhs features need 2.1.248 or newer."
    );
    assert_eq!(
        compat_message(CODEX, Compat::Blocked, "0.43.0"),
        "Bruhs needs Codex 0.161.0 or newer to start chats; 0.43.0 is installed."
    );
}

#[test]
fn earlier_tier_names_still_load() {
    let read = |name: &str| serde_json::from_str::<Compat>(&format!("\"{name}\"")).unwrap();
    assert_eq!(read("supported"), Compat::Ready);
    assert_eq!(read("limited"), Compat::Partial);
    assert_eq!(read("unsupported"), Compat::Blocked);
    assert_eq!(read("broken"), Compat::Blocked);
    assert_eq!(
        serde_json::to_string(&Compat::Partial).unwrap(),
        "\"partial\""
    );
    for (old, phase) in [
        ("checking", RunPhase::Preparing),
        ("queued", RunPhase::Waiting),
        ("running", RunPhase::Installing),
        ("verifying", RunPhase::Confirming),
        ("done", RunPhase::Finished),
    ] {
        let parsed: RunPhase = serde_json::from_str(&format!("\"{old}\"")).unwrap();
        assert_eq!(parsed, phase);
    }
}

#[test]
fn linked_runs_keep_the_phase_values_paired_builds_parse() {
    let run = LinkedProviderRun {
        id: 3,
        provider: CODEX,
        phase: RunPhase::Finished,
        outcome: Some(RunOutcome::Updated),
    };
    let json = serde_json::to_string(&run).unwrap();
    assert!(json.contains("\"phase\":\"done\""), "{json}");
    assert_eq!(
        serde_json::from_str::<LinkedProviderRun>(&json).unwrap(),
        run
    );
    let current = r#"{"id":3,"provider":"codex","phase":"installing","outcome":null}"#;
    assert_eq!(
        serde_json::from_str::<LinkedProviderRun>(current)
            .unwrap()
            .phase,
        RunPhase::Installing
    );
}

fn owned(manager: InstallManager, dir: &str, reach: Reach) -> OwnedDir {
    OwnedDir {
        manager,
        dir: dir.into(),
        reach,
    }
}

fn probe<'a>(on_path: &'a str, resolved: &'a str, owned: &'a [OwnedDir]) -> InstallProbe<'a> {
    InstallProbe {
        on_path,
        resolved,
        mise_tool: None,
        owned,
    }
}

#[test]
fn an_installer_that_claims_the_path_owns_it() {
    let npm = [owned(
        InstallManager::Npm,
        &format!("{NVM_PREFIX}/lib/node_modules"),
        Reach::Tree,
    )];
    let install = classify_install(CLAUDE, &probe(NVM_CLAUDE_LINK, NVM_CLAUDE, &npm));
    assert_eq!(install.manager, InstallManager::Npm);
    assert_eq!(install.package, "@anthropic-ai/claude-code");
    assert_eq!(install.prefix.as_deref(), Some(NVM_PREFIX));
}

#[test]
fn pnpm_claims_its_home_bin_scripts_by_the_path_entry() {
    let pnpm = [
        owned(InstallManager::Pnpm, PNPM_HOME, Reach::Bin),
        owned(InstallManager::Pnpm, PNPM_ROOT, Reach::Tree),
    ];
    let shim = format!("{PNPM_HOME}/codex");
    let install = classify_install(CODEX, &probe(&shim, &shim, &pnpm));
    assert_eq!(install.manager, InstallManager::Pnpm);
    assert_eq!(install.package, "@openai/codex");
}

fn homebrew_and_keg_npm_claims(keg_root: &str) -> Vec<OwnedDir> {
    vec![
        owned(
            InstallManager::Homebrew,
            "/opt/homebrew/Cellar",
            Reach::Tree,
        ),
        owned(
            InstallManager::HomebrewCask,
            "/opt/homebrew/Caskroom",
            Reach::Tree,
        ),
        owned(InstallManager::Npm, keg_root, Reach::Tree),
    ]
}

#[test]
fn the_deeper_nested_claim_owns_an_npm_keg_inside_the_cellar_in_either_order() {
    let keg = "/opt/homebrew/Cellar/node/26.1";
    let keg_root = format!("{keg}/lib/node_modules");
    let in_keg = format!("{keg_root}/@openai/codex/bin/codex.js");
    let mut both = homebrew_and_keg_npm_claims(&keg_root);
    for _ in 0..2 {
        let install = classify_install(CODEX, &probe(CODEX_CASK_LINK, &in_keg, &both));
        assert_eq!(install.manager, InstallManager::Npm);
        assert_eq!(install.prefix.as_deref(), Some(keg));
        both.reverse();
    }
    let install = classify_install(CODEX, &probe(CODEX_CASK_LINK, CODEX_CASK, &both));
    assert_eq!(install.manager, InstallManager::HomebrewCask);
    assert_eq!(install.package, "codex");
    assert_eq!(install.prefix.as_deref(), Some("/opt/homebrew"));
}

#[test]
fn a_homebrew_node_global_directory_beside_the_cellar_is_npms() {
    let beside = [owned(
        InstallManager::Npm,
        "/opt/homebrew/lib/node_modules",
        Reach::Tree,
    )];
    let brew_node = "/opt/homebrew/lib/node_modules/@openai/codex/bin/codex.js";
    let install = classify_install(CODEX, &probe(CODEX_CASK_LINK, brew_node, &beside));
    assert_eq!(install.prefix.as_deref(), Some("/opt/homebrew"));
}

#[test]
fn a_bin_directory_claims_only_the_files_directly_in_it() {
    let home = [owned(InstallManager::Pnpm, "/opt/tools", Reach::Bin)];
    let direct = classify_install(CODEX, &probe("/opt/tools/codex", "/opt/tools/codex", &home));
    assert_eq!(direct.manager, InstallManager::Pnpm);
    let nested = classify_install(
        CODEX,
        &probe("/opt/tools/sub/codex", "/opt/tools/sub/codex", &home),
    );
    assert_eq!(nested.manager, InstallManager::Unknown);
}

#[test]
fn mise_says_which_tool_a_shim_runs() {
    let shim = "/Users/ada/.local/share/mise/shims/codex";
    let own = InstallProbe {
        mise_tool: Some("npm:@openai/codex"),
        ..probe(
            shim,
            "/Users/ada/.local/share/mise/installs/npm-openai-codex/0.177.1/bin/codex",
            &[],
        )
    };
    let install = classify_install(CODEX, &own);
    assert_eq!(install.manager, InstallManager::Mise);
    assert_eq!(
        install.package, "npm:@openai/codex",
        "a tool of its own is mise's, under the tool name mise uses"
    );
    let mise_node = "/Users/ada/.local/share/mise/installs/node/26.13.0";
    let in_node = InstallProbe {
        mise_tool: Some("node"),
        ..probe(
            shim,
            "/Users/ada/.local/share/mise/installs/node/26.13.0/lib/node_modules/@openai/codex/bin/codex.js",
            &[],
        )
    };
    let install = classify_install(CODEX, &in_node);
    assert_eq!(
        install.manager,
        InstallManager::Npm,
        "a package npm put into mise's node is npm's"
    );
    assert_eq!(install.prefix.as_deref(), Some(mise_node));
    let install = classify_install(CODEX, &probe(shim, "/opt/homebrew/bin/mise", &[]));
    assert_eq!(
        install.manager,
        InstallManager::Mise,
        "when mise does not answer, the shim still points at mise"
    );
    assert_eq!(install.package, "codex");
}

/// provider, on PATH, resolved, manager, package, prefix
type Layout = (
    AgentProvider,
    &'static str,
    &'static str,
    InstallManager,
    &'static str,
    Option<&'static str>,
);

#[test]
fn documented_layouts_decide_when_no_installer_answers() {
    let cases: &[Layout] = &[
        (
            CLAUDE,
            CLAUDE_LAUNCHER,
            CLAUDE_NATIVE,
            InstallManager::Native,
            "@anthropic-ai/claude-code",
            None,
        ),
        (
            CODEX,
            "/Users/ada/.local/bin/codex",
            "/Users/ada/.codex/packages/standalone/releases/0.179.0-aarch64-apple-darwin/bin/codex",
            InstallManager::Native,
            "@openai/codex",
            Some("/Users/ada/.codex"),
        ),
        (
            CODEX,
            CODEX_CASK_LINK,
            CODEX_CASK,
            InstallManager::HomebrewCask,
            "codex",
            Some("/opt/homebrew"),
        ),
        (
            CLAUDE,
            "/opt/homebrew/bin/claude",
            "/opt/homebrew/Caskroom/claude-code@latest/2.1.345/claude",
            InstallManager::HomebrewCask,
            "claude-code@latest",
            Some("/opt/homebrew"),
        ),
        (
            CODEX,
            "/home/linuxbrew/.linuxbrew/bin/codex",
            "/home/linuxbrew/.linuxbrew/Cellar/codex/0.177.1/bin/codex",
            InstallManager::Homebrew,
            "codex",
            Some("/home/linuxbrew/.linuxbrew"),
        ),
        (
            CLAUDE,
            NVM_CLAUDE_LINK,
            NVM_CLAUDE,
            InstallManager::Npm,
            "@anthropic-ai/claude-code",
            Some(NVM_PREFIX),
        ),
        (
            CODEX,
            "/Users/ada/Library/pnpm/codex",
            "/Users/ada/Library/pnpm/global/5/node_modules/.pnpm/@openai+codex@0.179.0/node_modules/@openai/codex/bin/codex.js",
            InstallManager::Pnpm,
            "@openai/codex",
            None,
        ),
        (
            CODEX,
            "/Users/ada/Library/pnpm/codex",
            "/Users/ada/Library/pnpm/codex",
            InstallManager::Pnpm,
            "@openai/codex",
            None,
        ),
        (
            CODEX,
            "/Users/ada/Library/pnpm/bin/codex",
            "/Users/ada/Library/pnpm/bin/codex",
            InstallManager::Pnpm,
            "@openai/codex",
            None,
        ),
        (
            CLAUDE,
            "/home/ada/.local/share/pnpm/bin/claude",
            "/home/ada/.local/share/pnpm/bin/claude",
            InstallManager::Pnpm,
            "@anthropic-ai/claude-code",
            None,
        ),
        (
            CODEX,
            "/Users/ada/.bun/bin/codex",
            "/Users/ada/.bun/install/global/node_modules/@openai/codex/bin/codex.js",
            InstallManager::Bun,
            "@openai/codex",
            None,
        ),
        (
            CODEX,
            "/home/ada/.yarn/bin/codex",
            "/home/ada/.config/yarn/global/node_modules/@openai/codex/bin/codex.js",
            InstallManager::Yarn,
            "@openai/codex",
            None,
        ),
        (
            CODEX,
            "/Users/ada/.volta/bin/codex",
            "/Users/ada/.volta/bin/volta-shim",
            InstallManager::Volta,
            "@openai/codex",
            None,
        ),
        (
            CODEX,
            "/home/ada/.local/share/vite-plus/bin/codex",
            "/home/ada/.local/share/vite-plus/packages/@openai/codex/bin/codex.js",
            InstallManager::VitePlus,
            "@openai/codex",
            None,
        ),
        (
            CODEX,
            "/home/ada/.local/share/mise/installs/codex/0.177.1/bin/codex",
            "/home/ada/.local/share/mise/installs/codex/0.177.1/bin/codex",
            InstallManager::Mise,
            "codex",
            None,
        ),
        (
            CODEX,
            "/home/ada/.local/share/mise/installs/node/26.13.0/bin/codex",
            "/home/ada/.local/share/mise/installs/node/26.13.0/lib/node_modules/@openai/codex/bin/codex.js",
            InstallManager::Npm,
            "@openai/codex",
            Some("/home/ada/.local/share/mise/installs/node/26.13.0"),
        ),
        (
            CLAUDE,
            "/usr/bin/claude",
            "/usr/bin/claude",
            InstallManager::Unknown,
            "@anthropic-ai/claude-code",
            None,
        ),
        (
            CODEX,
            "/usr/local/bin/codex",
            "/usr/local/bin/codex",
            InstallManager::Unknown,
            "@openai/codex",
            None,
        ),
    ];
    for (provider, on_path, resolved, manager, package, prefix) in cases {
        let install = detect_install(*provider, on_path, resolved);
        assert_eq!(install.manager, *manager, "{resolved}");
        assert_eq!(install.package, *package, "{resolved}");
        assert_eq!(install.prefix.as_deref(), *prefix, "{resolved}");
    }
}

fn command(install: &Install, latest: Option<&str>, pnpm_allow_build: bool) -> Option<String> {
    let context = CommandContext {
        on_path: CLAUDE_LAUNCHER,
        latest,
        pnpm_allow_build,
    };
    update_command(install, &context).map(|argv| display_command(&argv))
}

#[test]
fn registry_installs_name_the_version_the_card_showed() {
    let npm_claude = detect_install(CLAUDE, NVM_CLAUDE_LINK, NVM_CLAUDE);
    assert_eq!(
        command(&npm_claude, Some("2.1.353"), false).as_deref(),
        Some("npm install -g --prefix /Users/ada/.nvm/versions/node/v26.13.0 --allow-scripts=@anthropic-ai/claude-code @anthropic-ai/claude-code@2.1.353")
    );
    let npm_codex = detect_install(
        CODEX,
        "/u/bin/codex",
        "/u/lib/node_modules/@openai/codex/bin/codex.js",
    );
    assert_eq!(
        command(&npm_codex, Some("0.179.0"), false).as_deref(),
        Some("npm install -g --prefix /u @openai/codex@0.179.0"),
        "Codex ships no install script, so npm needs no permission"
    );
    assert_eq!(
        command(&npm_codex, None, false).as_deref(),
        Some("npm install -g --prefix /u @openai/codex@latest"),
        "without a known version (the lookup failed) the dist-tag stands in"
    );

    let pnpm = |provider| {
        detect_install(
            provider,
            "/Users/ada/Library/pnpm/x",
            "/Users/ada/Library/pnpm/global/5/node_modules/x/y.js",
        )
    };
    assert_eq!(
        command(&pnpm(CLAUDE), Some("2.1.353"), true).as_deref(),
        Some(
            "pnpm add -g --allow-build=@anthropic-ai/claude-code @anthropic-ai/claude-code@2.1.353"
        )
    );
    assert_eq!(
        command(&pnpm(CLAUDE), Some("2.1.353"), false).as_deref(),
        Some("pnpm add -g @anthropic-ai/claude-code@2.1.353"),
        "a pnpm whose `add` lacks the option gets none"
    );
    assert_eq!(
        command(&pnpm(CODEX), Some("0.179.0"), true).as_deref(),
        Some("pnpm add -g @openai/codex@0.179.0")
    );

    let at = |on: &str, resolved: &str| detect_install(CODEX, on, resolved);
    assert_eq!(
        command(
            &at(
                "/u/.bun/bin/codex",
                "/u/.bun/install/global/node_modules/@openai/codex/x.js"
            ),
            Some("0.179.0"),
            false
        )
        .as_deref(),
        Some("bun add -g @openai/codex@0.179.0")
    );
    assert_eq!(
        command(
            &at(
                "/u/.yarn/bin/codex",
                "/u/.config/yarn/global/node_modules/@openai/codex/x.js"
            ),
            Some("0.179.0"),
            false
        )
        .as_deref(),
        Some("yarn global add @openai/codex@0.179.0")
    );
    assert_eq!(
        command(
            &at("/u/.volta/bin/codex", "/u/.volta/bin/volta-shim"),
            Some("0.179.0"),
            false
        )
        .as_deref(),
        Some("volta install @openai/codex@0.179.0")
    );
    assert_eq!(
        command(
            &at(
                "/u/.local/share/vite-plus/bin/codex",
                "/u/.local/share/vite-plus/packages/@openai/codex/x.js"
            ),
            Some("0.179.0"),
            false
        )
        .as_deref(),
        Some("vp update -g @openai/codex"),
        "Vite+ keeps the version range it recorded at install time"
    );
}

#[test]
fn vendor_and_homebrew_installs_use_their_own_upgrade() {
    let native = detect_install(CLAUDE, CLAUDE_LAUNCHER, CLAUDE_NATIVE);
    assert_eq!(
        command(&native, Some("2.1.353"), false).as_deref(),
        Some("/Users/ada/.local/bin/claude update"),
        "the launcher on PATH, as `claude update` would run"
    );
    let cask = detect_install(CODEX, CODEX_CASK_LINK, CODEX_CASK);
    assert_eq!(
        command(&cask, Some("0.179.0"), false).as_deref(),
        Some("brew upgrade --cask codex")
    );
    let formula = detect_install(
        CODEX,
        "/b/codex",
        "/home/linuxbrew/.linuxbrew/Cellar/codex/0.1/bin/codex",
    );
    assert_eq!(
        command(&formula, None, false).as_deref(),
        Some("brew upgrade codex")
    );
    let unknown = detect_install(CODEX, "/usr/local/bin/codex", "/usr/local/bin/codex");
    assert_eq!(command(&unknown, Some("0.179.0"), false), None);
}

#[test]
fn mise_upgrades_only_inside_the_requested_versions() {
    let mut mise = detect_install(CODEX, "/u/.local/share/mise/shims/codex", "/u/mise");
    assert_eq!(
        command(&mise, Some("0.179.0"), false),
        None,
        "with an unknown request Bruhs cannot tell what `mise upgrade` would do"
    );
    mise.mise_request = Some("latest".into());
    assert_eq!(
        command(&mise, Some("0.179.0"), false).as_deref(),
        Some("mise upgrade codex")
    );
    mise.mise_request = Some("0.179".into());
    assert_eq!(
        command(&mise, Some("0.179.0"), false).as_deref(),
        Some("mise upgrade codex")
    );
    mise.mise_request = Some("0.17".into());
    assert_eq!(command(&mise, Some("0.179.0"), false), None);
    assert_eq!(
        manual_hint(CODEX, &mise, Some("0.179.0"), "/u/.local/share/mise/shims/codex"),
        "Codex 0.179.0 is out, but your mise config asks for codex 0.17. Run `mise upgrade --bump codex` to move the request to the newest version."
    );
}

#[test]
fn manual_hints_say_why_bruhs_cannot_update() {
    let unknown = detect_install(CLAUDE, "/usr/bin/claude", "/usr/bin/claude");
    assert_eq!(
        manual_hint(CLAUDE, &unknown, Some("2.1.353"), "/usr/bin/claude"),
        "Claude Code 2.1.353 is out. Bruhs doesn't know which installer put /usr/bin/claude there, so update it the way you installed it."
    );
    assert_eq!(
        manual_hint(CLAUDE, &unknown, None, "/usr/bin/claude"),
        "Bruhs doesn't know which installer put /usr/bin/claude there, so update it the way you installed it."
    );
}

#[test]
fn installer_output_is_cut_for_the_settings_card() {
    assert_eq!(
        last_output_line("one\n\u{1b}[32m==> Upgrading codex\u{1b}[0m\r\n\n").as_deref(),
        Some("==> Upgrading codex")
    );
    assert_eq!(last_output_line("50%\r75%\r100%").as_deref(), Some("100%"));
    assert_eq!(last_output_line("  \n"), None);
    let long = "x".repeat(LAST_LINE_CHARS * 3);
    assert_eq!(
        last_output_line(&long).unwrap().chars().count(),
        LAST_LINE_CHARS
    );

    let lines: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    let tail = output_tail(&lines);
    assert_eq!(tail.lines().count(), RUN_OUTPUT_LINES);
    assert!(tail.ends_with("line 200"), "{tail}");
    let wide = "é".repeat(RUN_OUTPUT_BYTES);
    let tail = output_tail(&wide);
    assert!(tail.len() <= RUN_OUTPUT_BYTES, "{}", tail.len());
    assert!(
        tail.starts_with('é'),
        "a single endless line is cut on a character boundary"
    );
    assert_eq!(output_tail("  ok \n"), "ok");
}

#[test]
fn the_installer_timeout_covers_the_largest_download_at_the_slowest_planned_connection() {
    assert_eq!(UPDATE_TIMEOUT_MS, 1_208_000);
    assert_eq!(installer_timed_out_message(), "Bruhs stopped the installer after 20 minutes without an answer. Check your connection, then update again.");
}

fn provider(p: AgentProvider, installed: Option<&str>, latest: Option<&str>) -> ProviderUpdate {
    let install = installed.map(|_| detect_install(p, CODEX_CASK_LINK, CODEX_CASK));
    ProviderUpdate {
        provider: p,
        state: ProviderUpdateState::Unknown,
        installed: installed.map(String::from),
        latest: latest.map(String::from),
        binary_path: installed.map(|_| CODEX_CASK.into()),
        update_command: install.as_ref().and_then(|i| {
            update_command(
                i,
                &CommandContext {
                    latest,
                    ..CommandContext::default()
                },
            )
        }),
        install,
        manual_hint: None,
        compat: None,
        error: None,
    }
    .settle()
}

#[test]
fn provider_state_follows_the_versions() {
    assert_eq!(
        provider(CODEX, None, Some("1.0.0")).state,
        ProviderUpdateState::NotInstalled
    );
    assert_eq!(
        provider(CODEX, Some("0.177.1"), Some("0.179.0")).state,
        ProviderUpdateState::Outdated
    );
    assert_eq!(
        provider(CODEX, Some("0.179.0"), Some("0.179.0")).state,
        ProviderUpdateState::UpToDate
    );
    assert_eq!(
        provider(CODEX, Some("0.180.0"), Some("0.179.0")).state,
        ProviderUpdateState::UpToDate,
        "installed newer than the source (a pre-release build) is current"
    );
    assert_eq!(
        provider(CODEX, Some("0.177.1"), None).state,
        ProviderUpdateState::Unknown
    );
    assert_eq!(
        provider(CODEX, Some("0.177.1"), Some("0.179.0")).status_line(),
        "0.177.1 → 0.179.0 via Homebrew"
    );
    assert!(provider(CODEX, Some("0.179.0"), Some("0.179.0"))
        .compat_warning()
        .is_none());
    let (title, message) = provider(CODEX, Some("0.43.0"), Some("0.179.0"))
        .compat_warning()
        .unwrap();
    assert_eq!(title, "Bruhs can't run chats on this version");
    assert_eq!(
        message,
        "Bruhs needs Codex 0.161.0 or newer to start chats; 0.43.0 is installed."
    );
}

#[test]
fn updates_that_would_make_bruhs_worse_are_held_back() {
    let still_blocked = provider(CODEX, Some("0.42.0"), Some("0.43.0"));
    assert!(
        still_blocked.can_update_here(),
        "a newer version that is still not ready, but no worse, is offered"
    );
    assert!(!still_blocked.held_back());

    assert!(holds_back(Some(Compat::Ready), Some(Compat::Blocked)));
    assert!(holds_back(Some(Compat::Partial), Some(Compat::Blocked)));
    assert!(!holds_back(Some(Compat::Blocked), Some(Compat::Partial)));
    assert!(!holds_back(None, Some(Compat::Blocked)));
    assert!(!holds_back(Some(Compat::Ready), None));
    assert_eq!(
        held_hint(CODEX, "0.150.0"),
        "Codex 0.150.0 is out, but this Bruhs build can't run chats on it. Update Bruhs first."
    );
}

fn app(state: AppUpdateState) -> AppUpdate {
    AppUpdate {
        state,
        built_commit: Some("3c5dfc3aaaaaaa".into()),
        remote_commit: Some("e723466bbbbbbb".into()),
        remote_branch: Some("origin/main".into()),
        local_branch: None,
        repo_root: Some("/Users/a/bruhs ai".into()),
        command: None,
        error: None,
        release: None,
    }
}

fn run(id: u64, p: AgentProvider, phase: RunPhase, outcome: Option<RunOutcome>) -> ProviderRun {
    ProviderRun {
        id,
        provider: p,
        phase,
        started_at: EpochMs::saturating_from_i64(1),
        finished_at: None,
        command: Some("brew upgrade --cask codex".into()),
        last_line: None,
        from_version: Some("0.177.1".into()),
        to_version: Some("0.179.0".into()),
        outcome,
        message: None,
        output: String::new(),
    }
}

#[test]
fn report_summarizes_what_is_behind_and_what_runs() {
    let report = UpdatesReport {
        checked_at: EpochMs::saturating_from_i64(1_000),
        online: true,
        providers: vec![
            provider(CODEX, Some("0.177.1"), Some("0.179.0")),
            provider(CLAUDE, Some("2.1.352"), Some("2.1.352")),
        ],
        app: app(AppUpdateState::Behind),
        runs: vec![],
    };
    assert!(report.has_updates());
    assert_eq!(report.updatable_providers(), vec![CODEX]);
    assert!(report.skipped_providers().is_empty());
    assert_eq!(sidebar_label(&report), "Update");
    assert_eq!(
        report.summary(),
        "Update 1 provider\nCodex 0.177.1 → 0.179.0 via Homebrew\nbruhs: new commits on the remote"
    );
    assert!(report.is_fresh(EpochMs::saturating_from_i64(1_000 + CHECK_TTL_MS - 1)));
    assert!(!report.is_fresh(EpochMs::saturating_from_i64(1_000 + CHECK_TTL_MS)));
    let mut failed = report.clone();
    failed.providers[1].error = Some("offline".into());
    assert!(!failed.is_fresh(EpochMs::saturating_from_i64(1_000 + FAILED_CHECK_TTL_MS)));

    let running = UpdatesReport {
        runs: vec![run(1, CODEX, RunPhase::Installing, None)],
        ..report.clone()
    };
    assert!(running.updatable_providers().is_empty());
    assert_eq!(
        running.skipped_providers(),
        vec![(CODEX, "already updating")]
    );
    assert_eq!(
        running_label(&running.runs).as_deref(),
        Some("Codex: installing")
    );
    let two = [
        run(1, CODEX, RunPhase::Installing, None),
        run(2, CLAUDE, RunPhase::Waiting, None),
    ];
    assert_eq!(
        running_label(&two).as_deref(),
        Some("2 CLI updates running")
    );
    assert_eq!(confirm_title(2), "Update 2 providers?");

    let rebuild = UpdatesReport {
        providers: vec![],
        app: app(AppUpdateState::RebuildNeeded),
        ..report
    };
    assert_eq!(sidebar_label(&rebuild), "Rebuild bruhs");
}

#[test]
fn run_pills_and_steps_read_in_a_few_words() {
    let done = |outcome| run(3, CODEX, RunPhase::Finished, Some(outcome));
    assert_eq!(
        done(RunOutcome::Updated).pill_label(),
        "Codex is now 0.179.0"
    );
    assert_eq!(
        done(RunOutcome::AlreadyCurrent).pill_label(),
        "Codex was already current"
    );
    assert_eq!(
        done(RunOutcome::Unchanged).pill_label(),
        "Codex didn't change"
    );
    assert_eq!(
        done(RunOutcome::Failed).pill_label(),
        "Couldn't update Codex"
    );
    assert_eq!(
        run(3, CODEX, RunPhase::Preparing, None).pill_label(),
        "Codex: preparing"
    );
    assert!(done(RunOutcome::Failed).needs_attention());
    assert!(done(RunOutcome::Unchanged).needs_attention());
    assert!(!done(RunOutcome::Updated).needs_attention());

    let step = |phase| run(4, CODEX, phase, None).phase_line();
    assert_eq!(
        step(RunPhase::Preparing),
        "Finding the installer and the newest version"
    );
    assert_eq!(
        step(RunPhase::Waiting),
        "Waiting for another update through the same installer"
    );
    assert_eq!(
        step(RunPhase::Installing),
        "Installer started: brew upgrade --cask codex"
    );
    assert_eq!(step(RunPhase::Confirming), "Reading the installed version");
    let mut installing = run(4, CODEX, RunPhase::Installing, None);
    installing.last_line = Some("==> Upgrading codex".into());
    assert_eq!(installing.phase_line(), "==> Upgrading codex");
    installing.last_line = None;
    installing.command = None;
    assert_eq!(installing.phase_line(), "Installing");
}

#[test]
fn run_results_say_what_happened() {
    assert_eq!(updated_message(CODEX, "0.179.0"), "Codex is now 0.179.0.");
    assert_eq!(
        already_current_message(CODEX, Some("0.179.0")),
        "Codex 0.179.0 is already the newest version."
    );
    assert_eq!(
        already_current_message(CODEX, None),
        "Codex is already the newest version."
    );
    assert_eq!(
        unchanged_message(
            CODEX,
            InstallManager::Npm,
            Some("0.177.1"),
            Some("0.178.0"),
            Some("0.179.0")
        ),
        "Codex moved to 0.178.0, but 0.179.0 is still newer."
    );
    assert_eq!(
        unchanged_message(
            CODEX,
            InstallManager::Npm,
            Some("0.177.1"),
            Some("0.177.1"),
            Some("0.179.0")
        ),
        "The installer finished, but Codex is still 0.177.1."
    );
    assert_eq!(
        unchanged_message(CODEX, InstallManager::HomebrewCask, Some("0.177.1"), Some("0.177.1"), Some("0.179.0")),
        "The installer finished, but Codex is still 0.177.1. Homebrew may be using a package list from up to a day ago: run `brew update`, then update again."
    );
    assert_eq!(
        installer_failed_message(Some(3), "npm error network request failed"),
        "The installer failed with exit code 3: npm error network request failed"
    );
    assert_eq!(
        installer_failed_message(Some(1), ""),
        "The installer failed with exit code 1."
    );
    assert_eq!(
        installer_failed_message(None, "Killed"),
        "The installer was stopped by a signal: Killed"
    );
}

#[test]
fn report_round_trips_through_json() {
    let report = UpdatesReport {
        checked_at: EpochMs::saturating_from_i64(5),
        online: true,
        providers: vec![provider(CODEX, Some("0.177.1"), Some("0.179.0"))],
        app: app(AppUpdateState::UpToDate),
        runs: vec![run(1, CODEX, RunPhase::Finished, Some(RunOutcome::Updated))],
    };
    let json = serde_json::to_string(&report).unwrap();
    assert_eq!(
        serde_json::from_str::<UpdatesReport>(&json).unwrap(),
        report
    );
    assert!(json.contains("\"state\":\"outdated\""));
    assert!(json.contains("\"manager\":\"homebrew_cask\""));
    assert!(json.contains("\"compat\":\"ready\""));
    assert!(json.contains("\"phase\":\"finished\""));
}

#[test]
fn external_runtimes_never_get_package_manager_update_commands() {
    for provider in [
        AgentProvider::Cursor,
        AgentProvider::Antigravity,
        AgentProvider::Grok,
        AgentProvider::OpenCode,
    ] {
        assert!(!managed_provider(provider));
        assert_eq!(npm_package(provider), None);
        let install = detect_install(
            provider,
            "/opt/homebrew/bin/runtime",
            "/opt/homebrew/lib/node_modules/runtime/bin",
        );
        assert_eq!(install.manager, InstallManager::Unknown);
        assert_eq!(update_command(&install, &CommandContext::default()), None);
        assert_eq!(compat(provider, "1.2.3"), None);
    }
}

#[test]
fn app_commands_respect_the_branch() {
    assert_eq!(
        app_update_command(
            "/Users/a/bruhs ai",
            AppUpdateState::Behind,
            true,
            "scripts/dev.sh"
        )
        .as_deref(),
        Some("cd '/Users/a/bruhs ai' && git pull --ff-only && scripts/dev.sh")
    );
    assert_eq!(
        app_update_command("/r", AppUpdateState::Behind, false, "x"),
        None
    );
    assert_eq!(
        app_update_command("/r", AppUpdateState::RebuildNeeded, false, "scripts/dev.sh").as_deref(),
        Some("cd /r && scripts/dev.sh")
    );
    assert_eq!(
        app_update_command("/r", AppUpdateState::UpToDate, true, "x"),
        None
    );
    assert_eq!(
        app(AppUpdateState::Behind).status_line(),
        "Built from 3c5dfc3. origin/main is at e723466: pull and rebuild."
    );
    let branch = AppUpdate {
        local_branch: Some("feat/x".into()),
        ..app(AppUpdateState::Behind)
    };
    assert_eq!(
        branch.status_line(),
        "Built from 3c5dfc3 on feat/x. origin/main is at e723466: merge or rebase when you are ready, then rebuild."
    );
}

#[test]
fn ls_remote_head_names_the_default_branch() {
    let out = "ref: refs/heads/main\tHEAD\n3ccb33d805c224d272b479e68a9b51863c2d8191\tHEAD\n";
    assert_eq!(
        parse_ls_remote_head(out),
        Some((
            "main".into(),
            "3ccb33d805c224d272b479e68a9b51863c2d8191".into()
        ))
    );
    assert_eq!(
        parse_ls_remote_head("3ccb33d805c224d272b479e68a9b51863c2d8191\tHEAD\n"),
        None
    );
    assert_eq!(parse_ls_remote_head(""), None);
}

#[test]
fn release_assets_and_checksums_are_read_exactly() {
    assert_eq!(
        release_asset_names("arm64"),
        (
            "Bruhs-macOS-arm64.dmg".to_string(),
            "Bruhs-macOS-arm64.zip".to_string()
        )
    );
    let hash = "a".repeat(64);
    let sums = format!(
        "{hash}  Bruhs-macOS-arm64.zip\n{}  Bruhs-macOS-arm64.dmg\n",
        "b".repeat(64)
    );
    assert_eq!(
        checksum_for(&sums, "Bruhs-macOS-arm64.zip"),
        Some(hash.clone())
    );
    assert_eq!(
        checksum_for(&format!("{hash} *Bruhs.zip"), "Bruhs.zip"),
        Some(hash)
    );
    assert_eq!(checksum_for(&sums, "Bruhs-macOS-x86_64.zip"), None);
    assert_eq!(checksum_for("short  Bruhs.zip", "Bruhs.zip"), None);
}

#[test]
fn a_packaged_build_reads_like_a_release() {
    let release = |state, latest: Option<&str>| AppUpdate {
        release: Some(ReleaseUpdate {
            current_version: "0.1.0".into(),
            latest_version: latest.map(String::from),
            release_url: Some("https://github.com/bruhs-dev/bruhs-ai/releases/tag/v0.2.0".into()),
            download_url: latest.map(|_| "https://example.invalid/Bruhs-macOS-arm64.zip".into()),
            sha256: latest.map(|_| "c".repeat(64)),
        }),
        ..app(state)
    };
    assert_eq!(
        release(AppUpdateState::UpToDate, Some("0.1.0")).status_line(),
        "Bruhs v0.1.0 is the latest release."
    );
    let behind = release(AppUpdateState::Behind, Some("0.2.0"));
    assert_eq!(behind.status_line(), "Bruhs v0.1.0 → v0.2.0");
    assert!(behind.installable_release().is_some());
    assert!(release(AppUpdateState::UpToDate, Some("0.1.0"))
        .installable_release()
        .is_none());
    let report = UpdatesReport {
        checked_at: EpochMs::saturating_from_i64(1),
        online: true,
        providers: vec![],
        app: behind,
        runs: vec![],
    };
    assert_eq!(report.summary(), "Bruhs v0.2.0 is out");
    assert_eq!(sidebar_label(&report), "Update Bruhs");
}

#[test]
fn release_notes_link_to_the_versions_changelog_entry() {
    assert_eq!(
        release_notes_url("0.1.1"),
        "https://bruhs.ai/changelog#v0.1.1"
    );
    assert_eq!(
        release_notes_url("v0.2.0"),
        "https://bruhs.ai/changelog#v0.2.0"
    );
    let release = ReleaseUpdate {
        current_version: "0.1.0".into(),
        latest_version: Some("0.1.1".into()),
        release_url: Some("https://github.com/bruhs-dev/bruhs-ai/releases/tag/v0.1.1".into()),
        download_url: None,
        sha256: None,
    };
    assert_eq!(
        release.notes_url().as_deref(),
        Some("https://bruhs.ai/changelog#v0.1.1")
    );
    let unknown = ReleaseUpdate {
        latest_version: None,
        ..release
    };
    assert_eq!(unknown.notes_url(), None);
}

#[test]
fn installed_release_is_the_packaged_version_and_none_from_source() {
    let mut report = UpdatesReport {
        checked_at: EpochMs::saturating_from_i64(1_000),
        online: true,
        providers: vec![],
        app: app(AppUpdateState::UpToDate),
        runs: vec![],
    };
    report.app.release = None;
    assert_eq!(report.installed_release(), None);
    report.app.release = Some(ReleaseUpdate {
        current_version: "0.1.1".into(),
        latest_version: Some("0.1.1".into()),
        release_url: None,
        download_url: None,
        sha256: None,
    });
    assert_eq!(report.installed_release(), Some("0.1.1"));
}
