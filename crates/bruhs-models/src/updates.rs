//! Update checks for the provider CLIs and the app: the report the server
//! sends to the web, the desktop builds in process, and the pure rules both
//! follow: which installer owns a CLI, the command that updates it, the compatibility ranges, and
//! the steps and messages of a run.
//!
//! The I/O (running `--version`, asking a registry, `git ls-remote`, running
//! an installer) lives in `bruhs_core::updates`. Nothing here touches the
//! filesystem: install detection reads paths as text.

use serde::{Deserialize, Serialize};

use crate::agent::AgentProvider;
use crate::time::EpochMs;

/// How long to cache a report after every lookup succeeds.
pub const CHECK_TTL_MS: i64 = 60 * 60 * 1000;
/// How long to wait before retrying a report with a failed lookup.
pub const FAILED_CHECK_TTL_MS: i64 = 60 * 1000;
/// How often an open client refreshes provider status.
pub const POLL_INTERVAL_MS: u32 = 5 * 60 * 1000;
/// How often a client asks while an update runs.
pub const RUN_POLL_INTERVAL_MS: u32 = 1000;
const LARGEST_INSTALLER_DOWNLOAD_BYTES: u64 = 340_000_000;
const SLOWEST_PLANNED_BYTES_PER_SEC: u64 = 312_500;
const INSTALLER_SETUP_SECS: u64 = 120;
/// How long an installer may run before Bruhs stops it: the largest
/// download at the slowest planned speed, plus setup (20 minutes 8 seconds).
/// Long enough not to cut a slow but working download, short enough that a
/// hung installer does not hold the installer queue for the rest of the day.
///
/// - Largest download, 340,000,000 bytes rounded up: Claude Code's native
///   binary for macOS arm64 was 332,306,800 bytes and its npm platform
///   package 157,098,622 bytes; the Codex cask archive was 170,613,867
///   bytes (all read 2026-12-17).
/// - Slowest planned connection: 2.5 Mbit/s (312,500 bytes a second).
/// - Setup, 120 seconds: the work besides the download, such as Homebrew's
///   own `brew update` before an upgrade, npm or pnpm resolving and
///   linking, or a native installer swapping its launcher.
pub const UPDATE_TIMEOUT_MS: u64 =
    (LARGEST_INSTALLER_DOWNLOAD_BYTES / SLOWEST_PLANNED_BYTES_PER_SEC + INSTALLER_SETUP_SECS)
        * 1000;
/// Lines of installer output kept with a run. A failure box on the settings
/// card scrolls 160 px (about nine lines); the end of npm's and Homebrew's
/// error reports, with the lines that led to them, fits in 40.
pub const RUN_OUTPUT_LINES: usize = 40;
/// Bytes of installer output kept with a run, for output with very long
/// lines (progress bars that never print a newline).
pub const RUN_OUTPUT_BYTES: usize = 8 * 1024;
/// Characters of the installer's newest line kept while it runs: the
/// progress row is one line in a settings card about 90 monospace characters
/// wide, and the sidebar tooltip repeats it after the CLI's name.
pub const LAST_LINE_CHARS: usize = 120;
/// How long a successful run stays in the sidebar: its pill reads in about
/// two seconds once noticed, and it appears while the person is looking
/// elsewhere.
pub const SUCCESS_VISIBLE_MS: i64 = 5_000;

/// How provider updates affect new and running sessions.
pub const PROVIDER_UPDATE_SESSION_NOTE: &str =
    "New sessions use the updates. Running chats keep their versions.";

/// Whether bruhs owns CLI compatibility checks and update commands.
pub fn managed_provider(provider: AgentProvider) -> bool {
    matches!(provider, AgentProvider::Claude | AgentProvider::Codex)
}

/// The npm package for a managed CLI. External runtimes update through their own installer.
pub fn npm_package(provider: AgentProvider) -> Option<&'static str> {
    match provider {
        AgentProvider::Claude => Some("@anthropic-ai/claude-code"),
        AgentProvider::Codex => Some("@openai/codex"),
        AgentProvider::Cursor
        | AgentProvider::Antigravity
        | AgentProvider::Grok
        | AgentProvider::OpenCode
        | AgentProvider::Acp => None,
    }
}

/// The executable on `PATH` (also the mise tool name).
pub fn binary_name(provider: AgentProvider) -> &'static str {
    match provider {
        AgentProvider::Claude => "claude",
        AgentProvider::Codex => "codex",
        AgentProvider::Cursor => "cursor-agent",
        AgentProvider::Antigravity => "agy",
        AgentProvider::Grok => "grok",
        AgentProvider::OpenCode => "opencode",
        AgentProvider::Acp => "acp",
    }
}

/// The name people know the CLI by.
pub fn provider_cli_label(provider: AgentProvider) -> &'static str {
    provider.label()
}

// ---------------------------------------------------------------------------
// Versions
// ---------------------------------------------------------------------------

/// A dotted release number with an optional pre-release tag, as CLIs print
/// them (`2.1.319`, `0.167.0-alpha.2`). Missing parts read as zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    parts: Vec<u64>,
    pre: Option<String>,
}

impl Version {
    /// The first version-looking token in `text` (`2.1.319 (Claude Code)`,
    /// `codex-cli 0.166.0`, a cask's `0.167.0,abc`). `None` when there is no
    /// `N.N` anywhere.
    pub fn find(text: &str) -> Option<Self> {
        text.split(|c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')' | '"' | '@'))
            .find_map(|token| Self::parse(token.trim_start_matches('v')))
    }

    /// Parse exactly one `N.N[.N…][-pre][+build]` token.
    pub fn parse(token: &str) -> Option<Self> {
        let token = token.split('+').next().unwrap_or(token);
        let (core, pre) = match token.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_string())),
            Some((core, _)) => (core, None),
            None => (token, None),
        };
        let parts = core
            .split('.')
            .map(|part| part.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()?;
        (parts.len() >= 2).then_some(Self { parts, pre })
    }

    fn part(&self, index: usize) -> u64 {
        self.parts.get(index).copied().unwrap_or(0)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let core = self
            .parts
            .iter()
            .map(u64::to_string)
            .collect::<Vec<_>>()
            .join(".");
        match &self.pre {
            Some(pre) => write!(f, "{core}-{pre}"),
            None => f.write_str(&core),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    /// Numeric parts first; a release sorts after its own pre-releases.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let len = self.parts.len().max(other.parts.len());
        (0..len)
            .map(|i| self.part(i).cmp(&other.part(i)))
            .find(|order| order.is_ne())
            .unwrap_or_else(|| match (&self.pre, &other.pre) {
                (None, None) => std::cmp::Ordering::Equal,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(_), None) => std::cmp::Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

/// Whether `latest` is newer than `installed`. Unparseable text is never
/// "newer", so a registry hiccup cannot invent an update.
pub fn is_newer(latest: &str, installed: &str) -> bool {
    match (Version::find(latest), Version::find(installed)) {
        (Some(latest), Some(installed)) => latest > installed,
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Compatibility
// ---------------------------------------------------------------------------

/// How Bruhs fares when it drives a CLI version. The tiers follow the ways
/// driving a CLI goes wrong: every Bruhs feature works; chats start but a
/// feature that needs a newer flag or event is missing; or chats do not
/// start, because the CLI rejects what Bruhs passes it. Ordered from worst
/// to best, so an update can be checked never to go down.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Compat {
    /// Bruhs can't start chats with it. Earlier builds split this into two
    /// names, `unsupported` and `broken`, which still parse as this one.
    #[serde(alias = "unsupported", alias = "broken")]
    Blocked,
    /// Chats run; some Bruhs features are off.
    #[serde(alias = "limited")]
    Partial,
    /// Everything Bruhs does works.
    #[serde(alias = "supported")]
    Ready,
}

impl Compat {
    /// Whether the settings card shows a note for this version.
    pub fn warns(self) -> bool {
        self != Self::Ready
    }

    /// The note's heading.
    pub fn title(self) -> &'static str {
        match self {
            Self::Ready => "Works with Bruhs",
            Self::Partial => "Some Bruhs features are off",
            Self::Blocked => "Bruhs can't run chats on this version",
        }
    }
}

struct Needs {
    ready: &'static str,
    chats: &'static str,
}

fn needs(provider: AgentProvider) -> Option<Needs> {
    match provider {
        AgentProvider::Claude => Some(Needs {
            ready: "2.1.248",
            chats: "2.1.221",
        }),
        AgentProvider::Codex => Some(Needs {
            ready: "0.161.0",
            chats: "0.161.0",
        }),
        AgentProvider::Cursor
        | AgentProvider::Antigravity
        | AgentProvider::Grok
        | AgentProvider::OpenCode
        | AgentProvider::Acp => None,
    }
}

/// How Bruhs fares with `version` of `provider`'s CLI; `None` for a CLI
/// Bruhs does not check or text with no version in it.
///
/// Each checked CLI (stream-json Claude Code, `codex exec --json`) has two
/// floors: at or above the `ready` version every feature works; from the
/// `chats` version up to `ready` chats run with gaps; below `chats` they do
/// not start.
///
/// A floor is the first release with every flag, value and event a chat
/// under any chat setting (effort, compaction, access, lean context, model
/// options) or, for `ready`, any Bruhs feature passes or reads. Bruhs
/// doesn't drop flags an older CLI lacks, so a setting the chat floor left
/// out would fail every chat that uses it. Sources: Claude Code's
/// `CHANGELOG.md`, the `openai/codex` release notes and source, and each
/// vendor's published npm builds where the notes are silent.
pub fn compat(provider: AgentProvider, version: &str) -> Option<Compat> {
    let needs = needs(provider)?;
    let version = Version::find(version)?;
    let at_least = |floor: &str| Version::parse(floor).is_none_or(|floor| version >= floor);
    Some(if at_least(needs.ready) {
        Compat::Ready
    } else if at_least(needs.chats) {
        Compat::Partial
    } else {
        Compat::Blocked
    })
}

/// What a tier means for `installed`, and the version that fixes it. Empty
/// when nothing is wrong.
pub fn compat_message(provider: AgentProvider, compat: Compat, installed: &str) -> String {
    let Some(needs) = needs(provider) else {
        return String::new();
    };
    let label = provider_cli_label(provider);
    match compat {
        Compat::Ready => String::new(),
        Compat::Partial => format!(
            "Chats run on {label} {installed}, but some Bruhs features need {} or newer.",
            needs.ready
        ),
        Compat::Blocked => format!(
            "Bruhs needs {label} {} or newer to start chats; {installed} is installed.",
            needs.chats
        ),
    }
}

/// Whether moving from `installed` to `latest` would leave Bruhs less able
/// to drive the CLI. Bruhs only runs an update that keeps or improves what
/// works: a newer version that is still short of ready is offered (it is no
/// worse, and the next one may fix it), but one that would turn working
/// chats into failing ones waits for a Bruhs build that can drive it.
/// Unknown on either side holds nothing back.
pub fn holds_back(installed: Option<Compat>, latest: Option<Compat>) -> bool {
    matches!((installed, latest), (Some(now), Some(next)) if next < now)
}

/// What the card says when [`holds_back`] stops an update.
pub fn held_hint(provider: AgentProvider, latest: &str) -> String {
    format!(
        "{} {latest} is out, but this Bruhs build can't run chats on it. Update Bruhs first.",
        provider_cli_label(provider)
    )
}

// ---------------------------------------------------------------------------
// Who installed the CLI
// ---------------------------------------------------------------------------

/// The tool that owns a CLI install: the one whose files Bruhs would
/// replace.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum InstallManager {
    /// mise: shims in `<data>/shims`, tools in
    /// `<data>/installs/<tool>/<version>`
    /// (<https://mise.jdx.dev/directories.html>). `installs/node/...` is a
    /// Node that npm installs global packages into, so it is left to npm.
    ///
    /// `mise upgrade <tool>` installs the newest version inside the range
    /// the config asks for; moving past it is `--bump`, which edits the
    /// config, so Bruhs leaves that to the person
    /// (<https://mise.jdx.dev/cli/upgrade.html>).
    Mise,
    /// The CLI vendor's own installer: Claude Code's install script, which
    /// keeps versions in `~/.local/share/claude/versions`, or Codex's,
    /// which keeps them in `$CODEX_HOME/packages/standalone`.
    ///
    /// - Claude Code: launcher `~/.local/bin/claude` linked into
    ///   `~/.local/share/claude/versions/`
    ///   (<https://code.claude.com/docs/en/setup>); updated with
    ///   `claude update`.
    /// - Codex: `$CODEX_HOME/packages/standalone/` (`~/.codex` by default),
    ///   from the installer at <https://chatgpt.com/codex/install.sh>;
    ///   updated with `codex update` ("Update Codex to the latest version",
    ///   `codex --help`).
    ///
    /// Both updates run through the launcher on `PATH`.
    Native,
    /// Vite+: global packages in `<data>/packages`, bins in `<data>/bin`,
    /// data in `~/.local/share/vite-plus` or an older `~/.vite-plus`
    /// (<https://viteplus.dev/guide/global-cli>). Its "updates preserve the
    /// version specification recorded at installation"
    /// (<https://viteplus.dev/guide/package-management/global-packages>).
    VitePlus,
    /// Bun: `globalDir` `~/.bun/install/global`, bins `~/.bun/bin`
    /// (<https://bun.sh/docs/cli/add>). Bun runs lifecycle scripts only for
    /// trusted packages; Claude Code is on its default list from Bun 1.3.12,
    /// which a `trustedDependencies` in the global `package.json` replaces
    /// (<https://bun.com/docs/pm/lifecycle>).
    Bun,
    /// pnpm: global packages under `$PNPM_HOME/global`, bin scripts in
    /// `$PNPM_HOME` (pnpm 10) or `$PNPM_HOME/bin` (pnpm 11, seen with
    /// 11.29.1); `$PNPM_HOME` is `~/Library/pnpm` on macOS and
    /// `~/.local/share/pnpm` on Linux.
    ///
    /// pnpm 10 stopped running dependencies' lifecycle scripts by default
    /// (<https://github.com/pnpm/pnpm/releases/tag/v10.0.0>);
    /// `--allow-build` names a package that may run them
    /// (<https://pnpm.io/cli/add>). pnpm before 10 runs them anyway, and one
    /// without the option rejects it, so Bruhs passes it only when
    /// `pnpm add --help` lists it. pnpm 11 also waits a day before
    /// installing a new release by default (`minimumReleaseAge` 1440,
    /// <https://pnpm.io/blog/releases/11.0>); the exact version makes pnpm
    /// say so rather than pick an older one.
    Pnpm,
    /// Yarn 1: `~/.config/yarn/global`, bins `~/.yarn/bin`
    /// (<https://classic.yarnpkg.com/en/docs/cli/global>). Yarn 1 only:
    /// Yarn 2 removed `yarn global` (<https://yarnpkg.com/migration/guide>).
    Yarn,
    /// Volta: shims in `$VOLTA_HOME/bin`, `~/.volta` by default
    /// (<https://docs.volta.sh/advanced/installers>); updated with
    /// `volta install your-package@^14.4.3`
    /// (<https://docs.volta.sh/reference/install>).
    Volta,
    /// npm: `{prefix}/lib/node_modules/<package>`
    /// (<https://docs.npmjs.com/cli/v11/configuring-npm/folders>).
    ///
    /// `--prefix` keeps the update in the Node that holds this copy even
    /// when another Node is first on `PATH`. npm 11 runs install scripts but
    /// warns about unreviewed ones and plans to block them; for
    /// `npm install -g` it documents `--allow-scripts`
    /// (<https://docs.npmjs.com/cli/v11/commands/npm-approve-scripts>).
    Npm,
    /// Homebrew formula: `<prefix>/Cellar/<formula>`
    /// (<https://docs.brew.sh/Manpage>).
    Homebrew,
    /// Homebrew cask: `<prefix>/Caskroom/<cask>`
    /// (<https://docs.brew.sh/Manpage>).
    HomebrewCask,
    /// Not recognized.
    Unknown,
}

impl InstallManager {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mise => "mise",
            Self::Native => "native installer",
            Self::VitePlus => "Vite+",
            Self::Bun => "Bun",
            Self::Pnpm => "pnpm",
            Self::Yarn => "Yarn",
            Self::Volta => "Volta",
            Self::Npm => "npm",
            Self::Homebrew | Self::HomebrewCask => "Homebrew",
            Self::Unknown => "unknown installer",
        }
    }

    /// A stable key for lock files and queues: updates through the same
    /// installer wait for each other.
    pub fn key(self) -> &'static str {
        match self {
            Self::Mise => "mise",
            Self::Native => "native",
            Self::VitePlus => "vite-plus",
            Self::Bun => "bun",
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::Volta => "volta",
            Self::Npm => "npm",
            Self::Homebrew | Self::HomebrewCask => "homebrew",
            Self::Unknown => "unknown",
        }
    }

    /// Whether the latest version comes from Homebrew rather than npm.
    /// Homebrew compares against what it can install, which can trail npm.
    pub fn uses_homebrew(self) -> bool {
        matches!(self, Self::Homebrew | Self::HomebrewCask)
    }
}

/// Where a CLI came from.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Install {
    pub manager: InstallManager,
    /// Homebrew formula or cask, mise tool, or the npm package.
    pub package: String,
    /// npm `--prefix`, the Homebrew prefix, or Codex's `CODEX_HOME`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// mise only: the version the mise config asks for (`latest`, `0.179`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mise_request: Option<String>,
}

/// How an installer's directory holds a CLI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The resolved file is anywhere inside it (a global `node_modules`, a
    /// Cellar).
    Tree,
    /// The PATH entry sits directly in it. pnpm writes global bins as small
    /// scripts in its home, and npm on Windows as `.cmd` files in its
    /// prefix, so the resolved file is the script itself.
    Bin,
}

/// A directory an installer said is its own, when Bruhs asked it (`npm
/// prefix -g`, `pnpm root -g`, `brew --prefix`, `yarn global dir`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnedDir {
    pub manager: InstallManager,
    pub dir: String,
    pub reach: Reach,
}

/// What Bruhs knows about one CLI on `PATH`.
#[derive(Debug, Clone, Copy, Default)]
pub struct InstallProbe<'a> {
    /// The entry found on `PATH`, not resolved.
    pub on_path: &'a str,
    /// The file it runs, symlinks followed (for a mise shim: what `mise
    /// which` named).
    pub resolved: &'a str,
    /// For a mise shim, the tool `mise which --plugin` named.
    pub mise_tool: Option<&'a str>,
    /// Directories installers claimed.
    pub owned: &'a [OwnedDir],
}

fn slashed(path: &str) -> String {
    let path = path.replace('\\', "/");
    match path.trim_end_matches('/') {
        "" => "/".into(),
        trimmed => trimmed.to_string(),
    }
}

fn inside(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with('/') && rest.len() > 1)
}

fn directly_in(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|name| !name.is_empty() && !name.contains('/'))
}

/// Classify a CLI without asking any installer: documented layouts only.
pub fn detect_install(provider: AgentProvider, on_path: &str, resolved: &str) -> Install {
    classify_install(
        provider,
        &InstallProbe {
            on_path,
            resolved,
            ..InstallProbe::default()
        },
    )
}

/// The tool that owns a CLI, first rule that applies:
///
/// 1. mise named the tool behind a shim. A tool of its own is mise's; the
///    `node` tool means a package npm put into mise's Node, which the
///    next rules give to npm.
/// 2. An installer claimed the path when asked. The deepest claim wins: an
///    installer that keeps packages inside another one's tree (npm's
///    `lib/node_modules` inside Homebrew's prefix) is the one that wrote
///    those files.
/// 3. Documented layouts, for installers Bruhs could not ask.
/// 4. Unknown: Bruhs shows how to update by hand.
///
/// Paths compare with forward slashes and no trailing slash, by whole
/// components. Once mise has named the tool behind a shim, the shim says
/// nothing more: the file it runs decides. A claim on a tree covers any
/// path inside it; a claim on a bin directory covers files directly in it.
/// A Homebrew claim (`brew --prefix` + `/Cellar` or `/Caskroom`) names the
/// formula or cask in the next component and the prefix in its parent. An
/// npm claim is `{prefix}/lib/node_modules` (Unix) or
/// `{prefix}/node_modules` (Windows), or the prefix itself for a Windows
/// bin.
///
/// The documented layouts (each [`InstallManager`] variant names its own)
/// are read for installers that were not on `PATH` or did not answer.
/// Shims come first, because a shim resolves to the shim tool rather than
/// the CLI; then the vendors' own installers; then package managers'
/// global directories.
pub fn classify_install(provider: AgentProvider, probe: &InstallProbe<'_>) -> Install {
    let tool = binary_name(provider);
    let Some(package) = npm_package(provider) else {
        return install(InstallManager::Unknown, tool, None);
    };
    let resolved = slashed(probe.resolved);
    let on_path = match probe.mise_tool {
        Some(_) => resolved.clone(),
        None => slashed(probe.on_path),
    };
    if let Some(mise_tool) = probe.mise_tool.filter(|t| !t.is_empty() && *t != "node") {
        return install(InstallManager::Mise, mise_tool, None);
    }
    let claimed = probe
        .owned
        .iter()
        .map(|owned| (owned, slashed(&owned.dir)))
        .filter(|(owned, dir)| match owned.reach {
            Reach::Tree => inside(&resolved, dir),
            Reach::Bin => directly_in(&on_path, dir),
        })
        .max_by_key(|(_, dir)| dir.len());
    if let Some((owned, dir)) = claimed {
        return claimed_install(owned.manager, &dir, &resolved, package);
    }
    layout_owner(provider, &on_path, &resolved, package)
        .unwrap_or_else(|| install(InstallManager::Unknown, package, None))
}

fn install(manager: InstallManager, package: &str, prefix: Option<String>) -> Install {
    Install {
        manager,
        package: package.to_string(),
        prefix,
        mise_request: None,
    }
}

fn claimed_install(manager: InstallManager, dir: &str, resolved: &str, package: &str) -> Install {
    match manager {
        InstallManager::Homebrew | InstallManager::HomebrewCask => {
            let name = resolved
                .strip_prefix(dir)
                .and_then(|rest| rest.trim_start_matches('/').split('/').next())
                .unwrap_or(package);
            let prefix = dir.rsplit_once('/').map(|(prefix, _)| prefix.to_string());
            install(manager, name, prefix)
        }
        InstallManager::Npm => {
            let prefix = dir
                .strip_suffix("/lib/node_modules")
                .or_else(|| dir.strip_suffix("/node_modules"))
                .unwrap_or(dir);
            install(manager, package, Some(prefix.to_string()))
        }
        _ => install(manager, package, None),
    }
}

fn layout_owner(
    provider: AgentProvider,
    on_path: &str,
    resolved: &str,
    package: &str,
) -> Option<Install> {
    let tool = binary_name(provider);
    let found = |path: &str, marker: &str| path.to_lowercase().contains(marker);
    let either = |marker: &str| found(on_path, marker) || found(resolved, marker);

    if found(on_path, "/mise/shims/") {
        return Some(install(InstallManager::Mise, tool, None));
    }
    if found(on_path, "/.volta/bin/") {
        return Some(install(InstallManager::Volta, package, None));
    }
    if provider == AgentProvider::Claude && found(resolved, "/.local/share/claude/versions/") {
        return Some(install(InstallManager::Native, package, None));
    }
    if provider == AgentProvider::Codex {
        if let Some((home, _)) = resolved.split_once("/packages/standalone/") {
            return Some(install(InstallManager::Native, package, Some(home.into())));
        }
    }
    if let Some((_, rest)) = resolved.split_once("/mise/installs/") {
        let mise_tool = rest.split('/').next().unwrap_or_default();
        if !mise_tool.is_empty() && mise_tool != "node" {
            return Some(install(InstallManager::Mise, mise_tool, None));
        }
    }
    let parent = on_path
        .rsplit_once('/')
        .map_or("", |(dir, _)| dir)
        .to_lowercase();
    let pnpm_bins = [
        "/library/pnpm",
        "/library/pnpm/bin",
        "/.local/share/pnpm",
        "/.local/share/pnpm/bin",
    ];
    if pnpm_bins.iter().any(|bins| parent.ends_with(bins)) {
        return Some(install(InstallManager::Pnpm, package, None));
    }
    let package_managers = [
        ("vite-plus/bin/", InstallManager::VitePlus),
        ("vite-plus/packages/", InstallManager::VitePlus),
        ("/.bun/install/global/", InstallManager::Bun),
        ("/.bun/bin/", InstallManager::Bun),
        ("/pnpm/global/", InstallManager::Pnpm),
        ("/yarn/global/", InstallManager::Yarn),
        ("/.yarn/bin/", InstallManager::Yarn),
    ];
    if let Some((_, manager)) = package_managers.iter().find(|(marker, _)| either(marker)) {
        return Some(install(*manager, package, None));
    }
    if let Some((prefix, _)) = resolved.split_once(&format!("/lib/node_modules/{package}/")) {
        return Some(install(InstallManager::Npm, package, Some(prefix.into())));
    }
    [
        ("/Caskroom/", InstallManager::HomebrewCask),
        ("/Cellar/", InstallManager::Homebrew),
    ]
    .into_iter()
    .find_map(|(marker, manager)| {
        let (prefix, rest) = resolved.split_once(marker)?;
        let name = rest.split('/').next().filter(|name| !name.is_empty())?;
        Some(install(manager, name, Some(prefix.into())))
    })
}

fn has_install_script(package: &str) -> bool {
    package == "@anthropic-ai/claude-code"
}

/// What the update command needs beyond the install.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandContext<'a> {
    /// The CLI as found on `PATH` (the vendor installers' launcher).
    pub on_path: &'a str,
    /// The version the card offers, when known.
    pub latest: Option<&'a str>,
    /// Whether `pnpm add --help` lists `--allow-build`.
    pub pnpm_allow_build: bool,
}

/// The arguments that update `install` in place, or `None` when Bruhs
/// can't run the update.
///
/// Registry installs name the exact version the card showed, so the
/// installer either installs that version or says why it won't (a pnpm
/// `minimumReleaseAge`, an npm `min-release-age`), instead of quietly
/// settling on an older one. Installers that keep a version range of their
/// own (mise, Vite+) are asked to move within it. Each [`InstallManager`]
/// variant cites the command it gets.
///
/// Claude Code's npm package runs `node install.cjs` on `postinstall`;
/// Codex's has none (`npm view <pkg> scripts`, 2026-12-17). Package
/// managers that hold back dependency scripts are told to run Claude
/// Code's.
pub fn update_command(install: &Install, context: &CommandContext<'_>) -> Option<Vec<String>> {
    let pkg = install.package.as_str();
    let version = context
        .latest
        .and_then(Version::find)
        .map(|v| v.to_string());
    let target = format!("{pkg}@{}", version.as_deref().unwrap_or("latest"));
    let argv = |args: &[&str]| {
        args.iter()
            .map(|arg| (*arg).to_string())
            .collect::<Vec<_>>()
    };
    Some(match install.manager {
        InstallManager::Unknown => return None,
        InstallManager::Mise => {
            let request = install.mise_request.as_deref()?;
            let latest = version.as_deref()?;
            let covered = request == "latest"
                || latest == request
                || latest.starts_with(&format!("{request}."));
            if !covered {
                return None;
            }
            argv(&["mise", "upgrade", pkg])
        }
        InstallManager::Native => argv(&[context.on_path, "update"]),
        InstallManager::VitePlus => argv(&["vp", "update", "-g", pkg]),
        InstallManager::Bun => argv(&["bun", "add", "-g", &target]),
        InstallManager::Pnpm => {
            let mut args = argv(&["pnpm", "add", "-g"]);
            if context.pnpm_allow_build && has_install_script(pkg) {
                args.push(format!("--allow-build={pkg}"));
            }
            args.push(target);
            args
        }
        InstallManager::Yarn => argv(&["yarn", "global", "add", &target]),
        InstallManager::Volta => argv(&["volta", "install", &target]),
        InstallManager::Npm => {
            let mut args = argv(&["npm", "install", "-g"]);
            if let Some(prefix) = &install.prefix {
                args.extend(["--prefix".to_string(), prefix.clone()]);
            }
            if has_install_script(pkg) {
                args.push(format!("--allow-scripts={pkg}"));
            }
            args.push(target);
            args
        }
        InstallManager::HomebrewCask => argv(&["brew", "upgrade", "--cask", pkg]),
        InstallManager::Homebrew => argv(&["brew", "upgrade", pkg]),
    })
}

/// What the card says when Bruhs can't run the update itself.
pub fn manual_hint(
    provider: AgentProvider,
    install: &Install,
    latest: Option<&str>,
    path: &str,
) -> String {
    let out = latest.map(|v| format!("{} {v} is out", provider_cli_label(provider)));
    match (install.manager, install.mise_request.as_deref()) {
        (InstallManager::Mise, Some(request)) => format!(
            "{}, but your mise config asks for {tool} {request}. Run `mise upgrade --bump {tool}` to move the request to the newest version.",
            out.unwrap_or_else(|| "A newer version may be out".into()),
            tool = install.package
        ),
        (InstallManager::Mise, None) => format!(
            "{}mise chooses which {} runs here. Run `mise upgrade {}` in a terminal.",
            out.map(|out| format!("{out}. ")).unwrap_or_default(),
            binary_name(provider),
            install.package
        ),
        _ => format!(
            "{}Bruhs doesn't know which installer put {path} there, so update it the way you installed it.",
            out.map(|out| format!("{out}. ")).unwrap_or_default()
        ),
    }
}

/// argv as one line to show or copy; arguments with spaces are quoted.
pub fn display_command(argv: &[String]) -> String {
    argv.iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains(|c: char| c.is_whitespace() || c == '\'') {
                format!("'{}'", arg.replace('\'', r"'\''"))
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The installer's newest non-empty line without terminal control codes,
/// cut to [`LAST_LINE_CHARS`].
pub fn last_output_line(output: &str) -> Option<String> {
    let line = output
        .split(['\n', '\r'])
        .map(strip_ansi)
        .map(|line| line.trim().to_string())
        .rfind(|line| !line.is_empty())?;
    Some(line.chars().take(LAST_LINE_CHARS).collect())
}

/// The end of installer output kept with a run: the last
/// [`RUN_OUTPUT_LINES`] lines, then at most [`RUN_OUTPUT_BYTES`].
pub fn output_tail(output: &str) -> String {
    let trimmed = output.trim();
    let mut start = trimmed
        .rmatch_indices('\n')
        .nth(RUN_OUTPUT_LINES - 1)
        .map_or(0, |(at, _)| at + 1);
    if trimmed.len() - start > RUN_OUTPUT_BYTES {
        start = trimmed.len() - RUN_OUTPUT_BYTES;
        while !trimmed.is_char_boundary(start) {
            start += 1;
        }
    }
    trimmed[start..].to_string()
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        if !c.is_control() || c == '\t' {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Provider status
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ProviderUpdateState {
    /// The CLI is not on `PATH`.
    NotInstalled,
    UpToDate,
    Outdated,
    /// Installed, but the latest version is unknown (a failed lookup, or
    /// checks are off).
    Unknown,
}

/// One provider CLI: what is installed, what is current, and how to update.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderUpdate {
    pub provider: AgentProvider,
    pub state: ProviderUpdateState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
    /// The binary after following symlinks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binary_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<Install>,
    /// argv that updates it; `None` when it updates by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_command: Option<Vec<String>>,
    /// What to do by hand, when there is no command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual_hint: Option<String>,
    /// The installed version against bruhs's ranges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compat: Option<Compat>,
    /// Why a version could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl ProviderUpdate {
    /// Fill in the state and compatibility from the two versions. An
    /// update [`holds_back`] stops keeps its state but loses its command.
    pub fn settle(mut self) -> Self {
        self.compat = self
            .installed
            .as_deref()
            .and_then(|v| compat(self.provider, v));
        self.state = match (&self.installed, &self.latest) {
            _ if self.binary_path.is_none() && self.installed.is_none() => {
                ProviderUpdateState::NotInstalled
            }
            (Some(installed), Some(latest)) if is_newer(latest, installed) => {
                ProviderUpdateState::Outdated
            }
            (Some(installed), Some(latest))
                if Version::find(installed).is_some() && Version::find(latest).is_some() =>
            {
                ProviderUpdateState::UpToDate
            }
            _ => ProviderUpdateState::Unknown,
        };
        if self.is_outdated() && self.held_back() {
            self.update_command = None;
            self.manual_hint = self
                .latest
                .as_deref()
                .map(|latest| held_hint(self.provider, latest));
        }
        self
    }

    /// Whether the newer version would leave Bruhs less able to drive the
    /// CLI than the installed one.
    pub fn held_back(&self) -> bool {
        let tier = |version: &Option<String>| {
            version
                .as_deref()
                .and_then(|version| compat(self.provider, version))
        };
        holds_back(tier(&self.installed), tier(&self.latest))
    }

    pub fn is_outdated(&self) -> bool {
        self.state == ProviderUpdateState::Outdated
    }

    /// Outdated and updatable without leaving bruhs.
    pub fn can_update_here(&self) -> bool {
        self.is_outdated() && self.update_command.is_some()
    }

    /// The command as one line.
    pub fn command_line(&self) -> Option<String> {
        self.update_command.as_deref().map(display_command)
    }

    /// The settings card's note (title, message) when the installed
    /// version keeps Bruhs from working fully.
    pub fn compat_warning(&self) -> Option<(&'static str, String)> {
        let compat = self.compat.filter(|c| c.warns())?;
        let installed = self.installed.as_deref()?;
        Some((
            compat.title(),
            compat_message(self.provider, compat, installed),
        ))
    }

    /// One status line: `0.166.0 → 0.167.0 via Homebrew`.
    pub fn status_line(&self) -> String {
        let via = self
            .install
            .as_ref()
            .map(|install| format!(" via {}", install.manager.label()))
            .unwrap_or_default();
        match self.state {
            ProviderUpdateState::NotInstalled => format!(
                "Not installed. Install {} and make sure `{}` is on PATH.",
                provider_cli_label(self.provider),
                binary_name(self.provider)
            ),
            ProviderUpdateState::Outdated => format!(
                "{} → {}{via}",
                self.installed.as_deref().unwrap_or("?"),
                self.latest.as_deref().unwrap_or("?")
            ),
            ProviderUpdateState::UpToDate => format!(
                "{} is the latest{via}",
                self.installed.as_deref().unwrap_or("?")
            ),
            ProviderUpdateState::Unknown => match (&self.installed, &self.error) {
                (Some(installed), Some(error)) => format!("{installed}{via}. {error}"),
                (Some(installed), None) => format!("{installed}{via}"),
                (None, Some(error)) => error.clone(),
                (None, None) => "Version unknown.".into(),
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Provider update runs
// ---------------------------------------------------------------------------

/// Where a provider update is, from the click to the version check after
/// the installer exits.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunPhase {
    /// Reading which installer owns the CLI and the newest version.
    #[serde(alias = "checking")]
    Preparing,
    /// Another update through the same installer has it.
    #[serde(alias = "queued")]
    Waiting,
    /// The installer runs.
    #[serde(alias = "running")]
    Installing,
    /// Reading the version the installer left.
    #[serde(alias = "verifying")]
    Confirming,
    #[serde(alias = "done")]
    Finished,
}

impl RunPhase {
    /// The phase in a word, after the CLI's name in the sidebar.
    pub fn word(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Waiting => "waiting",
            Self::Installing => "installing",
            Self::Confirming => "confirming",
            Self::Finished => "finished",
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunOutcome {
    Updated,
    AlreadyCurrent,
    /// The installer finished but the version did not move.
    Unchanged,
    Failed,
}

/// One provider update, from click to verification.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ProviderRun {
    /// Distinct per run, so a dismissal hides only this one.
    pub id: u64,
    pub provider: AgentProvider,
    pub phase: RunPhase,
    pub started_at: EpochMs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<EpochMs>,
    /// The command line, once known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The installer's newest line while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_version: Option<String>,
    /// The version it should reach, then the one it reached.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<RunOutcome>,
    /// The result in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The end of the installer's output ([`output_tail`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output: String,
}

impl ProviderRun {
    pub fn is_active(&self) -> bool {
        self.phase != RunPhase::Finished
    }

    /// The step in words, under the CLI on the settings card. While the
    /// installer runs, its own newest line says more than Bruhs can.
    pub fn phase_line(&self) -> String {
        match self.phase {
            RunPhase::Preparing => "Finding the installer and the newest version".into(),
            RunPhase::Waiting => "Waiting for another update through the same installer".into(),
            RunPhase::Installing => match (&self.last_line, &self.command) {
                (Some(line), _) => line.clone(),
                (None, Some(command)) => format!("Installer started: {command}"),
                (None, None) => "Installing".into(),
            },
            RunPhase::Confirming => "Reading the installed version".into(),
            RunPhase::Finished => self.message.clone().unwrap_or_default(),
        }
    }

    /// The sidebar pill: the CLI's name and where its update stands.
    pub fn pill_label(&self) -> String {
        let label = provider_cli_label(self.provider);
        match self.outcome {
            Some(RunOutcome::Updated) => match self.to_version.as_deref() {
                Some(version) => format!("{label} is now {version}"),
                None => format!("{label} updated"),
            },
            Some(RunOutcome::AlreadyCurrent) => format!("{label} was already current"),
            Some(RunOutcome::Unchanged) => format!("{label} didn't change"),
            Some(RunOutcome::Failed) => format!("Couldn't update {label}"),
            None => format!("{label}: {}", self.phase.word()),
        }
    }

    /// Failed or unchanged: the pill stays until dismissed.
    pub fn needs_attention(&self) -> bool {
        matches!(
            self.outcome,
            Some(RunOutcome::Failed | RunOutcome::Unchanged)
        )
    }
}

/// The sidebar pill while updates run: one names its CLI and step, more
/// are counted.
pub fn running_label(runs: &[ProviderRun]) -> Option<String> {
    let active: Vec<_> = runs.iter().filter(|r| r.is_active()).collect();
    match active.as_slice() {
        [] => None,
        [one] => Some(one.pill_label()),
        many => Some(format!("{} CLI updates running", many.len())),
    }
}

/// A run that reached its version.
pub fn updated_message(provider: AgentProvider, version: &str) -> String {
    format!("{} is now {version}.", provider_cli_label(provider))
}

/// A run that found nothing to install.
pub fn already_current_message(provider: AgentProvider, installed: Option<&str>) -> String {
    let label = provider_cli_label(provider);
    match installed {
        Some(version) => format!("{label} {version} is already the newest version."),
        None => format!("{label} is already the newest version."),
    }
}

/// An installer that exited cleanly without reaching the newest version.
///
/// Homebrew installs from its local package list, refreshed by `brew
/// update`, which `brew upgrade` runs itself only when the last refresh is
/// older than `HOMEBREW_AUTO_UPDATE_SECS` (a day by default) and never with
/// `HOMEBREW_NO_AUTO_UPDATE` (<https://docs.brew.sh/Manpage>,
/// <https://docs.brew.sh/FAQ>). An upgrade that leaves the version where it
/// was is the case where a refresh can help, so only then does Bruhs
/// suggest one.
pub fn unchanged_message(
    provider: AgentProvider,
    manager: InstallManager,
    before: Option<&str>,
    after: Option<&str>,
    latest: Option<&str>,
) -> String {
    let label = provider_cli_label(provider);
    let current = after.unwrap_or("the same version");
    if after.is_some() && after != before {
        return format!(
            "{label} moved to {current}, but {} is still newer.",
            latest.unwrap_or("a newer version")
        );
    }
    let message = format!("The installer finished, but {label} is still {current}.");
    if manager.uses_homebrew() {
        format!(
            "{message} Homebrew may be using a package list from up to a day ago: run `brew update`, then update again."
        )
    } else {
        message
    }
}

/// An installer that exited with an error. `code` is `None` when a signal
/// stopped it; `last` is its newest line.
pub fn installer_failed_message(code: Option<i32>, last: &str) -> String {
    let what = match code {
        Some(code) => format!("The installer failed with exit code {code}"),
        None => "The installer was stopped by a signal".into(),
    };
    if last.is_empty() {
        format!("{what}.")
    } else {
        format!("{what}: {last}")
    }
}

/// An installer Bruhs stopped at [`UPDATE_TIMEOUT_MS`].
pub fn installer_timed_out_message() -> String {
    format!(
        "Bruhs stopped the installer after {} minutes without an answer. Check your connection, then update again.",
        UPDATE_TIMEOUT_MS / 60_000
    )
}

// ---------------------------------------------------------------------------
// App (source checkout)
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AppUpdateState {
    UpToDate,
    /// The remote branch has commits this build does not.
    Behind,
    /// This checkout already has them; the running build is older.
    RebuildNeeded,
    /// The check could not finish (offline, no remote, no git), or checks
    /// are off.
    Unknown,
    /// Built without git metadata, so there is nothing to compare.
    Unavailable,
}

/// The GitHub repository releases come from.
pub const RELEASE_REPO: &str = "bruhs-dev/bruhs-ai";

/// Label for the exact scope chosen in the update confirmation.
pub fn selected_update_label(count: usize, single_name: Option<&str>, restart: bool) -> String {
    match (count, restart) {
        (0, false) => "Update".into(),
        (0, true) => "Update Bruhs and restart".into(),
        (_, true) => format!("Update {} items and restart", count + 1),
        (1, false) => format!("Update {}", single_name.unwrap_or("1 provider")),
        (_, false) => format!("Update {count} providers"),
    }
}

/// The release assets for `arch` (`arm64`, `x86_64`): the disk image people
/// download, and the zip an installed app updates itself from. Their names
/// carry no version, so `releases/latest/download/<name>` always works.
pub fn release_asset_names(arch: &str) -> (String, String) {
    (
        format!("Bruhs-macOS-{arch}.dmg"),
        format!("Bruhs-macOS-{arch}.zip"),
    )
}

/// The checksums file published with every release.
pub const RELEASE_CHECKSUMS: &str = "SHA256SUMS";

/// The public changelog; each release has an anchor (`#v0.1.1`).
pub const CHANGELOG_URL: &str = "https://bruhs.ai/changelog";

/// The changelog entry for `version` (`0.1.1` or `v0.1.1`).
pub fn release_notes_url(version: &str) -> String {
    format!("{CHANGELOG_URL}#v{}", version.trim_start_matches('v'))
}

/// The hex SHA-256 for `name` in a `shasum -a 256` listing.
pub fn checksum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// A packaged build against the latest GitHub release.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct ReleaseUpdate {
    /// This app's version (`0.1.0`).
    pub current_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    /// The release page (notes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
    /// The update artifact for this operating system and architecture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    /// The artifact's SHA-256 from the release's `SHA256SUMS`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

impl ReleaseUpdate {
    /// The changelog entry for the latest version, when there is one.
    pub fn notes_url(&self) -> Option<String> {
        self.latest_version.as_deref().map(release_notes_url)
    }
}

/// The running build against the checkout's remote default branch, or, for
/// a packaged build (`release` set), against the latest GitHub release.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct AppUpdate {
    pub state: AppUpdateState,
    /// The commit this binary was built from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub built_commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_commit: Option<String>,
    /// `origin/main`, or whatever the remote's default branch is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_branch: Option<String>,
    /// The branch the checkout has out now, when it is not the default one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_branch: Option<String>,
    /// The checkout the binary was built from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_root: Option<String>,
    /// Shell line that pulls and rebuilds; shown to copy, never run by bruhs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Set for a packaged build: it updates from GitHub releases, not git.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<ReleaseUpdate>,
}

impl AppUpdate {
    pub fn needs_action(&self) -> bool {
        matches!(
            self.state,
            AppUpdateState::Behind | AppUpdateState::RebuildNeeded
        )
    }

    /// A newer packaged release with a downloadable, checksummed artifact.
    pub fn installable_release(&self) -> Option<&ReleaseUpdate> {
        self.release.as_ref().filter(|r| {
            self.state == AppUpdateState::Behind && r.download_url.is_some() && r.sha256.is_some()
        })
    }

    pub fn status_line(&self) -> String {
        if let Some(release) = &self.release {
            let current = &release.current_version;
            return match self.state {
                AppUpdateState::UpToDate => format!("Bruhs v{current} is the latest release."),
                AppUpdateState::Behind => format!(
                    "Bruhs v{current} → v{}",
                    release.latest_version.as_deref().unwrap_or("?")
                ),
                _ => match &self.error {
                    Some(error) => format!("Bruhs v{current}. {error}"),
                    None => format!("Bruhs v{current}."),
                },
            };
        }
        let built = self.built_commit.as_deref().map_or("?", short_commit);
        let remote = self.remote_commit.as_deref().map_or("?", short_commit);
        let branch = self.remote_branch.as_deref().unwrap_or("origin");
        match (self.state, &self.local_branch) {
            (AppUpdateState::UpToDate, _) => {
                format!("Built from {built}, up to date with {branch}.")
            }
            (AppUpdateState::Behind, Some(local)) => format!(
                "Built from {built} on {local}. {branch} is at {remote}: merge or rebase when you are ready, then rebuild."
            ),
            (AppUpdateState::Behind, None) => {
                format!("Built from {built}. {branch} is at {remote}: pull and rebuild.")
            }
            (AppUpdateState::RebuildNeeded, _) => format!(
                "Built from {built}. This checkout already has {branch} at {remote}: rebuild to use it."
            ),
            (AppUpdateState::Unknown, _) => match &self.error {
                Some(error) => format!("Built from {built}. {error}"),
                None => format!("Built from {built}."),
            },
            (AppUpdateState::Unavailable, _) => {
                "Built without git metadata, so updates cannot be checked.".into()
            }
        }
    }
}

/// The first 7 characters of a commit id.
pub fn short_commit(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// The shell line that brings a source checkout up to date. A checkout on
/// another branch gets no pull: merging or rebasing is its owner's call.
pub fn app_update_command(
    repo_root: &str,
    state: AppUpdateState,
    on_default_branch: bool,
    rebuild: &str,
) -> Option<String> {
    let root = display_command(&[repo_root.to_string()]);
    match state {
        AppUpdateState::Behind if on_default_branch => {
            Some(format!("cd {root} && git pull --ff-only && {rebuild}"))
        }
        AppUpdateState::RebuildNeeded => Some(format!("cd {root} && {rebuild}")),
        _ => None,
    }
}

/// The default branch and its commit from `git ls-remote --symref <remote>
/// HEAD`: `ref: refs/heads/main\tHEAD` then `<sha>\tHEAD`.
pub fn parse_ls_remote_head(stdout: &str) -> Option<(String, String)> {
    let mut branch = None;
    let mut commit = None;
    for line in stdout.lines() {
        let (left, right) = line.split_once('\t')?;
        if right.trim() != "HEAD" {
            continue;
        }
        if let Some(target) = left.strip_prefix("ref: ") {
            branch = target.strip_prefix("refs/heads/").map(String::from);
        } else if left.len() >= 40 && left.chars().all(|c| c.is_ascii_hexdigit()) {
            commit = Some(left.to_string());
        }
    }
    Some((branch?, commit?))
}

// ---------------------------------------------------------------------------
// The report
// ---------------------------------------------------------------------------

/// Everything one check found, plus the update runs this process knows.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct UpdatesReport {
    pub checked_at: EpochMs,
    /// Whether this check asked registries and the remote. Off when update
    /// checks are switched off: installed versions only.
    #[serde(default = "online_default")]
    pub online: bool,
    pub providers: Vec<ProviderUpdate>,
    pub app: AppUpdate,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<ProviderRun>,
}

fn online_default() -> bool {
    true
}

impl UpdatesReport {
    /// The version a packaged app was released as (read from its bundle;
    /// what updates compare against), or `None` for a source build.
    pub fn installed_release(&self) -> Option<&str> {
        self.app
            .release
            .as_ref()
            .map(|release| release.current_version.as_str())
    }

    pub fn provider(&self, provider: AgentProvider) -> Option<&ProviderUpdate> {
        self.providers.iter().find(|p| p.provider == provider)
    }

    /// The latest run for `provider`.
    pub fn run(&self, provider: AgentProvider) -> Option<&ProviderRun> {
        self.runs
            .iter()
            .filter(|r| r.provider == provider)
            .max_by_key(|r| r.id)
    }

    pub fn is_running(&self, provider: AgentProvider) -> bool {
        self.run(provider).is_some_and(ProviderRun::is_active)
    }

    pub fn any_running(&self) -> bool {
        self.runs.iter().any(ProviderRun::is_active)
    }

    /// Providers "Update all" and the sidebar's Update can run now.
    pub fn updatable_providers(&self) -> Vec<AgentProvider> {
        self.providers
            .iter()
            .filter(|p| p.can_update_here() && !self.is_running(p.provider))
            .map(|p| p.provider)
            .collect()
    }

    /// Outdated providers excluded from the confirmation and the reason for each.
    pub fn skipped_providers(&self) -> Vec<(AgentProvider, &'static str)> {
        self.providers
            .iter()
            .filter(|p| p.is_outdated())
            .filter_map(|p| {
                if self.is_running(p.provider) {
                    Some((p.provider, "already updating"))
                } else if p.held_back() {
                    Some((p.provider, "needs a newer Bruhs"))
                } else if p.update_command.is_none() {
                    Some((p.provider, "needs a manual update"))
                } else {
                    None
                }
            })
            .collect()
    }

    /// Whether the sidebar shows its Update pill.
    pub fn has_updates(&self) -> bool {
        self.providers.iter().any(ProviderUpdate::is_outdated) || self.app.needs_action()
    }

    /// The pill's tooltip, including which providers need updates.
    pub fn summary(&self) -> String {
        let mut lines = Vec::new();
        match self.updatable_providers().len() {
            0 => {}
            1 => lines.push("Update 1 provider".to_string()),
            n => lines.push(format!("Update {n} providers")),
        }
        lines.extend(
            self.providers
                .iter()
                .filter(|p| p.is_outdated())
                .map(|p| format!("{} {}", provider_cli_label(p.provider), p.status_line())),
        );
        match (self.app.state, &self.app.release) {
            (AppUpdateState::Behind, Some(release)) => lines.push(format!(
                "Bruhs v{} is out",
                release.latest_version.as_deref().unwrap_or("?")
            )),
            (AppUpdateState::Behind, None) => lines.push("bruhs: new commits on the remote".into()),
            (AppUpdateState::RebuildNeeded, _) => {
                lines.push("bruhs: rebuild to use this checkout".into());
            }
            _ => {}
        }
        lines.join("\n")
    }

    /// Whether this report can be served at `now` without checking again: an
    /// hour, or a minute when a lookup failed.
    pub fn is_fresh(&self, now: EpochMs) -> bool {
        let failed = self.providers.iter().any(|p| p.error.is_some())
            || self.app.state == AppUpdateState::Unknown;
        let ttl = if failed {
            FAILED_CHECK_TTL_MS
        } else {
            CHECK_TTL_MS
        };
        now.millis_since(self.checked_at) < ttl
    }

    /// Replace one provider's entry (after it was updated).
    pub fn with_provider(mut self, update: ProviderUpdate) -> Self {
        match self
            .providers
            .iter_mut()
            .find(|p| p.provider == update.provider)
        {
            Some(slot) => *slot = update,
            None => self.providers.push(update),
        }
        self
    }
}

/// The sidebar Update pill's label while nothing runs.
pub fn sidebar_label(report: &UpdatesReport) -> &'static str {
    if !report.updatable_providers().is_empty() {
        "Update"
    } else if report.app.needs_action() && report.app.release.is_some() {
        "Update Bruhs"
    } else if report.app.needs_action() {
        "Rebuild bruhs"
    } else {
        "Update available"
    }
}

/// The confirmation title for the number of providers being updated.
pub fn confirm_title(count: usize) -> String {
    match count {
        1 => "Update 1 provider?".into(),
        n => format!("Update {n} providers?"),
    }
}

#[cfg(test)]
mod tests;

/// Update information a linked desktop can display without sharing host paths
/// or installer command output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedProviderUpdate {
    pub provider: AgentProvider,
    pub state: ProviderUpdateState,
    pub installed: Option<String>,
    pub latest: Option<String>,
    pub can_update: bool,
    pub run: Option<LinkedProviderRun>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedProviderRun {
    pub id: u64,
    pub provider: AgentProvider,
    /// The run phase on the paired-desktop API. A desktop on an earlier
    /// build parses only the values that build wrote (`checking`, `queued`,
    /// `running`, `verifying`, `done`), so the host keeps writing those;
    /// reading accepts both those and the current names.
    #[serde(with = "linked_phase")]
    pub phase: RunPhase,
    pub outcome: Option<RunOutcome>,
}

mod linked_phase {
    use super::RunPhase;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(phase: &RunPhase, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(match phase {
            RunPhase::Preparing => "checking",
            RunPhase::Waiting => "queued",
            RunPhase::Installing => "running",
            RunPhase::Confirming => "verifying",
            RunPhase::Finished => "done",
        })
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<RunPhase, D::Error> {
        RunPhase::deserialize(input)
    }
}

impl From<&ProviderRun> for LinkedProviderRun {
    fn from(run: &ProviderRun) -> Self {
        Self {
            id: run.id,
            provider: run.provider,
            phase: run.phase,
            outcome: run.outcome,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkedProviderTarget {
    pub installed: String,
    pub latest: String,
}
