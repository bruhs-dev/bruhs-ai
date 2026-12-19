//! Access gates: what a bruh may do at its access level, checked on every
//! tool call of an unattended run.

use serde_json::Value;
use sha2::{Digest as _, Sha256};

use super::apps::{app_detail, app_summary, mail_detail, mail_summary};
use super::computer::{browser_detail, browser_summary, VAULT_PREAMBLE};
use super::{
    AccessLevel, BruhAccess, APPROVAL_CARD_PREAMBLE, APPS_PREAMBLE, APP_REQUEST_TOOL,
    BROWSER_NEVER_SEND_PREAMBLE, BRUH_BROWSER_TOOL, NEVER_SEND_PREAMBLE, PREAMBLE_MAX_NAMES,
    SEND_APPROVAL_PREAMBLE, SEND_ASK_PREAMBLE, SEND_AS_ME_PREAMBLE, SEND_MAIL_TOOL,
};
use crate::agent::AgentProvider;
use crate::secrets::review_text;

/// How long a run waits for the owner to answer an approval.
pub const APPROVAL_WAIT_MS: u64 = 15 * 60 * 1000;

/// What happens to a tool call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Allow,
    Approve,
    Deny(&'static str),
}

/// The kinds of action the gate table covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GatedAction {
    Read,
    Write,
    Delivery,
    SendAsOwner,
}

pub const READ_ONLY_DENIAL: &str = "This bruh is read only. Return a reviewable draft instead.";
pub const APP_TOOL_DENIAL: &str = "Only the tools Bruhs gives you are available.";
pub const DELIVERY_DENIAL: &str =
    "Pushing, merging and opening pull requests need Full access with Can deliver on.";
pub const LOCAL_HOST_DENIAL: &str = "Bruhs can't reach services on this computer.";
/// A file tool call whose path, once resolved, is in a bruh's browser
/// profile, which holds the owner's logins.
pub const PROFILE_DENIAL: &str =
    "That path leads into a bruh's browser profile, which holds the owner's logins. Leave it alone.";
/// A file tool call that opens a file in the bruhs' folders with a second
/// name: a hard link, which could be a profile file under another path.
pub const LINKED_FILE_DENIAL: &str =
    "That file is also linked somewhere else, so it could be a private file. Bruhs doesn't open linked files in a bruh's folder.";

/// A shell line that runs `security` or `op`, at any level.
pub const VAULT_COMMAND_DENIAL: &str =
    "Bruhs can't read the keychain or 1Password from a shell. Fill a vault login in your browser instead.";
/// A file tool call whose path, once resolved, is in a folder that holds
/// the owner's saved logins: the vault catalog, the keychains or 1Password's.
pub const VAULT_FILE_DENIAL: &str = "That path holds the owner's saved logins. Leave it alone.";

/// The one credential tool a Claude bruh at Ask or Full gets when it has a
/// usable vault key (D18): run one exact command with a key's value in its
/// environment. Every use asks the owner, at every level.
pub const BRUH_SECRET_TOOL: &str = "mcp__bruhs_secrets__request_secret";
/// Whether a card of `tool` is one only the owner's own app may answer and
/// read in full: a use of a vault key, an app call or an email, each in the
/// owner's name (rulings F26, BC I2 and final review BC I1).
#[must_use]
pub fn owner_only_card(tool: &str) -> bool {
    matches!(tool, BRUH_SECRET_TOOL | APP_REQUEST_TOOL | SEND_MAIL_TOOL)
}

/// Whether a page the service refused as not the owner's own
/// (`owner_only`) locks the card asking for `approval` up front, with
/// `OWNER_ONLY_CARD` naming the address (fix wave B).
#[must_use]
pub fn locks_card(owner_only: bool, approval: Option<&super::ApprovalRequest>) -> bool {
    owner_only && approval.is_some_and(|approval| owner_only_card(&approval.tool))
}

/// The run preamble's line after the key names, when [`BRUH_SECRET_TOOL`]
/// is offered (D26, ruling F28).
pub const SECRET_PREAMBLE: &str =
    "For a command that needs one, call request_secret with the key's name. Bruhs asks the owner for each use as you make the call; don't ask in chat first.";
/// The first line of a vault key card's detail: an approved command is the
/// owner's own process (ruling V Task 11 I3).
pub const VAULT_KEY_RUNS_AS_YOU: &str =
    "Runs as you, outside the bruh's sandbox. A script the bruh can edit can do anything you can.";
/// A vault key request whose card detail would be cut at
/// [`DETAIL_MAX_BYTES`]: refused, so the owner always sees the whole
/// command.
pub const VAULT_KEY_TOO_LONG: &str = "command_too_long";
/// A tool call that came while an approved vault command still ran, after
/// the approval wait: its environment holds a key's value.
pub const VAULT_COMMAND_RUNNING: &str = "A vault command is still running. Try again when it ends.";

/// Claude `--disallowedTools` rules every bruh run gets. `Bash(op:*)` is a
/// word prefix, the same as `Bash(op *)`: it matches `op` and `op read`,
/// never `open` or `openssl`. Claude matches them after splitting a line at
/// `&&`, `|` and `;` and stripping plain wrappers such as `timeout` or
/// `nohup`, not behind `sh -c` or a full path; [`is_vault_command`] covers
/// those. `/proc` holds other processes' environments and memory.
pub const VAULT_DENY_RULES: [&str; 3] = ["Bash(security:*)", "Bash(op:*)", "Read(//proc/**)"];

/// Forge hosts a shell command can act on as the owner. Plain `gh`, `glab`
/// and commands naming one of these ask first at Full; see
/// [`is_forge_command`] for what the check misses.
pub const FORGE_COMMAND_HOSTS: [&str; 2] = ["github.com", "gitlab.com"];

/// The line under Send as me in a bruh's Settings, on both apps.
pub const SEND_AS_ME_HINT: &str =
    "At Full access, a Claude bruh also sends email, posts through your plugins, comments, files issues and calls GitHub or GitLab as you without asking.";

/// Claude `--disallowedTools` rules that keep a run from delivering code.
pub const DELIVERY_DENY_RULES: [&str; 5] = [
    "Bash(git push:*)",
    "Bash(gh pr create:*)",
    "Bash(gh pr merge:*)",
    "Bash(glab mr create:*)",
    "Bash(glab mr merge:*)",
];

const SUMMARY_MAX_CHARS: usize = 200;

/// The level a run actually gets on `provider`. Codex can't ask, so Ask runs
/// read only; runtimes other than Claude and Codex always run read only.
#[must_use]
pub fn effective_level(level: AccessLevel, provider: AgentProvider) -> AccessLevel {
    match (provider, level) {
        (AgentProvider::Claude, level) => level,
        (AgentProvider::Codex, AccessLevel::Ask) => AccessLevel::ReadOnly,
        (AgentProvider::Codex, level) => level,
        _ => AccessLevel::ReadOnly,
    }
}

/// Why `level` can't be offered on `provider`, if it can't.
#[must_use]
pub fn level_unavailable(level: AccessLevel, provider: AgentProvider) -> Option<&'static str> {
    match (provider, level) {
        (AgentProvider::Claude, _) | (_, AccessLevel::ReadOnly) => None,
        (AgentProvider::Codex, AccessLevel::Ask) => {
            Some("Codex can't ask for approval, so a Codex bruh runs Read only or Full.")
        }
        (AgentProvider::Codex, AccessLevel::Full) => None,
        _ => Some("Only Claude and Codex bruhs can do more than read."),
    }
}

/// The gate table. `level` is the effective level for the run's provider.
#[must_use]
pub fn gate(access: &BruhAccess, level: AccessLevel, action: GatedAction) -> Gate {
    match (action, level) {
        (GatedAction::Read, _) => Gate::Allow,
        (GatedAction::Write | GatedAction::SendAsOwner, AccessLevel::ReadOnly) => {
            Gate::Deny(READ_ONLY_DENIAL)
        }
        (GatedAction::Write | GatedAction::SendAsOwner, AccessLevel::Ask) => Gate::Approve,
        (GatedAction::Write, AccessLevel::Full) => Gate::Allow,
        (GatedAction::SendAsOwner, AccessLevel::Full) => {
            if access.send_as_me {
                Gate::Allow
            } else {
                Gate::Approve
            }
        }
        (GatedAction::Delivery, AccessLevel::Full) if access.can_deliver => Gate::Allow,
        (GatedAction::Delivery, _) => Gate::Deny(DELIVERY_DENIAL),
    }
}

/// The gate for one tool call of a bruh run. `project_path` is the bruh's
/// working folder; `shell_confined` is true only when the run's shell is
/// sandboxed to that folder.
///
/// The folder check is lexical (see [`inside_folder`]): the caller must pass
/// a canonical `project_path` and canonical `file_path`/`notebook_path` in
/// `input` (symlinks resolved; for a file that doesn't exist yet, its
/// nearest existing ancestor resolved), or a symlink inside the folder can
/// point a write outside it.
#[must_use]
pub fn permission_gate(
    access: &BruhAccess,
    provider: AgentProvider,
    tool: &str,
    input: &Value,
    project_path: &str,
    shell_confined: bool,
) -> Gate {
    let level = effective_level(access.level, provider);
    if tool.starts_with("mcp__") {
        // Every use still asks the owner, in the worker, not here.
        if tool == BRUH_SECRET_TOOL
            && provider == AgentProvider::Claude
            && level != AccessLevel::ReadOnly
        {
            return Gate::Allow;
        }
        return Gate::Deny(if level == AccessLevel::ReadOnly {
            READ_ONLY_DENIAL
        } else {
            APP_TOOL_DENIAL
        });
    }
    if matches!(tool, "Read" | "Grep" | "Glob" | "LS") {
        return gate(access, level, GatedAction::Read);
    }
    // At every level, as the browser: a fetch of the local Bruhs API could
    // read the bruh's own live view session or approve its own steps.
    if tool == "WebFetch" && input["url"].as_str().is_some_and(is_local_url) {
        return Gate::Deny(LOCAL_HOST_DENIAL);
    }
    // At every level: a vault read would hand the bruh a value.
    if tool == "Bash" && input["command"].as_str().is_some_and(is_vault_command) {
        return Gate::Deny(VAULT_COMMAND_DENIAL);
    }
    if level == AccessLevel::ReadOnly {
        return Gate::Deny(READ_ONLY_DENIAL);
    }
    match tool {
        "Bash" => {
            let command = input["command"].as_str().unwrap_or_default();
            let delivery =
                is_delivery_command(command).then(|| gate(access, level, GatedAction::Delivery));
            if let Some(denied @ Gate::Deny(_)) = delivery {
                // An allowed delivery still runs the whole line, so the rest
                // of it follows the normal shell rule below.
                denied
            } else if is_forge_command(command) {
                // Commenting, filing issues or calling a forge API acts in
                // the owner's name: Can deliver only opens delivery.
                gate(access, level, GatedAction::SendAsOwner)
                    .min_approve(level == AccessLevel::Full && shell_confined)
            } else if level == AccessLevel::Full && shell_confined {
                Gate::Allow
            } else {
                Gate::Approve
            }
        }
        "SandboxNetworkAccess" if input["host"].as_str().is_some_and(is_local_host) => {
            Gate::Deny(LOCAL_HOST_DENIAL)
        }
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
            let path = input["file_path"]
                .as_str()
                .or_else(|| input["notebook_path"].as_str())
                .unwrap_or_default();
            if inside_folder(path, project_path) {
                gate(access, level, GatedAction::Write)
            } else {
                Gate::Approve
            }
        }
        _ => Gate::Approve,
    }
}

impl Gate {
    /// An Allow that only holds when `allowed` is true; otherwise Approve.
    fn min_approve(self, allowed: bool) -> Gate {
        match self {
            Gate::Allow if allowed => Gate::Allow,
            Gate::Allow => Gate::Approve,
            other => other,
        }
    }
}

/// The words of each command in a shell line, after leading `NAME=value`
/// assignments.
fn shell_commands(command: &str) -> impl Iterator<Item = Vec<&str>> {
    command
        .split(['&', '|', ';', '\n', '\r', '(', ')', '`'])
        .map(|segment| {
            segment
                .split_whitespace()
                .skip_while(|word| is_env_assignment(word))
                .collect()
        })
}

fn is_delivery_words(words: &[&str]) -> bool {
    match words {
        ["git", rest @ ..] => git_subcommand(rest) == Some("push"),
        ["gh", "pr", "create" | "merge", ..] | ["glab", "mr", "create" | "merge", ..] => true,
        _ => false,
    }
}

/// Whether any command in a shell line pushes, merges or opens a pull
/// request. A lexical check: the sandbox and deny rules back it up.
#[must_use]
pub fn is_delivery_command(command: &str) -> bool {
    shell_commands(command).any(|words| is_delivery_words(&words))
}

/// Whether a shell line acts on a forge other than by delivering: a `gh` or
/// `glab` word (also behind `sudo`, `env` or `sh -c`), a command naming a
/// forge host, such as `curl` to its API, or a `git` command that defines an
/// alias or runs a `!` shell command.
///
/// This is a speed bump for the plain forms, not a boundary. It reads the
/// line's words, so a script, an interpreter (`python -c`), a variable, an
/// escape (`g\h`) or a split host name gets past it. With Can deliver on,
/// the sandbox lets every command reach GitHub and GitLab, and `gh` runs
/// with the owner's login: such a Full bruh can act there as the owner.
#[must_use]
pub fn is_forge_command(command: &str) -> bool {
    shell_commands(command).any(|words| {
        if is_delivery_words(&words) {
            return false;
        }
        let program = |word: &str| {
            let word = word.trim_matches(['"', '\'', '!']);
            word.rsplit('/').next().unwrap_or(word).to_owned()
        };
        // A git alias or `!` command runs whatever it names.
        if words.first().is_some_and(|first| program(first) == "git")
            && words.iter().any(|word| {
                let word = word.trim_start_matches(['"', '\'']);
                word.starts_with('!') || word.contains("alias.")
            })
        {
            return true;
        }
        if words
            .iter()
            .any(|word| matches!(program(word).as_str(), "gh" | "glab"))
        {
            return true;
        }
        words.first().is_some_and(|first| program(first) != "git")
            && words.iter().any(|word| {
                let word = word.to_ascii_lowercase();
                FORGE_COMMAND_HOSTS.iter().any(|host| word.contains(host))
            })
    })
}

/// Whether a shell line runs the keychain's `security` tool or 1Password's
/// `op`: the program of any command in it, compared without case and with
/// its folder taken off (`/usr/bin/security`). A program with `*`, `?` or
/// `[…]` counts when it could expand to one of them.
///
/// The line is read the way a shell reads it (`shell_lines`): quoted text
/// and quoted here-documents are words, never commands, so a commit
/// message or a search pattern that names `security` stays allowed, while
/// `$(…)`, backticks, `<(…)` and `>(…)` (also inside double quotes and
/// unquoted here-documents), subshells and pipelines are commands. The
/// program is found behind `NAME=value` words, redirections, shell words
/// such as `if` and `!`, and the wrappers `sudo`, `doas`, `env`, `command`,
/// `builtin`, `exec`, `nohup`, `noglob`, `time`, `nice`, `timeout`,
/// `stdbuf` and `xargs` with their flags. The string of `sh`, `bash`,
/// `zsh`, `dash` or `ksh -c`, of `eval` and of `env -S` is read as a line
/// of its own. A line nested deeper than `SHELL_NESTING` is refused.
///
/// Like [`is_forge_command`], a speed bump, not a boundary: a variable
/// (`$tool`), a name built by a substitution, a script file, a line piped
/// into a shell, an interpreter (`python -c`), a function or alias, brace
/// expansion, `find -exec` or `ssh` gets past it.
#[must_use]
pub fn is_vault_command(command: &str) -> bool {
    runs_vault(command, 0)
}

/// How deep substitutions and `sh -c` strings may nest in a line the vault
/// check reads; a deeper line is refused.
const SHELL_NESTING: usize = 16;

fn runs_vault(line: &str, depth: usize) -> bool {
    let Some(commands) = shell_lines(line, depth) else {
        return true;
    };
    commands.iter().any(|words| match command_program(words) {
        Runs::Program(program) => ["security", "op"]
            .iter()
            .any(|name| glob_matches(program.as_bytes(), name.as_bytes())),
        Runs::Script(script) => runs_vault(&script, depth + 1),
        Runs::Nothing => false,
    })
}

/// What a command runs.
enum Runs {
    /// A program, lowercased, its folder taken off.
    Program(String),
    /// A line a shell reads again: `sh -c`, `eval` or `env -S`.
    Script(String),
    Nothing,
}

/// Every command a shell line runs, as its words with quotes and escapes
/// resolved, including the commands inside substitutions. A word that held
/// a substitution keeps a `$` in its place. `None` when the line nests
/// deeper than [`SHELL_NESTING`].
fn shell_lines(line: &str, depth: usize) -> Option<Vec<Vec<String>>> {
    let chars: Vec<char> = line.chars().collect();
    let mut lexer = Lexer {
        chars: &chars,
        pos: 0,
        commands: Vec::new(),
    };
    lexer.commands_until(None, depth)?;
    Some(lexer.commands)
}

struct Lexer<'a> {
    chars: &'a [char],
    pos: usize,
    commands: Vec<Vec<String>>,
}

/// A here-document waiting for its body after the line's next newline.
struct HereDoc {
    delimiter: String,
    /// A quoted delimiter makes the body literal; otherwise its
    /// substitutions run.
    literal: bool,
    strip_tabs: bool,
}

impl Lexer<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    /// Read commands until `end` (a substitution's `)` or backtick) or
    /// the end of the line.
    fn commands_until(&mut self, end: Option<char>, depth: usize) -> Option<()> {
        if depth > SHELL_NESTING {
            return None;
        }
        let mut command: Vec<String> = Vec::new();
        let mut word = String::new();
        let mut in_word = false;
        let mut heredocs: Vec<HereDoc> = Vec::new();
        let end_word = |command: &mut Vec<String>, word: &mut String, in_word: &mut bool| {
            if *in_word || !word.is_empty() {
                command.push(std::mem::take(word));
            }
            *in_word = false;
        };
        while let Some(c) = self.next() {
            if Some(c) == end {
                break;
            }
            match c {
                ' ' | '\t' => end_word(&mut command, &mut word, &mut in_word),
                '\n' | ';' | '|' | ')' => {
                    end_word(&mut command, &mut word, &mut in_word);
                    self.end_command(&mut command);
                    if c == '\n' {
                        for heredoc in heredocs.drain(..) {
                            self.here_body(&heredoc, depth)?;
                        }
                    }
                }
                // `2>&1` and `<&3` keep their `&`.
                '&' if word.ends_with(['<', '>']) => word.push('&'),
                '&' => {
                    end_word(&mut command, &mut word, &mut in_word);
                    self.end_command(&mut command);
                }
                '(' if word.ends_with(['$', '<', '>']) => {
                    self.commands_until(Some(')'), depth + 1)?;
                    word.push('$');
                }
                // A subshell or a function's parentheses.
                '(' => {
                    end_word(&mut command, &mut word, &mut in_word);
                    self.end_command(&mut command);
                }
                '`' => {
                    self.commands_until(Some('`'), depth + 1)?;
                    word.push('$');
                }
                '\'' => {
                    in_word = true;
                    while let Some(quoted) = self.next() {
                        if quoted == '\'' {
                            break;
                        }
                        word.push(quoted);
                    }
                }
                '"' => {
                    in_word = true;
                    self.double_quoted(&mut word, depth)?;
                }
                // `$'…'` is ANSI-C quoting, read as bash decodes it, and
                // `$"…"` a locale string, read as double quotes (ruling
                // A2 M2): either can spell a program name.
                '$' if self.peek() == Some('\'') => {
                    self.pos += 1;
                    in_word = true;
                    self.ansi_c_quoted(&mut word);
                }
                '$' if self.peek() == Some('"') => {
                    self.pos += 1;
                    in_word = true;
                    self.double_quoted(&mut word, depth)?;
                }
                '\\' => match self.next() {
                    Some('\n') | None => {}
                    Some(escaped) => {
                        word.push(escaped);
                        in_word = true;
                    }
                },
                '#' if !in_word && word.is_empty() => {
                    while self.peek().is_some_and(|c| c != '\n') {
                        self.pos += 1;
                    }
                }
                // A here-string: its word is data.
                '<' if self.peek() == Some('<') && self.chars.get(self.pos + 1) == Some(&'<') => {
                    self.pos += 2;
                    word.push_str("<<<");
                    in_word = true;
                }
                '<' if self.peek() == Some('<') => {
                    self.pos += 1;
                    end_word(&mut command, &mut word, &mut in_word);
                    heredocs.push(self.here_delimiter());
                }
                other => {
                    word.push(other);
                    in_word = true;
                }
            }
        }
        end_word(&mut command, &mut word, &mut in_word);
        self.end_command(&mut command);
        Some(())
    }

    fn end_command(&mut self, command: &mut Vec<String>) {
        if !command.is_empty() {
            self.commands.push(std::mem::take(command));
        }
    }

    /// The rest of a `$'…'` word, its escapes decoded as bash does. A NUL
    /// ends the word's text, as it ends bash's.
    fn ansi_c_quoted(&mut self, word: &mut String) {
        let mut ended = false;
        let mut push = |word: &mut String, c: Option<char>| match c {
            Some('\0') | None => ended = true,
            Some(c) if !ended => word.push(c),
            Some(_) => {}
        };
        while let Some(c) = self.next() {
            match c {
                '\'' => return,
                '\\' => {
                    let Some(escaped) = self.next() else {
                        return;
                    };
                    let decoded = match escaped {
                        'a' => Some('\u{7}'),
                        'b' => Some('\u{8}'),
                        'e' | 'E' => Some('\u{1b}'),
                        'f' => Some('\u{c}'),
                        'n' => Some('\n'),
                        'r' => Some('\r'),
                        't' => Some('\t'),
                        'v' => Some('\u{b}'),
                        '\\' | '\'' | '"' | '?' => Some(escaped),
                        '0'..='7' => {
                            let mut value = escaped.to_digit(8).unwrap_or_default();
                            value = self.digits(value, 8, 2);
                            char::from_u32(value & 0xff)
                        }
                        'x' => self.escaped_number(16, 2),
                        'u' => self.escaped_number(16, 4),
                        'U' => self.escaped_number(16, 8),
                        'c' => self.next().map(|c| {
                            char::from_u32(u32::from(c.to_ascii_uppercase()) ^ 0x40).unwrap_or(c)
                        }),
                        other => {
                            push(word, Some('\\'));
                            Some(other)
                        }
                    };
                    push(word, decoded);
                }
                other => push(word, Some(other)),
            }
        }
    }

    /// `\xHH`, `\uHHHH` or `\UHHHHHHHH` after its letter: up to `most`
    /// digits in `radix`. None when no digit follows (bash keeps the text,
    /// which names no program either way).
    fn escaped_number(&mut self, radix: u32, most: usize) -> Option<char> {
        let first = self.peek()?.to_digit(radix)?;
        self.pos += 1;
        char::from_u32(self.digits(first, radix, most - 1))
    }

    /// `value` extended by up to `most` more digits in `radix`.
    fn digits(&mut self, mut value: u32, radix: u32, most: usize) -> u32 {
        for _ in 0..most {
            match self.peek().and_then(|c| c.to_digit(radix)) {
                Some(digit) => {
                    value = value.saturating_mul(radix).saturating_add(digit);
                    self.pos += 1;
                }
                None => break,
            }
        }
        value
    }

    /// The rest of a double-quoted word: only `$(…)` and backticks run.
    fn double_quoted(&mut self, word: &mut String, depth: usize) -> Option<()> {
        while let Some(c) = self.next() {
            match c {
                '"' => break,
                '\\' => match self.peek() {
                    Some(escaped @ ('$' | '`' | '"' | '\\')) => {
                        self.pos += 1;
                        word.push(escaped);
                    }
                    Some('\n') => self.pos += 1,
                    _ => word.push('\\'),
                },
                '`' => {
                    self.commands_until(Some('`'), depth + 1)?;
                    word.push('$');
                }
                '$' if self.peek() == Some('(') => {
                    self.pos += 1;
                    self.commands_until(Some(')'), depth + 1)?;
                    word.push('$');
                }
                other => word.push(other),
            }
        }
        Some(())
    }

    /// The delimiter after `<<` or `<<-`, quotes removed.
    fn here_delimiter(&mut self) -> HereDoc {
        let strip_tabs = self.peek() == Some('-');
        if strip_tabs {
            self.pos += 1;
        }
        while self.peek().is_some_and(|c| c == ' ' || c == '\t') {
            self.pos += 1;
        }
        let (mut delimiter, mut literal) = (String::new(), false);
        while let Some(c) = self.peek() {
            if c.is_whitespace() || matches!(c, ';' | '|' | '&' | '<' | '>' | '(' | ')') {
                break;
            }
            self.pos += 1;
            match c {
                '\'' | '"' => literal = true,
                '\\' => literal = true,
                other => delimiter.push(other),
            }
        }
        HereDoc {
            delimiter,
            literal,
            strip_tabs,
        }
    }

    /// A here-document's body, up to its delimiter line: the commands of
    /// its substitutions unless it is literal.
    fn here_body(&mut self, heredoc: &HereDoc, depth: usize) -> Option<()> {
        while self.pos < self.chars.len() {
            let start = self.pos;
            while self.peek().is_some_and(|c| c != '\n') {
                self.pos += 1;
            }
            let line = &self.chars[start..self.pos];
            self.pos += 1;
            let text: String = line.iter().collect();
            let text = if heredoc.strip_tabs {
                text.trim_start_matches('\t')
            } else {
                &text
            };
            if text == heredoc.delimiter {
                break;
            }
            if !heredoc.literal {
                let mut body = Lexer {
                    chars: line,
                    pos: 0,
                    commands: Vec::new(),
                };
                body.substitutions(depth)?;
                self.commands.append(&mut body.commands);
            }
        }
        Some(())
    }

    /// The commands of the substitutions in text that is otherwise literal.
    fn substitutions(&mut self, depth: usize) -> Option<()> {
        while let Some(c) = self.next() {
            match c {
                '\\' => self.pos += 1,
                '`' => self.commands_until(Some('`'), depth + 1)?,
                '$' if self.peek() == Some('(') => {
                    self.pos += 1;
                    self.commands_until(Some(')'), depth + 1)?;
                }
                _ => {}
            }
        }
        Some(())
    }
}

/// What a command's words run, behind wrappers, assignments and
/// redirections; nothing for no program or a `command -v` lookup.
fn command_program(words: &[String]) -> Runs {
    let mut rest = words;
    loop {
        let Some((word, tail)) = rest.split_first() else {
            return Runs::Nothing;
        };
        let redirect = word.trim_start_matches(|c: char| c.is_ascii_digit());
        if redirect.starts_with(['<', '>']) {
            // A redirection: its target is the next word when not attached.
            let bare = redirect.trim_start_matches(['<', '>', '&']).is_empty();
            rest = if bare {
                tail.get(1..).unwrap_or_default()
            } else {
                tail
            };
            continue;
        }
        if word.is_empty() || is_env_assignment(word) {
            rest = tail;
            continue;
        }
        let program = word.rsplit('/').next().unwrap_or(word).to_ascii_lowercase();
        let flags_and_rest = |with_value: &[&str]| {
            let after = skip_flags(tail, with_value);
            (&tail[..tail.len() - after.len()], after)
        };
        rest = match program.as_str() {
            "sudo" | "doas" => skip_flags(
                tail,
                &[
                    "-u", "-g", "-h", "-p", "-C", "-D", "-R", "-T", "-U", "-r", "-t",
                ],
            ),
            "env" => {
                let (flags, after) = flags_and_rest(&[
                    "-u",
                    "-C",
                    "-P",
                    "-S",
                    "--unset",
                    "--chdir",
                    "--split-string",
                ]);
                let split = flags
                    .iter()
                    .position(|flag| flag == "-S" || flag == "--split-string");
                if let Some(script) = split.and_then(|index| flags.get(index + 1)) {
                    return Runs::Script(script.clone());
                }
                after
            }
            "command" => {
                let (flags, after) = flags_and_rest(&[]);
                if flags.iter().any(|flag| flag.contains(['v', 'V'])) {
                    return Runs::Nothing;
                }
                after
            }
            "exec" => skip_flags(tail, &["-a"]),
            "nice" => skip_flags(tail, &["-n", "--adjustment"]),
            "stdbuf" => skip_flags(tail, &["-i", "-o", "-e"]),
            "xargs" => skip_flags(
                tail,
                &[
                    "-I", "-J", "-L", "-n", "-P", "-R", "-S", "-s", "-E", "-d", "-a",
                ],
            ),
            // Its duration comes before the command.
            "timeout" => skip_flags(tail, &["-s", "-k", "--signal", "--kill-after"])
                .get(1..)
                .unwrap_or_default(),
            "sh" | "bash" | "zsh" | "dash" | "ksh" => {
                let (flags, after) = flags_and_rest(&["-o", "+o"]);
                let reads_string = flags.iter().any(|flag| {
                    flag.starts_with('-') && !flag.starts_with("--") && flag.contains('c')
                });
                return match after.first() {
                    Some(script) if reads_string => Runs::Script(script.clone()),
                    _ if reads_string => Runs::Nothing,
                    _ => Runs::Program(program),
                };
            }
            "eval" => return Runs::Script(tail.join(" ")),
            "builtin" | "nohup" | "noglob" | "time" | "!" | "{" | "if" | "then" | "else"
            | "elif" | "do" | "while" | "until" => skip_flags(tail, &[]),
            _ => return Runs::Program(program),
        };
    }
}

/// `words` after leading flags (`-x`, and the value of each flag in
/// `with_value`), and after a `--` that ends them.
fn skip_flags<'a>(words: &'a [String], with_value: &[&str]) -> &'a [String] {
    let mut rest = words;
    while let Some((flag, tail)) = rest.split_first() {
        if flag == "--" {
            return tail;
        }
        if !(flag.starts_with('-') || flag.starts_with('+')) || flag.len() < 2 {
            return rest;
        }
        rest = if with_value.contains(&flag.as_str()) {
            tail.get(1..).unwrap_or_default()
        } else {
            tail
        };
    }
    rest
}

/// One piece of a shell glob.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GlobToken {
    Literal(u8),
    /// `?`, or a `[…]` class taken as any one character.
    One,
    Any,
}

/// Whether a shell glob (`*`, `?`, and `[…]` taken as any one character)
/// could expand to `name`. A word without them must equal it. Iterative,
/// O(pattern × name): the pattern is the model's. A `[` is a class only
/// when a `]` follows it somewhere, so no `[` scans the rest in vain
/// (ruling A2 M1). As in bash, a `]` first in a class (after `[`, `[!` or
/// `[^`) is a member, not its end (rereview M4): `[]s]` is one character.
fn glob_matches(pattern: &[u8], name: &[u8]) -> bool {
    let last_close = pattern.iter().rposition(|&byte| byte == b']');
    let mut tokens = Vec::with_capacity(pattern.len());
    let mut index = 0;
    while let Some(&byte) = pattern.get(index) {
        index += 1;
        // Where a `[` here would look for its closing `]`.
        let members = || {
            let mut from = index;
            if matches!(pattern.get(from), Some(b'!' | b'^')) {
                from += 1;
            }
            if pattern.get(from) == Some(&b']') {
                from += 1;
            }
            from
        };
        tokens.push(match byte {
            b'*' => GlobToken::Any,
            b'?' => GlobToken::One,
            b'[' if last_close.is_some_and(|close| close >= members()) => {
                let from = members();
                let close = pattern[from..]
                    .iter()
                    .position(|&byte| byte == b']')
                    .unwrap_or_default();
                index = from + close + 1;
                GlobToken::One
            }
            b'[' => GlobToken::Literal(b'['),
            other => GlobToken::Literal(other),
        });
    }
    let (mut token, mut at) = (0, 0);
    // The last `*` and the name position it was tried at.
    let mut star: Option<(usize, usize)> = None;
    while at < name.len() {
        match tokens.get(token) {
            Some(GlobToken::One) => {
                token += 1;
                at += 1;
            }
            Some(GlobToken::Literal(byte)) if *byte == name[at] => {
                token += 1;
                at += 1;
            }
            Some(GlobToken::Any) => {
                star = Some((token, at));
                token += 1;
            }
            _ => match star {
                Some((star_token, star_at)) => {
                    star = Some((star_token, star_at + 1));
                    token = star_token + 1;
                    at = star_at + 1;
                }
                None => return false,
            },
        }
    }
    tokens[token..].iter().all(|token| *token == GlobToken::Any)
}

/// Whether a host a bruh asks to reach is this computer: loopback, the
/// unspecified address, `localhost` or a `.localhost` name, in any form a
/// resolver accepts (`127.1`, `0x7f000001`, `[::1]:3001`). A bruh that
/// reached the local Bruhs API could approve its own requests.
#[must_use]
pub fn is_local_host(host: &str) -> bool {
    let host = host.trim().to_ascii_lowercase();
    let bare = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or_default()
    } else if host.matches(':').count() == 1 {
        host.split(':').next().unwrap_or_default()
    } else {
        host.as_str()
    };
    let bare = bare.trim_end_matches('.');
    if bare == "localhost" || bare.ends_with(".localhost") {
        return true;
    }
    // Strip RFC 6874 IPv6 zone/scope identifiers (`[::1%25lo0]`, `::1%lo0`)
    // before parsing so scoped loopback addresses never bypass the local check.
    let v6_bare = bare.split('%').next().unwrap_or(bare);
    if let Ok(ip) = v6_bare.parse::<std::net::Ipv6Addr>() {
        return is_local_ip(ip.into());
    }
    loose_ipv4(bare).is_some_and(|ip| is_local_ip(ip.into()))
}

/// The host a network tool call of a bruh run reaches, lowercased and
/// without its port or brackets: SandboxNetworkAccess's `host` and
/// WebFetch's URL host. `None` for any other tool.
#[must_use]
pub fn network_host(tool: &str, input: &Value) -> Option<String> {
    let target = match tool {
        "SandboxNetworkAccess" => input["host"].as_str()?,
        "WebFetch" => input["url"].as_str()?,
        _ => return None,
    };
    super::computer::page_host(target)
}

/// Whether a URL's host is this computer by name or literal address
/// ([`is_local_host`]). A name that resolves here takes a lookup the
/// service makes before it asks.
#[must_use]
pub fn is_local_url(url: &str) -> bool {
    super::computer::page_host(url).is_some_and(|host| is_local_host(&host))
}

/// Whether an address is this computer: loopback, unspecified, `0.0.0.0/8`,
/// or the IPv4-mapped IPv6 form of one of those.
#[must_use]
pub fn is_local_ip(ip: std::net::IpAddr) -> bool {
    let local_v4 = |ip: std::net::Ipv4Addr| ip.is_loopback() || ip.octets()[0] == 0;
    match ip {
        std::net::IpAddr::V4(ip) => local_v4(ip),
        std::net::IpAddr::V6(ip) => {
            ip.is_loopback() || ip.is_unspecified() || ip.to_ipv4_mapped().is_some_and(local_v4)
        }
    }
}

/// An IPv4 address in the forms `inet_aton` accepts: one to four parts,
/// each decimal, octal (leading 0) or hex (0x), the last filling the rest.
fn loose_ipv4(host: &str) -> Option<std::net::Ipv4Addr> {
    let number = |part: &str| -> Option<u64> {
        if let Some(hex) = part.strip_prefix("0x") {
            u64::from_str_radix(hex, 16).ok()
        } else if part.len() > 1 && part.starts_with('0') {
            u64::from_str_radix(&part[1..], 8).ok()
        } else if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
            part.parse().ok()
        } else {
            None
        }
    };
    let parts = host.split('.').map(number).collect::<Option<Vec<u64>>>()?;
    let (last, head) = parts.split_last()?;
    if head.len() > 3 || head.iter().any(|part| *part > 255) {
        return None;
    }
    if *last >= 1u64 << (8 * (4 - head.len())) {
        return None;
    }
    let value = head.iter().enumerate().fold(*last, |value, (index, part)| {
        value | part << (24 - 8 * index)
    });
    u32::try_from(value).ok().map(std::net::Ipv4Addr::from)
}

fn is_env_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The git subcommand after global options such as `-C dir` or `-c k=v`.
fn git_subcommand<'a>(words: &[&'a str]) -> Option<&'a str> {
    let mut words = words.iter();
    while let Some(&word) = words.next() {
        match word {
            "-C" | "-c" | "--git-dir" | "--work-tree" | "--namespace" => {
                words.next();
            }
            _ if word.starts_with('-') => {}
            _ => return Some(word),
        }
    }
    None
}

/// Claude deny rules for a run: delivery stays off unless the gate allows
/// it, and the vault rules ([`VAULT_DENY_RULES`]) always hold.
#[must_use]
pub fn claude_deny_rules(access: &BruhAccess, level: AccessLevel) -> Vec<&'static str> {
    let delivery = if gate(access, level, GatedAction::Delivery) == Gate::Allow {
        &[][..]
    } else {
        &DELIVERY_DENY_RULES[..]
    };
    [delivery, &VAULT_DENY_RULES[..]].concat()
}

/// Absolute path components with `.` and empty parts dropped; `None` for a
/// relative path or one with `..`.
fn absolute_components(path: &str) -> Option<Vec<&str>> {
    if !path.starts_with('/') {
        return None;
    }
    let parts: Vec<&str> = path
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    (!parts.contains(&"..")).then_some(parts)
}

/// Whether `path` is `folder` or inside it, compared lexically. Relative
/// paths, `..` components and an empty or root folder never count.
///
/// This crate does no I/O, so it can't see symlinks: callers must pass
/// canonical paths (symlinks resolved; for a file that doesn't exist yet,
/// its nearest existing ancestor resolved) or a symlink inside `folder` can
/// lead outside it.
#[must_use]
pub fn inside_folder(path: &str, folder: &str) -> bool {
    match (absolute_components(path), absolute_components(folder)) {
        (Some(path), Some(folder)) => !folder.is_empty() && path.starts_with(&folder),
        _ => false,
    }
}

/// A one line summary of a tool call for an approval card. A command shows
/// its first non-blank line and says how many lines follow; the card's
/// [`approval_detail`] holds the rest.
#[must_use]
pub fn approval_summary(tool: &str, input: &Value) -> String {
    let path = || {
        input["file_path"]
            .as_str()
            .or_else(|| input["notebook_path"].as_str())
    };
    let (summary, more) = match tool {
        "Edit" | "MultiEdit" | "NotebookEdit" => (path().map(|p| format!("Edit {p}")), 0),
        "Write" => (path().map(|p| format!("Write {p}")), 0),
        "Bash" => match input["command"].as_str() {
            Some(command) => {
                let mut lines = command.lines().map(str::trim).filter(|l| !l.is_empty());
                let first = lines.next().unwrap_or_default();
                (Some(format!("Run {first}")), lines.count())
            }
            None => (None, 0),
        },
        "SandboxNetworkAccess" => (
            input["host"].as_str().map(|host| format!("Reach {host}")),
            0,
        ),
        "WebFetch" => (input["url"].as_str().map(|url| format!("Fetch {url}")), 0),
        BRUH_BROWSER_TOOL => (browser_summary(input), 0),
        APP_REQUEST_TOOL => (app_summary(input), 0),
        SEND_MAIL_TOOL => (mail_summary(input), 0),
        BRUH_SECRET_TOOL => match (
            input["name"].as_str(),
            input["env_var"].as_str(),
            secret_argv(input),
        ) {
            (Some(name), Some(env_var), Some(argv)) => {
                let joined = argv.join(" ");
                let mut lines = joined.lines();
                let first = review_text(lines.next().unwrap_or_default());
                (
                    Some(format!(
                        "Use {} as ${} in {}: {first}",
                        review_text(name),
                        review_text(env_var),
                        review_text(input["cwd"].as_str().unwrap_or_default()),
                    )),
                    lines.count(),
                )
            }
            _ => (None, 0),
        },
        _ => (None, 0),
    };
    let summary = summary.unwrap_or_else(|| tool.to_string());
    let mut shown = if summary.chars().count() <= SUMMARY_MAX_CHARS {
        summary
    } else {
        let mut cut: String = summary.chars().take(SUMMARY_MAX_CHARS - 1).collect();
        cut.push('…');
        cut
    };
    match more {
        0 => {}
        1 => shown.push_str(" (+1 more line)"),
        more => shown.push_str(&format!(" (+{more} more lines)")),
    }
    shown
}

/// The most of a tool call an approval card shows, in bytes.
pub const DETAIL_MAX_BYTES: usize = 4096;
/// Ends a detail cut at [`DETAIL_MAX_BYTES`].
pub const DETAIL_CUT_NOTE: &str = "Cut at 4 KB. The full call is longer.";

/// What the call would do in full, for the card to show under its summary:
/// the whole command, the text a write or edit puts in, or the input of any
/// other tool. `None` when the summary already says it all. Cut at
/// [`DETAIL_MAX_BYTES`], ending with [`DETAIL_CUT_NOTE`] when cut, except
/// an app call's or an email's, which is never cut (D16, ruling F12): the
/// call limits keep it small, and the owner sees all of what goes out.
#[must_use]
pub fn approval_detail(tool: &str, input: &Value) -> Option<String> {
    let text = match tool {
        "Bash" => {
            let command = input["command"].as_str()?;
            let summary = approval_summary(tool, input);
            if summary.strip_prefix("Run ") == Some(command.trim()) {
                return None;
            }
            command.to_string()
        }
        "SandboxNetworkAccess" => return None,
        BRUH_BROWSER_TOOL => browser_detail(input, SUMMARY_MAX_CHARS)?,
        BRUH_SECRET_TOOL => vault_key_detail(input)?,
        APP_REQUEST_TOOL => return app_detail(input, SUMMARY_MAX_CHARS),
        SEND_MAIL_TOOL => return mail_detail(input),
        "Write" => input["content"].as_str()?.to_string(),
        "Edit" => edit_text(input),
        "MultiEdit" => input["edits"]
            .as_array()?
            .iter()
            .map(edit_text)
            .collect::<Vec<_>>()
            .join("\n\n"),
        "NotebookEdit" => input["new_source"].as_str()?.to_string(),
        _ => match input {
            Value::Null => return None,
            Value::Object(fields) if fields.is_empty() => return None,
            input => serde_json::to_string_pretty(input).ok()?,
        },
    };
    Some(bounded(text))
}

/// A vault key card's whole detail, never cut: what it runs as, the
/// folder, the variable that gets the key, then the command one argument
/// per line.
fn vault_key_detail(input: &Value) -> Option<String> {
    let argv = secret_argv(input)?
        .into_iter()
        .map(review_text)
        .collect::<Vec<_>>()
        .join("\n");
    Some(format!(
        "{VAULT_KEY_RUNS_AS_YOU}\n\nFolder: {}\nVariable: ${}\nCommand:\n{argv}",
        review_text(input["cwd"].as_str().unwrap_or_default()),
        review_text(input["env_var"].as_str()?),
    ))
}

/// Whether a vault key card (the request's operation and `cwd`) shows the
/// whole command: its detail fits in [`DETAIL_MAX_BYTES`]. One that
/// doesn't is refused ([`VAULT_KEY_TOO_LONG`]), never cut.
#[must_use]
pub fn vault_key_card_fits(input: &Value) -> bool {
    vault_key_detail(input).is_some_and(|detail| detail.len() <= DETAIL_MAX_BYTES)
}

/// A vault key request's command, when every argument is text.
fn secret_argv(input: &Value) -> Option<Vec<&str>> {
    input["command"]
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect()
}

fn edit_text(edit: &Value) -> String {
    let old = edit["old_string"].as_str().unwrap_or_default();
    let new = edit["new_string"].as_str().unwrap_or_default();
    format!("Replace:\n{old}\nWith:\n{new}")
}

fn bounded(text: String) -> String {
    if text.len() <= DETAIL_MAX_BYTES {
        return text;
    }
    let mut end = DETAIL_MAX_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n\n{DETAIL_CUT_NOTE}", &text[..end])
}

/// Identity of a tool call: lowercase hex SHA-256 of the tool, a newline
/// and the compact JSON input.
#[must_use]
pub fn approval_fingerprint(tool: &str, input: &Value) -> String {
    format!("{:x}", Sha256::digest(format!("{tool}\n{input}")))
}

/// The tools a bruh run is offered beyond its shell and files, as the run
/// preamble names them (D19).
#[derive(Debug, Clone, Copy, Default)]
pub struct PreambleTools<'a> {
    /// Its Computer is on, so it has `local_browser`.
    pub computer: bool,
    /// With the browser, it has a vault login it can fill.
    pub vault_logins: bool,
    /// The keys it may use through [`BRUH_SECRET_TOOL`], empty when the
    /// tool isn't offered.
    pub vault_keys: &'a [String],
    /// The names of the apps it may call, empty when the app tools aren't
    /// offered.
    pub apps: &'a [String],
    /// The account labels of the mailboxes `send_mail` sends from, empty
    /// when it isn't offered.
    pub mail: &'a [String],
}

/// Whether `new` lets a bruh do anything `old` didn't: a higher level, or
/// Send as me or Can deliver switched on (final review A2 I1).
#[must_use]
pub fn raises_access(old: &BruhAccess, new: &BruhAccess) -> bool {
    let rank = |level: AccessLevel| match level {
        AccessLevel::ReadOnly => 0,
        AccessLevel::Ask => 1,
        AccessLevel::Full => 2,
    };
    rank(new.level) > rank(old.level)
        || (new.send_as_me && !old.send_as_me)
        || (new.can_deliver && !old.can_deliver)
}

/// The access controls a page on another address can't use (fix wave B):
/// each one that would raise the stored bruh ([`raises_access`]), its
/// Computer included. Lowering stays open: a switch the bruh has on, a
/// level at or under the stored one and whatever the form shows now stay
/// pressable, so an unsaved raise can always be taken back. Both apps lock
/// the same controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaiseLocks {
    /// The stored access and Computer, when this page can't raise them.
    stored: Option<(BruhAccess, bool)>,
}

impl RaiseLocks {
    /// `owner_only` is whether the service refused this page as not the
    /// owner's own; `access` and `computer` are what the bruh has stored.
    #[must_use]
    pub fn new(owner_only: bool, access: &BruhAccess, computer: bool) -> Self {
        Self {
            stored: owner_only.then(|| (access.clone(), computer)),
        }
    }

    /// Whether any control is locked.
    #[must_use]
    pub fn any(&self) -> bool {
        self.stored.is_some()
    }

    /// Whether `level` is locked while the form shows `chosen`.
    #[must_use]
    pub fn level(&self, level: AccessLevel, chosen: AccessLevel) -> bool {
        level != chosen
            && self.stored.as_ref().is_some_and(|(access, _)| {
                raises_access(
                    access,
                    &BruhAccess {
                        level,
                        ..access.clone()
                    },
                )
            })
    }

    /// Whether Send as me is locked while its switch shows `shown`.
    #[must_use]
    pub fn send_as_me(&self, shown: bool) -> bool {
        !shown
            && self
                .stored
                .as_ref()
                .is_some_and(|(access, _)| !access.send_as_me)
    }

    /// Whether Can deliver is locked while its switch shows `shown`.
    #[must_use]
    pub fn can_deliver(&self, shown: bool) -> bool {
        !shown
            && self
                .stored
                .as_ref()
                .is_some_and(|(access, _)| !access.can_deliver)
    }

    /// Whether the Computer switch is locked while it shows `shown`.
    #[must_use]
    pub fn computer(&self, shown: bool) -> bool {
        !shown && self.stored.as_ref().is_some_and(|(_, computer)| !computer)
    }
}

/// The opening lines of every bruh run: its name, what it may do and, when
/// its Computer is on, its browser and, with a usable login, how it fills
/// vault logins; the vault keys it may use; the apps it may call and the
/// mailboxes it may send from, and then what sending as the owner needs at
/// its level. A bruh with no app or mail tool, or at Read only, is told
/// never to send in the owner's name, and no apps or mailboxes are listed.
#[must_use]
pub fn run_preamble(
    name: &str,
    access: &BruhAccess,
    level: AccessLevel,
    tools: &PreambleTools<'_>,
) -> String {
    let access_line = match level {
        AccessLevel::ReadOnly => "Access: read only. You can read files in your working folder but change nothing. Produce a reviewable answer or draft.",
        AccessLevel::Ask => "Access: ask first. You may edit files and run commands in your working folder. Each change waits for the owner's approval; if one is denied, continue without it and say so.",
        AccessLevel::Full => "Access: full. You may edit files and run commands in your working folder without asking.",
    };
    let mut lines = vec![format!("Your name is {name}."), access_line.to_string()];
    if tools.computer {
        lines.push("You have your own browser, the local_browser tool. It keeps its logins between runs. If the owner takes control, your next step waits until they hand it back.".to_string());
        // The browser's input is a write, never a card, so the send lines
        // below never cover it (final review A1 I3).
        lines.push(BROWSER_NEVER_SEND_PREAMBLE.to_string());
        if tools.vault_logins {
            lines.push(VAULT_PREAMBLE.to_string());
        }
    }
    if !tools.vault_keys.is_empty() {
        lines.push(format!(
            "Vault keys you may use: {}. {SECRET_PREAMBLE}",
            tools.vault_keys.join(", ")
        ));
    }
    // Read only bruhs get no app or mail tools; never list any there.
    let (apps, mail) = if level == AccessLevel::ReadOnly {
        (&[][..], &[][..])
    } else {
        (tools.apps, tools.mail)
    };
    if !apps.is_empty() {
        lines.push(format!(
            "Apps you may use: {}. {APPS_PREAMBLE}",
            preamble_names(apps)
        ));
    }
    if !mail.is_empty() {
        lines.push(format!(
            "send_mail sends email as the owner from {}.",
            preamble_names(mail)
        ));
    }
    if gate(access, level, GatedAction::Delivery) != Gate::Allow {
        lines.push("Never push, merge or open pull requests.".to_string());
    }
    let sends = !apps.is_empty() || !mail.is_empty();
    let (send_line, asks) = match (sends, level) {
        (false, _) | (true, AccessLevel::ReadOnly) => (NEVER_SEND_PREAMBLE, false),
        (true, AccessLevel::Ask) => (SEND_ASK_PREAMBLE, true),
        (true, AccessLevel::Full) if access.send_as_me => (SEND_AS_ME_PREAMBLE, false),
        (true, AccessLevel::Full) => (SEND_APPROVAL_PREAMBLE, true),
    };
    lines.push(send_line.to_string());
    if asks {
        lines.push(APPROVAL_CARD_PREAMBLE.to_string());
    }
    lines.join("\n")
}

/// At most [`PREAMBLE_MAX_NAMES`] names, each through `review_text`.
fn preamble_names(names: &[String]) -> String {
    names
        .iter()
        .take(PREAMBLE_MAX_NAMES)
        .map(|name| review_text(name))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests;
