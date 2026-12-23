use super::voice::{Destination, VoiceDevices, VoiceSettings};
use super::{Action, FileStore, Sidebar};
use peel::{
    button, column, document, label, row, ButtonBinding, Context, Dialog, Rect, Shortcut,
    ShortcutPress, TextBuffer,
};
use std::{cell::RefCell, future::poll_fn, ops::Range, rc::Rc, sync::Arc, task};

#[derive(Clone)]
pub enum Speech {
    Recording,
    Preview(String),
    Transcribing,
    Cleaning,
    Text(String),
    Warning { text: String, message: String },
    Failed(String),
    Denied(String),
}

/// Dropping the handle cancels pending permission, capture and transcription.
/// A stop request finishes the recording and asks for its transcript.
pub trait Recording {
    fn stop(&mut self);
    fn skip_cleanup(&mut self) {}
    fn poll(&mut self, cx: &mut task::Context<'_>) -> task::Poll<Speech>;
}

pub struct DictationInput<'a> {
    pub project: Option<&'a str>,
    pub model: &'a str,
    pub draft: &'a str,
    pub selection: Range<usize>,
    pub voice: &'a VoiceSettings,
}

type Start = dyn Fn(DictationInput<'_>) -> Box<dyn Recording>;

pub struct Dictation {
    start: Box<Start>,
    settings: Option<Box<dyn Fn()>>,
    dialog: Option<Prompt>,
}

impl Dictation {
    pub fn local(start: impl Fn(Option<String>) -> Box<dyn Recording> + 'static) -> Self {
        Self::new(move |input| start(input.project.map(str::to_owned)))
    }

    /// Settings → Voice chooses the destination, the shortcut behavior and
    /// everything the recording reads from [`DictationInput::voice`].
    pub fn new(start: impl Fn(DictationInput<'_>) -> Box<dyn Recording> + 'static) -> Self {
        Self {
            start: Box::new(start),
            settings: None,
            dialog: None,
        }
    }

    #[must_use]
    pub fn with_settings(mut self, open: impl Fn() + 'static) -> Self {
        self.settings = Some(Box::new(open));
        self
    }

    pub(crate) fn visible(&self) -> bool {
        self.dialog.is_some()
    }

    pub(crate) fn press(
        &self,
        chord: Shortcut,
        read: &dyn Fn(peel::Key) -> Option<Range<usize>>,
        voice: &VoiceSettings,
    ) -> Option<ShortcutPress<Action>> {
        if voice.destination == Destination::Off {
            return None;
        }
        if let Some(prompt) = &self.dialog {
            if prompt.shortcut != Some(chord) {
                return None;
            }
            return Some(ShortcutPress::Hold {
                action: Action::Dictate(Command::Finish(prompt.binding.clone())),
                release: Box::new(|_| None),
            });
        }
        let range = read("draft")?;
        let binding = ButtonBinding::default();
        let mode = voice.shortcut_mode;
        Some(ShortcutPress::Hold {
            action: Action::Dictate(Command::Start(Some(range), Some((chord, binding.clone())))),
            release: Box::new(move |duration| {
                mode.stops_on_release(duration)
                    .then_some(Action::Dictate(Command::Finish(binding)))
            }),
        })
    }
}

pub struct DesktopServices {
    pub(super) boards: Option<std::sync::Arc<dyn super::BoardStorage>>,
    pub(super) about: Option<super::About>,
    pub(super) appearance: crate::appearance::Desktop,
    pub(super) themes: crate::appearance::choices::Choices,
    pub(super) phone: Option<crate::phone::Factory>,
    pub(super) desktop_history: Option<std::path::PathBuf>,
    pub(super) live_store: Option<std::path::PathBuf>,
    pub(super) edit_library: bool,
    pub(super) meeting_host: Option<Arc<dyn crate::meeting_actions::Host>>,
    pub(super) speaker_host: Option<Arc<dyn crate::SpeakerHost>>,
    pub(super) people_host: Option<std::sync::Arc<dyn crate::PeopleHost>>,
    pub(super) knowledge_storage: Option<std::sync::Arc<dyn crate::KnowledgeStorage>>,
    pub(crate) automations: Option<Arc<dyn crate::AutomationHost>>,
    pub(super) inbox: Option<super::InboxService>,
    pub(super) imports: Option<std::sync::Arc<dyn super::thread_import::Host>>,
    pub(crate) move_in: Option<(Arc<dyn crate::MoveInHost>, bool)>,
    pub(crate) diagnostics: Option<crate::dock::settings::diagnostics::Read>,
    pub(crate) linked_usage: Option<crate::dock::Load>,
    pub(crate) limits: Option<std::sync::Arc<dyn super::LimitHost>>,
    pub(super) usage: Option<crate::dock::Load>,
    pub(super) manual_panels: bool,
    pub(super) diff_preferences: Option<serde_json::Value>,
    pub(super) external_pulls: bool,
    pub(super) panel: Option<std::sync::Arc<dyn crate::panel::Backend>>,
    pub(super) terminal: Option<crate::terminal::Launch>,
    pub(super) sampler: Option<super::ResourceSampler>,
    pub(super) files: FileStore,
    pub(super) dictation: Option<Dictation>,
    pub(super) shortcuts: Option<Vec<bruhs_models::logic::keybindings::Keybinding>>,
    pub(super) keymap: Option<std::sync::Arc<dyn super::KeymapFile>>,
    pub(super) thread_notifications: Option<crate::alerts::Preferences>,
    pub(super) voice: Option<VoiceSettings>,
    pub(super) voice_devices: Option<Arc<dyn VoiceDevices>>,
    pub(crate) owner: crate::dock::settings::OwnerServices,
    pub(crate) meeting_recorder: Option<Arc<dyn crate::MeetingRecorder>>,
    pub(crate) plugins: Option<Arc<dyn super::plugins::Host>>,
    pub(crate) devices: Option<Arc<dyn super::devices::Host>>,
    pub(super) predictions: Option<Box<super::prediction::Engine>>,
    pub(crate) maintenance: Option<Arc<dyn super::MaintenanceHost>>,
    pub(crate) meeting_audio: Option<crate::dock::settings::meetings::Audio>,
    pub(crate) runtimes: Option<std::sync::Arc<dyn super::RuntimeHost>>,
    pub(crate) runtime_models: Option<std::sync::Arc<dyn super::RuntimeModelHost>>,
    pub(crate) workbench: Option<std::sync::Arc<dyn super::WorkbenchHost>>,
    pub(crate) code: Option<std::sync::Arc<dyn super::CodeHost>>,
    pub(crate) code_preferences: Option<super::CodePreferences>,
    pub(crate) project_auto_pull: Option<std::collections::HashMap<String, bool>>,
    pub(crate) titles: Option<std::sync::Arc<dyn crate::titles::TitleHost>>,
    pub(crate) workspace_trust: Option<std::sync::Arc<dyn crate::trust::WorkspaceTrustHost>>,
    pub(crate) quota: Option<std::sync::Arc<dyn super::QuotaHost>>,
    pub(crate) worktrees: Option<std::sync::Arc<dyn super::WorktreeHost>>,
    pub(crate) scratch: Option<std::sync::Arc<dyn super::ScratchHost>>,
    pub(crate) git: Option<std::sync::Arc<dyn super::GitHost>>,
    pub(crate) hints: Option<std::sync::Arc<dyn super::ComposerHints>>,
    pub(crate) task_threads: Option<std::sync::Arc<dyn super::TaskThreadHost>>,
    pub(crate) setup: Option<std::sync::Arc<dyn super::SetupHost>>,
    pub(crate) claude_api_key: bool,
    pub(crate) media: Option<std::sync::Arc<dyn crate::MediaHost>>,
    pub(crate) widgets: Option<std::sync::Arc<dyn crate::WidgetHost>>,
    pub(crate) export: Option<std::sync::Arc<dyn super::ExportHost>>,
}

impl DesktopServices {
    /// Attach the project board catalog to a desktop with an interactive drawing surface.
    #[must_use]
    pub fn with_boards(mut self, storage: impl super::BoardStorage + 'static) -> Self {
        self.boards = Some(std::sync::Arc::new(storage));
        self
    }

    /// Enable About and load the installed license catalog only on request.
    #[must_use]
    pub fn with_about(mut self, about: super::About) -> Self {
        self.about = Some(about);
        self
    }

    #[must_use]
    pub fn with_appearance(mut self, saved: &serde_json::Value) -> Self {
        self.themes.saved = Some(saved.clone());
        self.appearance = crate::appearance::Desktop::from_saved(saved);
        self
    }

    /// Choose initial line wrapping for reply snippets and review diffs.
    #[must_use]
    pub fn with_saved_fonts(mut self, saved: Option<&serde_json::Value>) -> Self {
        self.themes.fonts = saved.cloned();
        self.appearance = self.appearance.with_fonts(saved);
        self
    }

    /// Apply the selected theme for the current appearance without importing workspace data.
    #[must_use]
    pub fn with_custom_themes(mut self, library: Option<serde_json::Value>) -> Self {
        self.themes.library = library.clone();
        self.appearance = self.appearance.with_custom_themes(library);
        self
    }

    /// Attach an opt-in host to this workspace's private checkpoint.
    #[must_use]
    pub fn with_phone_host(
        mut self,
        build: impl FnOnce(std::path::PathBuf) -> Box<dyn crate::phone::Host> + 'static,
    ) -> Self {
        self.phone = Some(Box::new(build));
        self
    }

    pub fn new(files: FileStore, dictation: Dictation) -> Self {
        Self {
            files,
            dictation: Some(dictation),
            appearance: Default::default(),
            themes: Default::default(),
            shortcuts: None,
            keymap: None,
            thread_notifications: None,
            usage: None,
            limits: None,
            linked_usage: None,
            boards: None,
            about: None,
            diagnostics: None,
            phone: None,
            desktop_history: None,
            live_store: None,
            edit_library: false,
            meeting_host: None,
            speaker_host: None,
            people_host: None,
            knowledge_storage: None,
            inbox: None,
            imports: None,
            move_in: None,
            automations: None,
            sampler: None,
            terminal: None,
            manual_panels: false,
            diff_preferences: None,
            external_pulls: false,
            panel: None,
            voice: None,
            voice_devices: None,
            owner: Default::default(),
            meeting_recorder: None,
            plugins: None,
            devices: None,
            predictions: None,
            maintenance: None,
            meeting_audio: None,
            runtimes: None,
            runtime_models: None,
            workbench: None,
            code: None,
            code_preferences: None,
            project_auto_pull: None,
            titles: None,
            workspace_trust: None,
            quota: None,
            worktrees: None,
            scratch: None,
            git: None,
            hints: None,
            task_threads: None,
            setup: None,
            claude_api_key: false,
            media: None,
            widgets: None,
            export: None,
        }
    }

    /// Browse a read-only library and import transcript text once into an empty general chat workspace.
    #[must_use]
    pub fn with_desktop_history(mut self, path: std::path::PathBuf) -> Self {
        self.desktop_history = Some(path);
        self.edit_library = false;
        self
    }

    /// Enable explicit Knowledge saves to the same desktop workspace used for history.
    #[must_use]
    pub fn with_desktop_workspace(mut self, path: std::path::PathBuf) -> Self {
        self.desktop_history = Some(path);
        self.edit_library = true;
        self
    }

    /// Use the desktop workspace at `path` as the window's live store: its
    /// threads and settings are read and saved there, in GPUI's keys, when a
    /// private data directory is also supplied.
    #[must_use]
    pub fn with_live_store(mut self, path: std::path::PathBuf) -> Self {
        self.live_store = Some(path);
        self
    }

    #[must_use]
    pub fn with_meeting_actions(
        mut self,
        host: impl crate::meeting_actions::Host + 'static,
    ) -> Self {
        self.meeting_host = Some(Arc::new(host));
        self
    }

    /// Allow reviewed speaker changes in synchronized meeting transcripts.
    #[must_use]
    pub fn with_speakers(mut self, host: impl crate::SpeakerHost + 'static) -> Self {
        self.speaker_host = Some(Arc::new(host));
        self
    }

    /// Enable owner-authorized changes to synchronized People profiles.
    #[must_use]
    pub fn with_people(mut self, host: impl crate::PeopleHost + 'static) -> Self {
        self.people_host = Some(std::sync::Arc::new(host));
        self
    }

    #[must_use]
    pub fn with_knowledge_storage(
        mut self,
        storage: impl crate::KnowledgeStorage + 'static,
    ) -> Self {
        self.knowledge_storage = Some(std::sync::Arc::new(storage));
        self
    }

    #[must_use]
    pub fn with_inbox(mut self, service: super::InboxService) -> Self {
        self.inbox = Some(service);
        self
    }

    /// Read local usage on demand on a worker.
    #[must_use]
    pub fn with_usage_history(
        mut self,
        load: impl Fn(
                bruhs_models::agent_extensions::UsageDashboardRequest,
            ) -> Result<bruhs_models::agent_extensions::UsageDashboardReport, String>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        self.usage = Some(std::sync::Arc::new(load));
        self
    }

    /// Restore review display options before applying the local fold state.
    #[must_use]
    pub fn with_diff_preferences(mut self, saved: Option<&serde_json::Value>) -> Self {
        self.diff_preferences = saved.cloned();
        self
    }

    /// Allow a branch review or a large completed edit to open the right panel.
    #[must_use]
    pub fn with_proactive_panels(mut self, enabled: bool) -> Self {
        self.manual_panels = !enabled;
        self
    }

    /// Use the native review panel for bare GitHub pull links unless the user opted out.
    #[must_use]
    pub fn with_pull_links_in_app(mut self, enabled: bool) -> Self {
        self.external_pulls = !enabled;
        self
    }

    /// Install the desktop project reader and background task registry.
    #[must_use]
    pub fn with_panel(mut self, backend: impl crate::panel::Backend) -> Self {
        self.panel = Some(std::sync::Arc::new(backend));
        self
    }

    /// Provide a local desktop shell. No process starts until the user opens it.
    #[must_use]
    pub fn with_terminal(
        mut self,
        launch: impl Fn(crate::terminal::Location) -> Box<dyn crate::terminal::Shell> + 'static,
    ) -> Self {
        self.terminal = Some(Box::new(launch));
        self
    }

    /// Measure a thread on a worker only when requested. A general chat
    /// has no project to measure even though its CLI has a working directory.
    #[must_use]
    pub fn with_resource_sampler(
        mut self,
        sample: impl Fn(&str, Option<&str>) -> String + Send + Sync + 'static,
    ) -> Self {
        self.sampler = Some(std::sync::Arc::new(sample));
        self
    }

    /// Back Settings → Keyboard shortcuts with the desktop's keybindings file.
    #[must_use]
    pub fn with_keymap_file(mut self, file: impl super::KeymapFile + 'static) -> Self {
        self.keymap = Some(std::sync::Arc::new(file));
        self
    }

    /// Start with the desktop workspace's `thread_notifications` until this
    /// client saves its own.
    #[must_use]
    pub fn with_thread_notifications(mut self, saved: Option<&serde_json::Value>) -> Self {
        self.thread_notifications = saved.map(crate::alerts::Preferences::from_saved);
        self
    }

    /// Voice settings to use until the user changes one in Peel, such as the
    /// desktop profile's `dictation_prefs`.
    #[must_use]
    pub fn with_voice(mut self, settings: VoiceSettings) -> Self {
        self.voice = Some(settings);
        self
    }

    /// Back Settings → Voice with the desktop's microphones and transcription.
    #[must_use]
    pub fn with_voice_devices(mut self, devices: impl VoiceDevices + 'static) -> Self {
        self.voice_devices = Some(Arc::new(devices));
        self
    }

    #[must_use]
    pub fn with_shortcuts(
        mut self,
        rules: Vec<bruhs_models::logic::keybindings::Keybinding>,
    ) -> Self {
        self.shortcuts = Some(rules);
        self
    }
}

impl From<FileStore> for DesktopServices {
    fn from(files: FileStore) -> Self {
        Self {
            files,
            dictation: None,
            appearance: Default::default(),
            themes: Default::default(),
            shortcuts: None,
            keymap: None,
            thread_notifications: None,
            usage: None,
            limits: None,
            linked_usage: None,
            boards: None,
            about: None,
            diagnostics: None,
            phone: None,
            desktop_history: None,
            live_store: None,
            edit_library: false,
            meeting_host: None,
            speaker_host: None,
            people_host: None,
            knowledge_storage: None,
            inbox: None,
            imports: None,
            move_in: None,
            automations: None,
            sampler: None,
            terminal: None,
            manual_panels: false,
            diff_preferences: None,
            external_pulls: false,
            panel: None,
            voice: None,
            voice_devices: None,
            owner: Default::default(),
            meeting_recorder: None,
            plugins: None,
            devices: None,
            predictions: None,
            maintenance: None,
            meeting_audio: None,
            runtimes: None,
            runtime_models: None,
            workbench: None,
            code: None,
            code_preferences: None,
            project_auto_pull: None,
            titles: None,
            workspace_trust: None,
            quota: None,
            worktrees: None,
            scratch: None,
            git: None,
            hints: None,
            task_threads: None,
            setup: None,
            claude_api_key: false,
            media: None,
            widgets: None,
            export: None,
        }
    }
}

type Handle = Rc<RefCell<Box<dyn Recording>>>;
struct Prompt {
    thread: u64,
    original: String,
    selection: Range<usize>,
    handle: Option<Handle>,
    phase: Phase,
    preview: Option<TextBuffer>,
    binding: ButtonBinding,
    shortcut: Option<Shortcut>,
}

enum Phase {
    Starting,
    Recording,
    Transcribing,
    Cleaning,
    Warning(String),
    Error(String),
    Denied(String),
}

#[derive(Clone)]
pub(crate) enum Command {
    Start(Option<Range<usize>>, Option<(Shortcut, ButtonBinding)>),
    Finish(ButtonBinding),
    Cancel,
    Stop,
    SkipCleanup,
    Settings,
    Update(Speech),
}

const LISTEN: &str = "dictation";
fn listen(handle: Handle, cx: &mut Context<Action>) {
    cx.local(LISTEN, async move {
        let event = poll_fn(|cx| handle.borrow_mut().poll(cx)).await;
        Action::Dictate(Command::Update(event))
    });
}

impl Prompt {
    fn advance(&mut self, event: Speech, cx: &mut Context<Action>) {
        match event {
            Speech::Recording if matches!(self.phase, Phase::Starting) => {
                self.phase = Phase::Recording
            }
            Speech::Preview(text) if matches!(self.phase, Phase::Recording) => {
                let preview = self.preview.get_or_insert_with(TextBuffer::default);
                let previous = preview.snapshot().text();
                if let Some(suffix) = text.strip_prefix(&previous) {
                    preview.push(suffix);
                } else {
                    *preview = TextBuffer::default();
                    preview.push(&text);
                }
            }
            Speech::Transcribing => {
                self.phase = Phase::Transcribing;
                cx.focus("dictation-dismiss");
            }
            Speech::Cleaning => self.phase = Phase::Cleaning,
            _ => {}
        }
    }
}

impl Sidebar {
    pub(crate) fn dictation(&self) -> Option<&Dictation> {
        self.live.as_ref()?.dictation.as_ref()
    }

    pub(crate) fn dictation_button(&self) -> Option<(&'static str, &'static str, bool)> {
        self.dictation()?;
        let destination = self.dock.voice.settings.destination;
        Some((
            destination.action(),
            destination.compact(),
            destination != Destination::Off,
        ))
    }

    pub(crate) fn press_dictation(
        &self,
        chord: Shortcut,
        read: &dyn Fn(peel::Key) -> Option<Range<usize>>,
    ) -> Option<ShortcutPress<Action>> {
        self.dictation()?
            .press(chord, read, &self.dock.voice.settings)
    }

    pub(crate) fn dictate(&mut self, command: Command, cx: &mut Context<Action>) {
        let Some(service) = self.live.as_mut().and_then(|l| l.dictation.as_mut()) else {
            return;
        };
        let current = &self.threads[&self.current];
        if let Command::Start(range, press) = command {
            if self.dock.voice.settings.destination == Destination::Off || service.visible() {
                return;
            }
            let original = current.draft.clone();
            let selection = range.unwrap_or(original.len()..original.len());
            if original.get(selection.clone()).is_none() {
                return;
            }
            let project = current.reply.project_path();
            let recording = (service.start)(DictationInput {
                project: current
                    .project
                    .and((!project.is_empty()).then_some(project)),
                model: &current.model.id,
                draft: &original,
                selection: selection.clone(),
                voice: &self.dock.voice.settings,
            });
            let handle = Rc::new(RefCell::new(recording));
            listen(handle.clone(), cx);
            let (shortcut, binding) = press.unzip();
            service.dialog = Some(Prompt {
                thread: current.key,
                original,
                selection,
                handle: Some(handle),
                phase: Phase::Starting,
                preview: None,
                binding: binding.unwrap_or_default(),
                shortcut,
            });
            cx.focus("dictation-dismiss");
            return;
        }
        let Some(prompt) = service.dialog.as_mut() else {
            return;
        };
        if current.key != prompt.thread {
            cx.cancel(LISTEN);
            service.dialog = None;
            return;
        }
        let command = match command {
            Command::Finish(id) if id == prompt.binding => match prompt.phase {
                Phase::Starting => Command::Cancel,
                Phase::Recording => Command::Stop,
                _ => return,
            },
            Command::Finish(_) => return,
            other => other,
        };
        match command {
            Command::Start(..) | Command::Finish(_) => unreachable!(),
            Command::Cancel => {
                cx.cancel(LISTEN);
                service.dialog = None;
                cx.focus("draft");
            }
            Command::Stop if matches!(prompt.phase, Phase::Recording) => {
                if let Some(handle) = &prompt.handle {
                    handle.borrow_mut().stop();
                    prompt.phase = Phase::Transcribing;
                    cx.focus("dictation-dismiss");
                }
            }
            Command::SkipCleanup if matches!(prompt.phase, Phase::Cleaning) => {
                if let Some(handle) = &prompt.handle {
                    handle.borrow_mut().skip_cleanup();
                    prompt.phase = Phase::Transcribing;
                    cx.focus("dictation-dismiss");
                }
            }
            Command::Settings if matches!(prompt.phase, Phase::Denied(_)) => {
                if let Some(open) = &service.settings {
                    open();
                }
            }
            Command::Stop | Command::SkipCleanup | Command::Settings => {}
            Command::Update(event) => {
                let Some(handle) = prompt.handle.take() else {
                    return;
                };
                let warning = match &event {
                    Speech::Warning { message, .. } => Some(message.clone()),
                    _ => None,
                };
                match event {
                    Speech::Recording
                    | Speech::Preview(_)
                    | Speech::Transcribing
                    | Speech::Cleaning => {
                        prompt.advance(event, cx);
                        listen(handle.clone(), cx);
                        prompt.handle = Some(handle);
                    }
                    Speech::Failed(message) => prompt.phase = Phase::Error(message),
                    Speech::Denied(message) => prompt.phase = Phase::Denied(message),
                    Speech::Text(text) | Speech::Warning { text, .. } => {
                        match bruhs_models::local_tools::insert_dictation(
                            &current.draft,
                            &prompt.original,
                            prompt.selection.clone(),
                            &text,
                        ) {
                            Ok(draft) => {
                                if draft != current.draft {
                                    cx.emit(Action::Draft(draft));
                                }
                                if let Some(message) = warning {
                                    prompt.phase = Phase::Warning(message);
                                    cx.focus("dictation-dismiss");
                                } else {
                                    service.dialog = None;
                                    cx.focus("draft");
                                }
                            }
                            Err(error) => {
                                prompt.phase = Phase::Error(format!("{error} Transcript: {text}"))
                            }
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn dictation_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let service = self.dictation()?;
        let prompt = service.dialog.as_ref()?;
        let (title, detail) = match &prompt.phase {
            Phase::Starting => (
                "Starting microphone…",
                "Allow microphone access if prompted.",
            ),
            Phase::Recording => ("Recording", ""),
            Phase::Transcribing => ("Transcribing…", ""),
            Phase::Cleaning => ("Cleaning up transcript…", ""),
            Phase::Warning(message) => ("Transcript inserted", message.as_str()),
            Phase::Error(message) => ("Dictation couldn’t finish", message.as_str()),
            Phase::Denied(message) => ("Microphone access", message.as_str()),
        };
        let close = Action::Dictate(Command::Cancel);
        let mut buttons = vec![button(
            "dictation-dismiss",
            if prompt.handle.is_some() {
                "Cancel"
            } else {
                "Done"
            },
            close.clone(),
        )
        .button_binding(&prompt.binding)
        .width(88)];
        match prompt.phase {
            Phase::Recording => buttons.push(
                button(
                    "dictation-stop",
                    "Stop and insert",
                    Action::Dictate(Command::Stop),
                )
                .button_binding(&prompt.binding)
                .width(150),
            ),
            Phase::Cleaning => buttons.push(
                button(
                    "dictation-skip",
                    "Skip cleanup",
                    Action::Dictate(Command::SkipCleanup),
                )
                .button_binding(&prompt.binding)
                .width(150),
            ),
            Phase::Denied(_) if service.settings.is_some() => buttons.push(
                button(
                    "dictation-settings",
                    "Open System Settings",
                    Action::Dictate(Command::Settings),
                )
                .button_binding(&prompt.binding)
                .width(180),
            ),
            _ => {}
        }
        let width = (bounds.width - 16.).clamp(0., 400.);
        let mut body = vec![label("dictation-title", title).height(24)];
        let height =
            if let Some(preview) = prompt.preview.as_ref().filter(|_| prompt.handle.is_some()) {
                body.push(document(
                    "dictation-preview",
                    "Live transcript",
                    preview.snapshot(),
                ));
                200.
            } else {
                body.push(label("dictation-detail", detail));
                if detail.is_empty() {
                    114.
                } else {
                    188.
                }
            };
        body.push(row(buttons).gap(4).height(36));
        let height = (bounds.height - 16.).clamp(0., height);
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            dismiss: close,
            body: column(body)
                .padding(14)
                .gap(6)
                .background(crate::appearance::theme().surface)
                .corner_radius(14),
        })
    }
}
