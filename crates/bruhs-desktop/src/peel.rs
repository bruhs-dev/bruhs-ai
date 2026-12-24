use bruhs_core::{AgentTurn, AppState};
use bruhs_desktop::turn::{queued_delta, restart, stream_agent_response, AgentUiEvent};
use bruhs_models::{
    agent::{AgentProvider, ModelId},
    ids::ThreadId,
    logic::transcript::ToolCall,
};
use bruhs_peel::chat::{self, Event, Request, Turn};
use std::{
    collections::HashMap,
    io,
    path::Path,
    sync::Arc,
    task::{self, Poll},
};
use tokio::{
    runtime::{Builder, Handle},
    sync::mpsc,
    task::{AbortHandle, JoinHandle},
};

#[path = "peel/about.rs"]
mod about;
#[path = "peel/account.rs"]
mod account;
#[path = "peel/automations.rs"]
mod automations;
#[cfg(target_os = "macos")]
#[path = "peel/backup.rs"]
mod backup;
#[path = "peel/boards.rs"]
mod boards;
#[path = "peel/code.rs"]
mod code;
#[path = "peel/composer.rs"]
mod composer;
#[cfg(target_os = "macos")]
#[path = "peel/devices.rs"]
mod devices;
#[path = "peel/dictation.rs"]
mod dictation;
mod editors;
#[cfg(target_os = "macos")]
#[path = "peel/environments.rs"]
mod environments;
#[path = "peel/export.rs"]
mod export;
#[path = "peel/inbox.rs"]
mod inbox;
#[cfg(unix)]
mod instance_lock;
#[path = "peel/keymap.rs"]
mod keymap;
#[path = "peel/knowledge.rs"]
mod knowledge;
mod knowledge_storage;
pub mod launcher;
#[cfg(target_os = "macos")]
#[path = "peel/limits.rs"]
mod limits;
mod logging;
#[cfg(target_os = "macos")]
#[path = "peel/maintenance.rs"]
mod maintenance;
#[path = "peel/media.rs"]
mod media;
#[cfg(target_os = "macos")]
#[path = "views/meetings_hub/meeting_actions/transport.rs"]
mod meeting_transport;
#[cfg(target_os = "macos")]
#[path = "peel/meetings.rs"]
mod meetings;
#[path = "peel/move_in.rs"]
mod move_in;
#[path = "peel/panel.rs"]
mod panel;
pub mod paths;
#[path = "peel/people.rs"]
mod people;
#[path = "peel/phone.rs"]
mod phone;
#[cfg(target_os = "macos")]
#[path = "peel/plugins.rs"]
mod plugins;
#[path = "peel/providers.rs"]
mod providers;
#[path = "peel/quota.rs"]
mod quota;
#[cfg(target_os = "macos")]
#[path = "peel/receivers.rs"]
mod receivers;
#[cfg(target_os = "macos")]
#[path = "peel/recording.rs"]
mod recording;
#[cfg(target_os = "macos")]
#[path = "restore_relaunch/process.rs"]
mod restore_relaunch;
#[path = "peel/runtime_models.rs"]
mod runtime_models;
#[expect(
    dead_code,
    reason = "Only the Calendar transport is used in the Peel binary"
)]
pub mod server_client;
#[cfg(target_os = "macos")]
mod shell_path;
#[cfg(target_os = "macos")]
#[path = "peel/speakers.rs"]
mod speakers;
#[path = "peel/task_threads.rs"]
mod task_threads;
#[path = "peel/terminal.rs"]
mod terminal;
#[path = "peel/thread_import.rs"]
mod thread_import;
#[path = "peel/titles.rs"]
mod titles;
#[path = "peel/trust.rs"]
mod trust;
#[path = "peel/turn_events.rs"]
mod turn_events;
#[cfg(target_os = "macos")]
#[path = "peel/vault.rs"]
mod vault;
#[cfg(target_os = "macos")]
#[path = "peel/widgets.rs"]
mod widgets;
#[path = "peel/workbench.rs"]
mod workbench;
#[path = "peel/worktrees.rs"]
mod worktrees;

struct Cancel(AbortHandle);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct ProviderTurn {
    thread: Option<ThreadId>,
    runtime: Handle,
    app: Arc<AppState>,
    run: restart::Run,
    abort: AbortHandle,
    rx: mpsc::UnboundedReceiver<AgentUiEvent>,
    pending: Option<AgentUiEvent>,
}

#[cfg(all(test, unix))]
#[path = "peel/quota_tests.rs"]
mod quota_tests;
#[cfg(all(test, unix))]
#[path = "peel/routing_tests.rs"]
mod routing_tests;
#[cfg(all(test, unix))]
#[path = "peel/steer_tests.rs"]
mod steer_tests;
#[cfg(all(test, unix))]
#[path = "peel/store_tests.rs"]
mod store_tests;
#[cfg(all(test, unix))]
#[path = "peel/tests.rs"]
mod tests;

impl Drop for ProviderTurn {
    fn drop(&mut self) {
        self.run.retire();
        self.abort.abort();
    }
}

impl Turn for ProviderTurn {
    fn steer(&mut self, prompt: String) -> Option<chat::SteerDelivery> {
        let thread = self.thread.clone()?;
        let (app, runtime) = (self.app.clone(), self.runtime.clone());
        Some(Box::new(move || {
            runtime
                .block_on(app.steer(&thread, &prompt))
                .map_err(|error| error.to_string())
        }))
    }

    fn poll_event(&mut self, cx: &mut task::Context<'_>) -> Poll<Event> {
        use AgentUiEvent as Source;
        let event = match self.pending.take() {
            Some(event) => event,
            None => match task::ready!(self.rx.poll_recv(cx)) {
                Some(event) => event,
                None => {
                    return Poll::Ready(Event::Blocked(
                        "Provider disconnected before completion".into(),
                    ))
                }
            },
        };
        Poll::Ready(match queued_delta(event, &mut self.rx, &mut self.pending) {
            Source::Session(session) => Event::Session(Some(session)),
            Source::SessionRejected => Event::Session(None),
            Source::Text(text) => Event::Text(text),
            Source::Thinking(text) => Event::Thinking(text),
            Source::ToolCall { id, tool, input } => Event::Tool(ToolCall {
                id,
                tool,
                input,
                output: None,
                text_offset: None,
                is_error: false,
            }),
            Source::ToolResult {
                tool_use_id,
                content,
                is_error,
            } => Event::Output {
                id: tool_use_id,
                text: content,
                error: is_error,
            },
            Source::Usage(usage) => Event::Usage(turn_events::usage(usage)),
            Source::Result {
                result,
                duration_ms,
                usage,
            } => Event::Result {
                answer: result,
                duration_ms,
                usage: Some(turn_events::usage(usage)),
            },
            Source::ResponseMedia(bindings) => Event::Media(bindings),
            Source::QuestionFiles(files) => Event::Files(files),
            Source::QuotaBlocked(reset) => Event::Limited(reset),
            Source::Error(message) => Event::Failed(message),
            Source::Done => Event::Done,
            Source::PermissionRequest(request) if request.can_answer => self.question(request),
            Source::PermissionRequest(request) => self.permission(request),
            Source::PermissionCancelled(id) => Event::PermissionCancelled(id),
            Source::SecretRequest(request) => self.secret(request),
            Source::SecretResolved(id) => Event::SecretResolved(id),
            Source::ThreadRequest(request) => {
                let app = self.app.clone();
                let bruhs_models::thread_link::ThreadRequest {
                    id,
                    thread_id,
                    operation,
                } = request;
                Event::Threads(chat::ThreadCall::new(operation, move |reply| {
                    if let Err(error) = app.thread_links().resolve(&thread_id, &id, reply) {
                        tracing::debug!("thread request answer was not delivered: {error}");
                    }
                }))
            }
        })
    }
}

async fn open_browser(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let mut browser = tokio::process::Command::new("open");
    #[cfg(windows)]
    let mut browser = {
        let mut cmd = tokio::process::Command::new("rundll32.exe");
        cmd.arg("url.dll,FileProtocolHandler");
        cmd
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut browser = tokio::process::Command::new("xdg-open");
    browser
        .arg(url)
        .kill_on_drop(true)
        .status()
        .await
        .is_ok_and(|s| s.success())
}

fn file_store(prefs: bruhs_desktop::snapshots::Preferences) -> chat::FileStore {
    #[cfg(not(target_os = "macos"))]
    let _ = prefs;
    let store = chat::FileStore::new(bruhs_core::write_upload, bruhs_core::is_upload_path);
    #[cfg(target_os = "macos")]
    let store = {
        use bruhs_desktop::snapshots;
        store.with_window_capture(
            move || {
                snapshots::pick_window(prefs, None).map(|capture| {
                    capture.map(|capture| chat::WindowCapture {
                        image: capture.image,
                        text: capture.text,
                    })
                })
            },
            move |image| snapshots::feedback(prefs, None, image),
        )
    };
    store
}

#[cfg(all(test, unix))]
fn desktop(
    runtime: Handle,
    app: Arc<AppState>,
    root: Option<&Path>,
    model: ModelId,
) -> io::Result<impl peel::App> {
    desktop_with_store(runtime, app, root, model, file_store)
}

#[cfg(all(test, unix))]
fn desktop_with_store(
    runtime: Handle,
    app: Arc<AppState>,
    root: Option<&Path>,
    model: ModelId,
    store: impl FnOnce(bruhs_desktop::snapshots::Preferences) -> chat::FileStore,
) -> io::Result<impl peel::App> {
    desktop_with_preferences(
        runtime,
        app,
        root,
        model,
        store,
        bruhs_desktop::capture_preferences::Preferences::load(),
        None,
    )
}

fn desktop_with_preferences(
    runtime: Handle,
    app: Arc<AppState>,
    root: Option<&Path>,
    model: ModelId,
    store: impl FnOnce(bruhs_desktop::snapshots::Preferences) -> chat::FileStore,
    mut preferences: bruhs_desktop::capture_preferences::Preferences,
    history: Option<std::path::PathBuf>,
) -> io::Result<impl peel::App> {
    let mut tasks = HashMap::<String, JoinHandle<()>>::new();
    let metadata = runtime.clone();
    let account = account::account(runtime.clone());
    let data_dir = bruhs_os::BaseDirs::new()
        .ok_or_else(|| io::Error::other("No application data directory available"))?
        .data_dir()
        .join("bruhs-ai");
    let mut shortcuts = bruhs_models::logic::keybindings::rules_from_saved(
        std::mem::take(&mut preferences.keybindings),
        preferences.keybinding_schema,
    );
    let keymap = paths::desktop_state_file().map(|state| {
        let opener = runtime.clone();
        let (file, saved) = keymap::File::load_with_rules(
            state.with_file_name("keybindings.json"),
            Box::new(move |path| {
                path.to_str()
                    .is_some_and(|path| opener.block_on(open_browser(path)))
            }),
        );
        if let Some(saved) = saved {
            shortcuts = saved;
        }
        file
    });
    let store = store(preferences.snapshots.unwrap_or_default());
    let usage = runtime.clone();
    let resources = app.clone();
    let shells = terminal::launcher(runtime.clone(), app.terminals().clone());
    let custom_themes = preferences.custom_themes.take();
    let thread_notifications = preferences.thread_notifications.take();
    let appearance = preferences
        .appearance
        .take()
        .unwrap_or_else(|| serde_json::json!({}));
    let voice = dictation::import(&preferences);
    #[cfg(target_os = "macos")]
    let links = devices::Links {
        projects: preferences.project_links.take(),
        shortcuts: preferences.shortcut_links.take(),
    };

    let mut code_preferences = chat::CodePreferences::from_desktop(
        preferences.project_start_folder.as_deref(),
        preferences.maintenance.as_ref().map(|m| m.auto_pull),
    );
    code_preferences.clone_host_folders = preferences.clone_host_folders;
    let proactive_panels = preferences.proactive_panels();
    let open_pull_links = preferences.open_pull_links_in_app();
    let project_auto_pull: Vec<_> = preferences.project_auto_pull().collect();
    let background = preferences.background_rules();
    let preferences = std::sync::Arc::new(preferences);
    let mut services = chat::DesktopServices::new(
        store,
        dictation::service(runtime.clone(), preferences.clone()),
    )
    .with_appearance(&appearance)
    .with_diff_preferences(preferences.diff_preferences.as_ref())
    .with_saved_fonts(preferences.fonts.as_ref())
    .with_voice_devices(dictation::Devices {
        runtime: runtime.clone(),
        preferences,
    })
    .with_custom_themes(custom_themes)
    .with_thread_notifications(thread_notifications.as_ref())
    .with_about(about::service(runtime.clone()));
    #[cfg(target_os = "macos")]
    {
        let suggestions = runtime.clone();
        services = services
            .with_plugins(plugins::Host(runtime.clone()))
            .with_maintenance(maintenance::Host(runtime.clone()))
            .with_devices(devices::Host::new(runtime.clone(), links))
            .with_prompt_suggestions(move |request, project| {
                suggestions
                    .block_on(bruhs_core::prompt_suggestion::suggest_in_project(
                        request, project,
                    ))
                    .ok()
            });
        services = recording::Host::install(services, runtime.clone())
            .with_environments(environments::Host(runtime.clone()))
            .with_backup(backup::Host(runtime.clone()))
            .with_vault(vault::Host {
                runtime: runtime.clone(),
                app: app.clone(),
            })
            .with_accounts(vault::accounts::Host {
                runtime: runtime.clone(),
                connections: app.secrets().connections().clone(),
            });
    }
    if let Some(voice) = voice {
        services = services.with_voice(voice);
    }
    let board_profile =
        paths::desktop_state_file().and_then(|path| path.parent().map(Path::to_path_buf));
    #[cfg(target_os = "macos")]
    let has_boards = board_profile.is_some();
    if let Some(profile) = board_profile {
        services = services.with_boards(boards::Storage(profile.join("whiteboards")));
    }
    if let Some(file) = keymap {
        services = services.with_keymap_file(file);
    }
    services = services.with_titles(titles::Host {
        runtime: runtime.clone(),
        workspace: history.clone(),
    });
    services = services.with_workspace_trust(trust::Host);
    services = services.with_export(export::Host {
        runtime: runtime.clone(),
    });
    services = services.with_people(people::Host(runtime.clone()));
    #[cfg(target_os = "macos")]
    {
        services = services.with_speakers(speakers::Host(runtime.clone()));
        services = services.with_meeting_actions(meetings::Host(runtime.clone()));
    }
    services = services.with_automations(automations::Host(runtime.clone()));
    services = services.with_task_threads(task_threads::Host {
        runtime: runtime.clone(),
    });
    services = services.with_setup(account::Setup(runtime.clone()));
    services = services.with_media(media::Host(runtime.clone()));
    #[cfg(target_os = "macos")]
    {
        services = services.with_widgets(widgets::Host(runtime.clone()));
    }
    services = services.with_claude_api_key(bruhs_core::claude_uses_api_key());
    services = services.with_quota(quota::Host {
        runtime: runtime.clone(),
        state: paths::desktop_state_file(),
    });
    services = services.with_worktrees(worktrees::Host {
        runtime: runtime.clone(),
        state: paths::desktop_state_file(),
    });
    services = services
        .with_git(composer::Host {
            runtime: runtime.clone(),
        })
        .with_composer_hints(composer::Host {
            runtime: runtime.clone(),
        });
    if let Some(path) = history {
        if let Some(dir) = paths::knowledge_attachments_dir() {
            services = services.with_knowledge_storage(knowledge::Storage(dir));
        }
        services = services
            .with_scratch(worktrees::Scratch(runtime.clone()))
            .with_desktop_workspace(path.clone())
            .with_thread_imports(thread_import::Reader::local())
            .with_move_in(
                move_in::Host::new(runtime.clone()),
                root.is_none() && matches!(path.try_exists(), Ok(false)),
            )
            .with_live_store(path);
    }
    #[cfg(target_os = "macos")]
    let linked_usage = runtime.clone();
    #[cfg(target_os = "macos")]
    let services = services
        .with_receivers(receivers::Host(runtime.clone()))
        .with_usage_limits(limits::Host(runtime.clone()))
        .with_linked_usage(move |request| {
            linked_usage.block_on(bruhs_core::agent_extensions::dashboard::linked(
                &request,
                async {
                    server_client::ServerClient::workbench_client()
                        .remote_hosts(None)
                        .await
                        .ok()
                },
            ))
        });
    chat::desktop_with_files(
        Some(&data_dir),
        root,
        model.as_str().into(),
        move |path| Ok(metadata.block_on(bruhs_core::agent::writer_catalog_for_project(path))),
        Some(account),
        services
            .with_phone_host(phone::factory(runtime.clone()))
            .with_shortcuts(shortcuts)
            .with_diagnostics({
                use bruhs_desktop::resources::{Metric, Pid, Sampler};
                let mut sampler = Sampler::default();
                move || {
                    let sample = sampler.sample(Pid::from_u32(std::process::id()));
                    let values = |usage| {
                        [Metric::Cpu, Metric::Memory, Metric::Read, Metric::Write]
                            .map(|m| m.number(usage))
                    };
                    chat::Resources {
                        at: sample.at,
                        rates_ready: sample.rates_ready,
                        total: values(sample.total),
                        processes: sample
                            .rows
                            .into_iter()
                            .map(|r| chat::Process {
                                pid: r.pid.as_u32(),
                                depth: r.depth,
                                name: r.name,
                                values: values(r.usage),
                            })
                            .collect(),
                    }
                }
            })
            .with_inbox(inbox::service(
                runtime.clone(),
                app.secrets().connections().clone(),
            ))
            .with_terminal(shells)
            .with_runtimes(providers::Host(runtime.clone()))
            .with_runtime_models(runtime_models::Host(runtime.clone()))
            .with_workbench(workbench::Host(runtime.clone()))
            .with_code(code::Host::new(runtime.clone(), background))
            .with_code_preferences(code_preferences)
            .with_project_auto_pull(project_auto_pull)
            .with_proactive_panels(proactive_panels)
            .with_pull_links_in_app(open_pull_links)
            .with_panel(panel::Tools(runtime.clone(), app.clone()))
            .with_usage_history(move |request| {
                usage.block_on(bruhs_core::agent_extensions::dashboard::local(&request))
            })
            .with_resource_sampler(move |id, folder| {
                let thread = ThreadId::try_from(id).ok();
                bruhs_desktop::resources::thread_usage(&resources, thread.as_ref(), folder)
            }),
        move |mut request: Request| {
            tasks.retain(|_, task| !task.is_finished());
            let id = request.thread_id.clone();
            let previous = tasks.remove(&id);
            let retry_prompt = request.retry_prompt.take();
            #[cfg(target_os = "macos")]
            let board_only = has_boards && request.shared_boards_only();
            let turn = agent_turn(request);
            #[cfg(target_os = "macos")]
            let turn = if board_only {
                turn.map(AgentTurn::whiteboards_without_threads)
            } else {
                turn
            };
            let (tx, rx) = mpsc::unbounded_channel();
            let run = restart::Run::new(0);
            let thread = turn.as_ref().ok().map(|turn| turn.thread_id.clone());
            let task = runtime.spawn(stream_agent_response(
                app.clone(),
                previous,
                turn,
                retry_prompt,
                None,
                run.clone(),
                tx,
            ));
            let abort = task.abort_handle();
            tasks.insert(id, task);
            Box::new(ProviderTurn {
                thread,
                app: app.clone(),
                runtime: runtime.clone(),
                run,
                abort,
                rx,
                pending: None,
            })
        },
    )
}

fn agent_turn(request: Request) -> Result<AgentTurn, bruhs_models::ids::IdError> {
    let provider = AgentProvider::for_model(&request.model);
    ThreadId::try_from(request.thread_id).map(|thread| {
        let mut turn = AgentTurn::new(
            thread,
            request.prompt,
            request.project_path.as_deref().expect("project launcher"),
            request.model.as_str(),
            provider,
            request.permission_mode,
        )
        .interactive_questions(true)
        .thread_access(request.thread_access)
        .lean(!request.project_scoped)
        .effort(request.effort.as_deref())
        .autocompact(request.autocompact.as_deref())
        .instructions(request.instructions)
        .resume(request.session);
        turn.model_options = request.model_options;
        turn.kiro_selection = request.kiro_selection;
        if request.fresh_session {
            turn.fresh()
        } else {
            turn
        }
    })
}

fn launch_options<'a>(
    args: &'a [std::ffi::OsString],
    saved: Option<&str>,
) -> Result<(Option<&'a Path>, ModelId), &'static str> {
    const USAGE: &str =
        "Usage: bruhs-desktop [--general | --project <directory>] [--model <runtime/model>]";
    let (args, model) = match args {
        [args @ .., flag, value] if flag == "--model" => {
            let model = value.to_str().ok_or(USAGE)?.parse().map_err(|_| USAGE)?;
            (args, model)
        }
        _ => (
            args,
            saved
                .and_then(|s| s.parse::<ModelId>().ok())
                .unwrap_or_else(ModelId::default_agent_model),
        ),
    };
    let root = match args {
        [] => None,
        [mode] if mode == "--general" => None,
        [mode, path] if mode == "--project" && !path.is_empty() => Some(Path::new(path)),
        _ => return Err(USAGE),
    };
    Ok((root, model))
}

#[test]
fn peel_launch_uses_saved_model_without_a_folder_and_honors_explicit_choices() {
    let (path, model) = launch_options(&[], Some("codex/fixture")).unwrap();
    assert_eq!(path, None);
    assert_eq!(model.as_str(), "codex/fixture");
    let args = ["--project", "/project", "--model", "claude/test"].map(Into::into);
    let (path, model) = launch_options(&args, Some("codex/fixture")).unwrap();
    assert_eq!(path, Some(Path::new("/project")));
    assert_eq!(model.as_str(), "claude/test");
    assert_eq!(
        launch_options(&[], None).unwrap().1.as_str(),
        bruhs_models::agent::DEFAULT_AGENT_MODEL
    );
    assert!(launch_options(&["--model".into()], None).is_err());
    assert!(launch_options(&["--project".into(), "".into()], None).is_err());
    for model in ["grok/default", "opencode/xai/foo", "cursor/default"] {
        let args = ["--model", model].map(Into::into);
        assert_eq!(launch_options(&args, None).unwrap().1.as_str(), model);
        assert_eq!(launch_options(&[], Some(model)).unwrap().1.as_str(), model);
    }
}

#[test]
fn peel_turns_run_on_the_runtime_that_owns_each_request_model() {
    let request = |model: &str, session: Option<&str>, fresh_session| Request {
        model: model.into(),
        model_options: Default::default(),
        project_path: Some("/project".into()),
        project_scoped: true,
        fresh_session,
        thread_id: bruhs_models::Uuid::new_v4().to_string(),
        prompt: "hello".into(),
        session: session.map(Into::into),
        retry_prompt: None,
        thread_access: Default::default(),
        permission_mode: bruhs_models::agent::PermissionMode::Plan,
        effort: None,
        instructions: None,
        autocompact: None,
        kiro_selection: Default::default(),
    };
    for (model, provider) in [
        ("codex/fixture", AgentProvider::Codex),
        ("claude/test", AgentProvider::Claude),
        ("cursor/default", AgentProvider::Cursor),
        ("grok/default", AgentProvider::Grok),
        ("opencode/xai/foo", AgentProvider::OpenCode),
        ("antigravity/default", AgentProvider::Antigravity),
    ] {
        let turn = agent_turn(request(model, Some("owned"), false)).unwrap();
        assert_eq!(turn.provider, provider, "{model}");
        assert_eq!(turn.model, model);
        assert_eq!(turn.session_id.as_deref(), Some("owned"));
        assert!(!turn.fresh_session);
        let fresh = agent_turn(request(model, None, true)).unwrap();
        assert!(fresh.fresh_session && fresh.session_id.is_none());
    }
    let mut bad = request("cursor/default", None, false);
    bad.thread_id = String::new();
    assert!(agent_turn(bad).is_err());
}

#[test]
fn peel_turns_carry_role_instructions_effort_kiro_choices_and_claude_autocompact() {
    let turn = agent_turn(Request {
        model: "claude/test".into(),
        project_path: Some("/project".into()),
        thread_id: bruhs_models::Uuid::new_v4().to_string(),
        prompt: "hello".into(),
        effort: Some("high".into()),
        instructions: Some("  Write plainly.  ".into()),
        autocompact: Some("150000".into()),
        kiro_selection: bruhs_models::agent_extensions::KiroSelection {
            agent: Some("planner".into()),
            effort: Some("max".into()),
        },
        ..Request::default()
    })
    .unwrap();
    assert_eq!(turn.kiro_selection.agent.as_deref(), Some("planner"));
    assert_eq!(turn.kiro_selection.effort.as_deref(), Some("max"));
    assert_eq!(turn.effort.as_deref(), Some("high"));
    assert_eq!(turn.instructions.as_deref(), Some("Write plainly."));
    assert_eq!(turn.autocompact.as_deref(), Some("150000"));
    let plain = agent_turn(Request {
        model: "codex/fixture".into(),
        project_path: Some("/project".into()),
        thread_id: bruhs_models::Uuid::new_v4().to_string(),
        ..Request::default()
    })
    .unwrap();
    assert_eq!(
        (plain.effort, plain.instructions, plain.autocompact),
        (None, None, None)
    );
    assert!(plain.kiro_selection.is_empty());
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(code) = launcher::cli() {
        std::process::exit(code);
    }
    if launcher::run_helper() {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if bruhs_core::updates::release::current_app_bundle().is_some() {
        shell_path::adopt_login_path();
    }
    let log = logging::init();
    #[cfg(unix)]
    let _instance = instance_lock::apply_restore_at_start();
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let saved = bruhs_desktop::capture_preferences::Preferences::load();
    let (root, model) = launch_options(&args, saved.current_model.as_deref())?;
    if let (Some(dir), Some(policy)) = (
        log.as_deref().and_then(Path::parent),
        saved.maintenance.as_ref(),
    ) {
        if let Err(error) =
            logging::prune_rotated_log(dir, policy.retention_days, std::time::SystemTime::now())
        {
            tracing::warn!("Could not clean up rotated logs: {error}");
        }
    }
    let runtime = Builder::new_multi_thread()
        .enable_all()
        .thread_name("bruhs-peel-agent")
        .build()?;
    let app = Arc::new(AppState::builder().thread_waits(true).build());
    let window = desktop_with_preferences(
        runtime.handle().clone(),
        app,
        root,
        model,
        file_store,
        saved,
        paths::desktop_state_file(),
    )?;
    peel::run("bruhs.ai", 1280, 900, window)?;
    Ok(())
}

#[cfg(target_os = "macos")]
mod usage_pricing;
