//! Explicit sign-in for a saved ACP provider on this device.
//!
//! Methods, `authenticate` and `logout` follow the ACP authentication spec
//! (<https://agentclientprotocol.com/protocol/v1/authentication>). Whether the
//! user signed in is Bruhs's own record, described below.
//!
//! # The saved sign-in record
//!
//! ACP lets an agent list its sign-in methods (`authMethods` in the
//! `initialize` response) and accept `authenticate`, but no request asks it
//! who is signed in. A session that opens proves nothing either: an agent may
//! allow anonymous sessions. So Bruhs saves a record only when the user signs
//! in from the account page, and the record holds a fingerprint of what that
//! sign-in applied to. When the fingerprint stops matching, the agent reads as
//! signed out until the user signs in again.
//!
//! ## What the fingerprint covers
//!
//! A sign-in belongs to one program, started one way, reading one user's
//! stored credentials. Each input follows from one of those three.
//!
//! The program. The executable is resolved the way the launch resolves it:
//! a configured path as given, a bare name as the first match on the launch
//! `PATH`. Links are followed, and the identity of the file they reach is
//! recorded: its path, size, modification and creation times, and on Unix its
//! device and inode numbers. Upgrades either write a new file (a new inode)
//! or point a link at a new release (a new path). Size and times alone would
//! miss some upgrades, because npm gives every installed file the same fixed
//! modification time. Contents are not hashed: an agent binary can be hundreds
//! of megabytes, and this runs every time the account page opens. The release
//! Bruhs installed from the registry (agent ID and version) is recorded too,
//! because a launcher such as `npx` stays the same file across releases.
//!
//! How it is started. The arguments, the agent's saved variables (plain
//! values as text, secrets only as their references) and the secret source
//! bindings for this agent (variable, source, source account, reference). No
//! secret value is hashed, so the record on disk holds nothing derived from a
//! credential. A rotated secret behind the same reference keeps the record;
//! the account page still opens a fresh session to check that the agent works.
//!
//! Whose credentials it reads. The user profile directories the agent would
//! see, resolved from its launch environment: Bruhs's own environment with
//! the agent's plain variables on top.
//!
//! - Unix and macOS: `HOME`, the XDG config directory and the XDG data
//!   directory. The XDG Base Directory spec puts user settings under
//!   `XDG_CONFIG_HOME` (default `$HOME/.config`) and user files under
//!   `XDG_DATA_HOME` (default `$HOME/.local/share`), and says relative values
//!   are invalid and must be ignored. Its state and cache directories hold
//!   history, logs and disposable files, not credentials, so they are left
//!   out.
//! - Windows: `USERPROFILE` and the roaming and local application data
//!   folders (`APPDATA`, `LOCALAPPDATA`, by default under `AppData`).
//!
//! The resolved directories are recorded rather than the raw variables, so
//! setting `XDG_CONFIG_HOME` to its own default changes nothing. Other
//! inherited variables are left out, so a new terminal type or locale does not
//! sign the user out.
//!
//! Known gaps: credentials an agent keeps in the OS keychain, or finds through
//! a variable Bruhs does not set, can change without changing the
//! fingerprint, and so can a script that the arguments name.
//!
//! The fingerprint changed in BNLE-123 (scheme `bruhs.acp.sign-in.v2`).
//! Records saved by earlier builds no longer match, so each agent reads as
//! signed out once; signing in again from the account page saves a new
//! record.
//!
//! The fingerprint is the hex SHA-256 of a JSON document whose first field
//! names the scheme; changing any input's meaning or encoding needs a new
//! scheme name. A variable bound to a secret source is replaced at launch, so
//! the fingerprint resolves the launch environment without it and records
//! the binding instead.
//!
//! ## Saving and clearing the record
//!
//! There is one record per agent, written atomically and held under a lock
//! file while an account action runs. Account actions apply only to an agent
//! Bruhs starts itself and that is turned on. Discovery never saves a
//! sign-in, because its session may be anonymous; it clears one only when
//! the agent refuses the session outright, and a discovery that failed for
//! another reason keeps what is saved. Clearing removes only a record that
//! matches; a stale one already reads as signed out and is replaced by the
//! next sign-in.
use bruhs_models::agent_extensions::{valid_environment_name, AcpInstance};
use serde_json::{json, Value};
use std::{io, path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{mpsc, oneshot},
};

use crate::terminal::{TerminalInfo, TerminalManager, TerminalSpec};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Agent,
    Credentials,
    Terminal,
}
#[derive(Clone)]
pub struct Method {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: Kind,
    pub variables: Vec<String>,
    pub link: Option<String>,
}
#[derive(Clone)]
pub struct Account {
    pub methods: Vec<Method>,
    pub logout: bool,
    pub ready: bool,
    pub confirmed: bool,
    pub notice: Option<String>,
    pub website: Option<String>,
}
pub enum Action {
    Discover,
    SignIn(String),
    SignOut,
}
pub enum Event {
    Browser {
        url: String,
        response: oneshot::Sender<bool>,
    },
    Terminal(TerminalManager, TerminalInfo),
    Verifying,
}

fn web_url(v: &Value) -> Option<String> {
    let s = v.as_str().filter(|s| s.len() <= 2048)?;
    let url = url::Url::parse(s).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}
fn methods(v: &Value) -> Vec<Method> {
    let mut out = Vec::new();
    for m in v.as_array().into_iter().flatten() {
        let Some(id) = m["id"]
            .as_str()
            .filter(|s| !s.trim().is_empty() && s.len() <= 128 && !s.chars().any(char::is_control))
        else {
            continue;
        };
        if out.iter().any(|o: &Method| o.id == id) {
            continue;
        }
        let kind = match m["type"].as_str() {
            None | Some("agent") => Kind::Agent,
            Some("terminal") => Kind::Terminal,
            Some("env_var") => Kind::Credentials,
            _ => continue,
        };
        let text = |s: &str, n| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(n)
                .collect::<String>()
        };
        out.push(Method {
            id: id.into(),
            name: text(
                m["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(id),
                128,
            ),
            description: text(m["description"].as_str().unwrap_or_default(), 512),
            kind,
            variables: m["vars"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| {
                    v["name"]
                        .as_str()
                        .filter(|s| s.len() <= 128 && valid_environment_name(s))
                        .map(str::to_owned)
                })
                .take(16)
                .collect(),
            link: web_url(&m["link"]),
        });
        if out.len() == 32 {
            break;
        }
    }
    out
}

async fn command(instance: &AcpInstance, cwd: &Path) -> io::Result<Command> {
    let mut cmd = super::process_command(Path::new(instance.executable()), cwd);
    let managed = crate::secret_sources::for_target(&format!("acp/{}", instance.id)).await?;
    crate::agent_extensions::environment::apply(&mut cmd, instance, &managed).await?;
    cmd.args(&instance.args);
    Ok(cmd)
}

struct Connection {
    #[cfg(unix)]
    _group: super::process::ProcessGroup,
    _child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    initialized: Value,
    credential_variables: Vec<String>,
    next_id: u64,
}
impl Connection {
    async fn start(instance: &AcpInstance, cwd: &Path) -> io::Result<Self> {
        let mut cmd = command(instance, cwd).await?;
        let mut child = cmd.stdin(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("child stdin was not piped"))?;
        let output = BufReader::new(
            child
                .stdout
                .take()
                .ok_or_else(|| io::Error::other("child stdout was not piped"))?,
        );
        let mut conn = Self {
            #[cfg(unix)]
            _group: super::process::ProcessGroup::of(&child),
            _child: child,
            input,
            output,
            initialized: Value::Null,
            credential_variables: Vec::new(),
            next_id: 1,
        };
        let params = json!({
            "protocolVersion": 1,
            "clientInfo": {"name": "bruhs-provider-sign-in", "version": env!("CARGO_PKG_VERSION")},
            "clientCapabilities": {"auth": {"terminal": true}, "elicitation": {"url": {}}}
        });
        let result = conn.request("initialize", params, None).await?;
        if result["protocolVersion"] != 1 {
            return Err(io::Error::other("This provider did not negotiate ACP v1."));
        }
        // An anonymous session can succeed even when a credential method has no key.
        for method in methods(&result["authMethods"]) {
            for name in method.variables {
                let configured = cmd
                    .as_std()
                    .get_envs()
                    .find(|(key, _)| {
                        key.to_str().is_some_and(|key| {
                            bruhs_models::agent_extensions::same_environment_name(key, &name)
                        })
                    })
                    .map_or_else(
                        || std::env::var_os(&name).is_some_and(|v| !v.is_empty()),
                        |(_, v)| v.is_some_and(|v| !v.is_empty()),
                    );
                if configured {
                    conn.credential_variables.push(name);
                }
            }
        }
        conn.initialized = result;
        Ok(conn)
    }
    async fn write(&mut self, v: Value) -> io::Result<()> {
        let mut bytes = serde_json::to_vec(&v)?;
        bytes.push(b'\n');
        self.input.write_all(&bytes).await
    }
    async fn request(
        &mut self,
        method: &str,
        params: Value,
        events: Option<&mpsc::Sender<Event>>,
    ) -> io::Result<Value> {
        let id = self.next_id;
        self.next_id += 1;
        let exchange = async {
            self.write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
                .await?;
            let mut line = Vec::new();
            loop {
                line.clear();
                let size = (&mut self.output)
                    .take(256 * 1024 + 1)
                    .read_until(b'\n', &mut line)
                    .await?;
                if size == 0 || size > 256 * 1024 {
                    return Err(io::Error::other(
                        "The sign-in process closed or returned an oversized response.",
                    ));
                }
                let msg: Value = serde_json::from_slice(&line)?;
                if msg["jsonrpc"] != "2.0" {
                    return Err(io::Error::other("Invalid ACP response."));
                }
                if msg.get("method").is_none() && msg["id"] == id {
                    if let Some(error) = msg.get("error") {
                        let kind = if error["code"] == -32000 {
                            io::ErrorKind::PermissionDenied
                        } else {
                            io::ErrorKind::Other
                        };
                        return Err(io::Error::new(
                            kind,
                            format!("The agent rejected {method} (ACP {}).", error["code"]),
                        ));
                    }
                    return msg.get("result").cloned().ok_or_else(|| {
                        io::Error::other("The ACP response is missing its result.")
                    });
                }
                let Some(request_id) = msg.get("id").filter(|_| msg.get("method").is_some()) else {
                    continue;
                };
                let response = if matches!(
                    msg["method"].as_str(),
                    Some("elicitation/create" | "session/elicitation" | "_session/elicitation")
                ) {
                    let params = &msg["params"];
                    let mut accepted = false;
                    if params["mode"] == "url"
                        && params["elicitationId"]
                            .as_str()
                            .is_some_and(|s| !s.is_empty() && s.len() <= 128)
                    {
                        if let (Some(events), Some(url)) = (events, web_url(&params["url"])) {
                            let (response, answer) = oneshot::channel();
                            events
                                .send(Event::Browser { url, response })
                                .await
                                .map_err(|_| io::Error::other("Sign-in closed."))?;
                            accepted = answer.await.unwrap_or(false);
                        }
                    }
                    json!({"jsonrpc":"2.0","id":request_id,"result":{"action":if accepted{"accept"}else{"decline"}}})
                } else {
                    json!({"jsonrpc":"2.0","id":request_id,"error":{"code":-32601,"message":"Unsupported during sign-in."}})
                };
                self.write(response).await?;
            }
        };
        if method == "authenticate" {
            return exchange.await;
        }
        tokio::time::timeout(Duration::from_secs(30), exchange)
            .await
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("The provider timed out during {method}."),
                )
            })?
    }
    async fn verify(&mut self, cwd: &Path) -> io::Result<()> {
        let session = self
            .request("session/new", json!({"cwd":cwd,"mcpServers":[]}), None)
            .await?;
        if !session["sessionId"].as_str().is_some_and(|s| !s.is_empty()) {
            return Err(io::Error::other(
                "The provider did not return a session after sign-in.",
            ));
        }
        Ok(())
    }
}

pub(super) async fn kiro_agents(
    instance: &AcpInstance,
    cwd: &Path,
) -> io::Result<crate::agent_extensions::kiro::Agents> {
    let mut conn = Connection::start(instance, cwd).await?;
    let template = conn
        .request("_kiro/config/template", json!({}), None)
        .await?;
    Ok(crate::agent_extensions::kiro::Agents::from_template(
        &template,
    ))
}

struct ActiveTerminal(TerminalManager, String);
impl Drop for ActiveTerminal {
    fn drop(&mut self) {
        self.0.close(&self.1);
    }
}
async fn terminal(
    instance: &AcpInstance,
    cwd: &Path,
    method: &Value,
    events: &mpsc::Sender<Event>,
) -> io::Result<()> {
    let cmd = command(instance, cwd).await?;
    let process = cmd.as_std();
    let mut launch = crate::pty::CommandBuilder::new(process.get_program());
    launch.args(process.get_args());
    for (k, v) in process.get_envs() {
        if let Some(v) = v {
            launch.env(k, v)
        } else {
            launch.env_remove(k)
        }
    }
    if let Some(args) = method.get("args") {
        for arg in args
            .as_array()
            .ok_or_else(|| io::Error::other("Invalid terminal arguments."))?
        {
            launch.arg(
                arg.as_str()
                    .ok_or_else(|| io::Error::other("Invalid terminal argument."))?,
            );
        }
    }
    if let Some(env) = method.get("env") {
        for (name, value) in env
            .as_object()
            .ok_or_else(|| io::Error::other("Invalid terminal environment."))?
        {
            if !valid_environment_name(name) {
                return Err(io::Error::other(
                    "Invalid variable name in terminal method.",
                ));
            }
            if !crate::connections::PRIVATE_ENV
                .iter()
                .any(|key| name.eq_ignore_ascii_case(key))
            {
                launch.env(
                    name,
                    value
                        .as_str()
                        .ok_or_else(|| io::Error::other("Invalid terminal variable."))?,
                );
            }
        }
    }
    let term = TerminalManager::new();
    let manager = term.clone();
    let spec = TerminalSpec {
        cwd: Some(cwd.into()),
        title: Some(format!("Sign in to {}", instance.name)),
        cols: Some(80),
        rows: Some(12),
        ..Default::default()
    };
    let (done, exit) = oneshot::channel();
    // A cancelled spawn still closes the PTY when the background result is dropped.
    let (info, _guard) = tokio::task::spawn_blocking(move || {
        let info = manager
            .create_command(spec, Some(launch), Some(done))
            .map_err(io::Error::other)?;
        let guard = ActiveTerminal(manager, info.id.clone());
        Ok::<_, io::Error>((info, guard))
    })
    .await
    .map_err(io::Error::other)??;
    events
        .send(Event::Terminal(term, info))
        .await
        .map_err(|_| io::Error::other("Sign-in closed."))?;
    if !exit.await.unwrap_or(false) {
        return Err(login_unfinished(&instance.name));
    }
    Ok(())
}

mod confirmation;
use confirmation::Confirmation;

fn login_unfinished(name: &str) -> io::Error {
    io::Error::other(format!(
        "The {name} sign-in command exited before sign-in finished. Choose the method again and complete the steps in the terminal."
    ))
}
fn ensure_bruhs_starts_it_and_it_is_on(instance: &AcpInstance) -> io::Result<()> {
    let name = &instance.name;
    if instance.driver.is_some() {
        return Err(io::Error::other(format!(
            "{name} signs in through its own command line tool. Sign in there, then reopen Manage sign-in."
        )));
    }
    if !instance.enabled {
        return Err(io::Error::other(format!(
            "{name} is turned off. Turn it on in the Providers settings, then sign in."
        )));
    }
    Ok(())
}
fn method_gone(name: &str) -> io::Error {
    io::Error::other(format!(
        "{name} stopped offering this sign-in method. Reopen Manage sign-in to see the methods it offers now."
    ))
}
fn saved_state(explicit: bool, ready: bool, notice: bool) -> Option<bool> {
    (explicit || (!ready && !notice)).then_some(ready)
}

pub async fn run(id: &str, action: Action, events: mpsc::Sender<Event>) -> io::Result<Account> {
    let instance = crate::agent_extensions::load_config()?
        .acp
        .into_iter()
        .find(|i| i.id == id)
        .ok_or_else(|| io::Error::other("This provider was removed."))?;
    ensure_bruhs_starts_it_and_it_is_on(&instance)?;
    let dir = bruhs_os::temp::tempdir()?;
    let cwd = dir.path();
    let marker = Confirmation::new(&instance)?;
    let _lock = marker.lock()?;
    let mut conn = Connection::start(&instance, cwd).await?;
    let advertised = methods(&conn.initialized["authMethods"]);
    let logout = !conn.initialized["agentCapabilities"]["auth"]["logout"].is_null()
        && conn.initialized["agentCapabilities"]["auth"]["logout"] != false;
    let mut notice = None;
    let explicit = matches!(action, Action::SignIn(_));
    let ready = match action {
        Action::Discover => match conn.verify(cwd).await {
            Ok(()) => true,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => false,
            Err(e) => {
                notice = Some(e.to_string());
                false
            }
        },
        Action::SignOut => {
            if !logout {
                return Err(io::Error::other("This agent does not offer sign-out."));
            }
            conn.request("logout", json!({}), None).await?;
            false
        }
        Action::SignIn(id) => {
            let method = advertised
                .iter()
                .find(|m| m.id == id)
                .ok_or_else(|| method_gone(&instance.name))?;
            match method.kind {
                Kind::Terminal => {
                    let raw = conn.initialized["authMethods"]
                        .as_array()
                        .and_then(|methods| methods.iter().find(|m| m["id"] == id))
                        .ok_or_else(|| method_gone(&instance.name))?
                        .clone();
                    drop(conn);
                    terminal(&instance, cwd, &raw, &events).await?;
                    conn = Connection::start(&instance, cwd).await?;
                }
                Kind::Agent => {
                    conn.request("authenticate", json!({"methodId":id}), Some(&events))
                        .await?;
                }
                Kind::Credentials => {
                    if !method.variables.is_empty()
                        && !method
                            .variables
                            .iter()
                            .any(|name| conn.credential_variables.contains(name))
                    {
                        return Err(io::Error::other(
                            "Configure the provider’s credential variables first.",
                        ));
                    }
                }
            }
            events
                .send(Event::Verifying)
                .await
                .map_err(|_| io::Error::other("Sign-in closed."))?;
            conn.verify(cwd).await?;
            true
        }
    };
    if let Some(value) = saved_state(explicit, ready, notice.is_some()) {
        marker.set(value)?;
    }
    let website = if advertised.is_empty() {
        instance
            .registry
            .as_ref()
            .and_then(|r| crate::agent_extensions::registry::cached_provider_website(&r.agent_id))
    } else {
        None
    };
    Ok(Account {
        website,
        confirmed: ready && marker.confirmed(),
        notice,
        methods: advertised,
        logout,
        ready,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> AcpInstance {
        let mut agent = AcpInstance::kiro("demo".into(), "Demo Agent".into(), "demo-agent");
        agent.driver = None;
        agent
    }

    fn plain(text: &str) {
        for mark in ['\u{2014}', '\u{2013}', '\u{2022}', '\u{00b7}'] {
            assert!(!text.contains(mark), "{text:?} uses {mark:?}");
        }
        assert!(text.ends_with('.'), "{text:?}");
    }

    #[test]
    fn a_turned_off_provider_says_where_to_turn_it_on() {
        let mut off = agent();
        off.enabled = false;
        let text = ensure_bruhs_starts_it_and_it_is_on(&off)
            .expect_err("off")
            .to_string();
        assert_eq!(
            text,
            "Demo Agent is turned off. Turn it on in the Providers settings, then sign in."
        );
        plain(&text);
        assert!(ensure_bruhs_starts_it_and_it_is_on(&agent()).is_ok());
    }

    #[test]
    fn a_built_in_driver_points_to_its_own_sign_in() {
        let kiro = AcpInstance::kiro("kiro".into(), "Kiro".into(), "");
        let text = ensure_bruhs_starts_it_and_it_is_on(&kiro)
            .expect_err("driver")
            .to_string();
        assert_eq!(
            text,
            "Kiro signs in through its own command line tool. Sign in there, then reopen Manage sign-in."
        );
        plain(&text);
    }

    #[test]
    fn sign_in_failures_say_what_happened_and_what_to_do() {
        let unfinished = login_unfinished("Demo Agent").to_string();
        assert_eq!(
            unfinished,
            "The Demo Agent sign-in command exited before sign-in finished. Choose the method again and complete the steps in the terminal."
        );
        plain(&unfinished);
        let gone = method_gone("Demo Agent").to_string();
        assert_eq!(
            gone,
            "Demo Agent stopped offering this sign-in method. Reopen Manage sign-in to see the methods it offers now."
        );
        plain(&gone);
    }

    #[test]
    fn a_session_opened_by_discovery_may_be_anonymous_and_keeps_what_is_saved() {
        assert_eq!(saved_state(false, true, false), None);
    }

    #[test]
    fn a_session_refused_on_discovery_clears_an_old_confirmation() {
        assert_eq!(saved_state(false, false, false), Some(false));
    }

    #[test]
    fn a_discovery_that_failed_for_another_reason_keeps_what_is_saved() {
        assert_eq!(saved_state(false, false, true), None);
    }

    #[test]
    fn only_an_explicit_sign_in_saves_a_confirmation() {
        assert_eq!(saved_state(true, true, false), Some(true));
        assert_eq!(saved_state(true, false, false), Some(false));
    }
}
