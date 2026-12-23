use super::*;
use bruhs_models::{
    coordination::task_effort_supported,
    delivery::generation::OptionKind,
    ids::ThreadId,
    workbench_handoff::{WorkItemHandoff, WorkItemHandoffRequest},
    PermissionMode,
};
use bruhs_ui::controls::{overlay, ButtonStyle};
use peel::{Rgb, TextStyle};

#[cfg(test)]
mod tests;

const PREPARE: Key = "task-agent-prepare";
const CHECK: Key = "task-agent-check";
const OPEN: Key = "task-agent-open";
const REVIEW: Key = "task-agent-review";
const STATUS: Key = "task-agent-status";
const RESULT: Key = "task-agent-result";
const BUTTON: u16 = 28;
const GAP: u16 = 8;
const NOTE_SIZE: u16 = 12;
const NOTE_LINE: u16 = 18;
const BODY_SIZE: u16 = 14;
const BODY_LINE: u16 = 21;
const INSET: u16 = 2;
const DISABLED_INK: u8 = 80;
const MONO_ADVANCE: f64 = 0.62;
const NO_RUN: &str = "No saved agent run for this task.";
const SAVE_FIRST: &str = "Save task changes before preparing agent work.";
const PREPARING: &str = "Preparing agent work…";

/// Desktop access to Workbench: a task becomes a reviewable agent handoff
/// and its latest run can be found again. Every method may block, so Peel
/// calls them on a worker.
pub trait WorkbenchHost: Send + Sync {
    /// Save a reviewable copy of a task for Workbench.
    fn prepare(&self, request: &WorkItemHandoffRequest) -> Result<WorkItemHandoff, String>;
    /// The task's latest saved run and its board status, if it has one.
    fn latest_run(&self, item_id: &str) -> Result<Option<(ThreadId, String)>, String>;
    /// Show a prepared handoff or a run in Workbench.
    fn open(&self, id: &ThreadId) -> Result<(), String>;
    /// Local application page for an embedded Workbench. Return a cached URL without doing I/O.
    fn app_url(&self) -> Option<url::Url> {
        None
    }
    /// Whether this host can start a reviewed conversation in Workbench.
    fn can_continue(&self) -> bool {
        false
    }
    /// Start the reviewed task in a trusted project. This runs on a worker.
    fn continue_chat(&self, _task: bruhs_models::coordination::NewTask) -> Result<(), String> {
        Err("This Workbench cannot continue local conversations.".into())
    }
}

impl crate::chat::DesktopServices {
    /// Show the Workbench agent handoff in the task panel.
    #[must_use]
    pub fn with_workbench(mut self, host: impl WorkbenchHost + 'static) -> Self {
        self.workbench = Some(Arc::new(host));
        self
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Review(u64),
    Check(u64),
    Open(u64, ThreadId),
    Prepared {
        pending: Arc<Pending>,
        result: Result<Arc<WorkItemHandoff>, String>,
    },
    Checked(Arc<Lookup>, Result<Option<(ThreadId, String)>, String>),
    Opened(String, Result<(), String>),
}

fn change(value: Change) -> Action {
    edit(Edit::Handoff(value))
}

pub(crate) struct Pending {
    key: u64,
    request: WorkItemHandoffRequest,
    endpoint: Option<url::Url>,
}

pub(crate) struct Lookup {
    key: u64,
    item: String,
    returning: bool,
    endpoint: Option<url::Url>,
}

struct LastRun {
    source: Arc<Lookup>,
    run: Option<ThreadId>,
    label: String,
}

#[derive(Default)]
pub(crate) struct Handoff {
    pub(crate) host: Option<Arc<dyn WorkbenchHost>>,
    pending: Option<Arc<Pending>>,
    checking: Option<Arc<Lookup>>,
    last_run: Option<LastRun>,
    error: Option<(String, String)>,
}

fn wrap_like_desktop(text: &str, size: u16, width: u16) -> Vec<String> {
    let advance = f64::from(size) * MONO_ADVANCE;
    let fits = |chars: usize| {
        let count = u32::try_from(chars + 1).unwrap_or(u32::MAX);
        f64::from(count) * advance <= f64::from(width)
    };
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        let length = word.chars().count();
        if count > 0 && fits(count + 1 + length) {
            line.push(' ');
            line.push_str(word);
            count += 1 + length;
            continue;
        }
        if count > 0 {
            lines.push(std::mem::take(&mut line));
        }
        let mut rest: Vec<char> = word.chars().collect();
        while rest.len() > 1 && !fits(rest.len()) {
            let mut take = 1;
            while take + 1 < rest.len() && fits(take + 1) {
                take += 1;
            }
            lines.push(rest.drain(..take).collect());
        }
        count = rest.len();
        line = rest.into_iter().collect();
    }
    if count > 0 || lines.is_empty() {
        lines.push(line);
    }
    lines
}

fn text(key: Key, value: &str, size: u16, ink: Rgb, width: u16) -> (View<Action>, u16) {
    let prose = appearance::prose();
    let lines = wrap_like_desktop(value, size, width);
    let line = if size == NOTE_SIZE {
        NOTE_LINE
    } else {
        BODY_LINE
    };
    let height = line.saturating_mul(u16::try_from(lines.len()).unwrap_or(u16::MAX));
    let view = label(key, lines.join("\n"))
        .control_style(ControlStyle {
            text: TextStyle {
                font: prose.code,
                size,
                foreground: Some(ink),
                ..prose.body
            },
            wrap_label: true,
            line_height: Some(f64::from(line)),
            accessibility_label: Some(value.to_owned()),
            ..Default::default()
        })
        .height(height);
    (view, height)
}

impl Handoff {
    pub(crate) fn available(&self) -> bool {
        self.host.is_some()
    }

    pub(super) fn section(
        &self,
        key: u64,
        item: &str,
        project_path: &str,
        saved: bool,
        width: u16,
    ) -> Option<(View<Action>, u16)> {
        self.host.as_ref()?;
        let theme = appearance::theme();
        let prose = appearance::prose();
        let controls = appearance::controls();
        let surface = theme.surface;
        let ink = |index: usize| Rgb::from_hex(prose.palette.text[index]);
        let full = |view: View<Action>| {
            row([
                spacer().width(INSET),
                view.width(width).height(BUTTON),
                spacer().width(INSET),
            ])
            .gap(0)
        };
        let enabled = self.pending.is_none() && saved;
        let dim = |view: View<Action>, name: &str, ring: Option<Rgb>| {
            view.control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(overlay(surface, ink(0), DISABLED_INK)),
                    size: NOTE_SIZE,
                    ..controls.small
                },
                radius: 8,
                border: ring,
                accessibility_label: Some(name.to_owned()),
                ..Default::default()
            })
        };
        let review = controls.small_button(
            REVIEW,
            "Review agent work",
            None,
            change(Change::Review(key)),
            ButtonStyle::Outline,
            surface,
        );
        let review = if enabled {
            review
        } else {
            dim(
                review,
                "Review agent work",
                Some(overlay(surface, ink(0), 9)),
            )
        };
        let status = controls.small_button(
            STATUS,
            if self.checking.is_some() {
                "Checking…"
            } else {
                "Check latest agent run"
            },
            None,
            change(Change::Check(key)),
            ButtonStyle::Ghost,
            surface,
        );
        let status = if self.checking.is_some() {
            dim(status, "Check latest agent run", None)
        } else {
            status
        };
        let mut parts = vec![
            (full(review.enabled(enabled)), BUTTON),
            (full(status.enabled(self.checking.is_none())), BUTTON),
        ];
        if let Some(last) = self
            .last_run
            .as_ref()
            .filter(|last| last.source.item == item && last.source.key == key)
        {
            parts.push(text(
                "task-agent-run",
                &last.label,
                NOTE_SIZE,
                ink(2),
                width,
            ));
            if let Some(run) = &last.run {
                parts.push((
                    full(controls.small_button(
                        RESULT,
                        "Open run in Workbench",
                        None,
                        change(Change::Open(key, run.clone())),
                        ButtonStyle::Outline,
                        surface,
                    )),
                    BUTTON,
                ));
            }
        }
        let note = if project_path.is_empty() {
            "Choose a project, model and access in Workbench before starting.".to_owned()
        } else {
            format!("Review the model and access in Workbench before starting in {project_path}.")
        };
        parts.push(text("task-agent-note", &note, NOTE_SIZE, ink(3), width));
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.request.item.id == item)
        {
            parts.push(text(
                "task-agent-preparing",
                PREPARING,
                BODY_SIZE,
                ink(2),
                width,
            ));
        }
        if !saved {
            parts.push(text(
                "task-agent-save-first",
                SAVE_FIRST,
                BODY_SIZE,
                ink(2),
                width,
            ));
        }
        if let Some((_, error)) = self.error.as_ref().filter(|(id, _)| id == item) {
            let danger = Rgb::from_hex(if theme.dark {
                bruhs_ui::tokens::LYCHEE_300_DARK
            } else {
                0xa3261f
            });
            parts.push(text("task-agent-error", error, BODY_SIZE, danger, width));
        }
        let count = u16::try_from(parts.len()).unwrap_or(u16::MAX);
        let height = parts.iter().map(|(_, height)| *height).fold(
            GAP.saturating_mul(count.saturating_sub(1)),
            u16::saturating_add,
        );
        let views = parts.into_iter().map(|(view, _)| view);
        Some((column(views).gap(GAP).height(height), height))
    }
}

impl Sidebar {
    fn tasks_saved(&self) -> bool {
        if let Some(copy) = &self.workspace_copy {
            return !copy.saving() && !copy.failed();
        }
        self.live.as_ref().is_some_and(crate::chat::Live::saved)
    }

    fn handoff_path(&self, task: &Task) -> String {
        match &task.project_id {
            Some(id) => self
                .dock
                .board
                .projects
                .checkouts
                .entries
                .iter()
                .find(|entry| entry.project_id == *id)
                .map(|entry| entry.path.clone())
                .unwrap_or_default(),
            None => self
                .threads
                .get(&self.current)
                .and_then(|thread| thread.project)
                .and_then(|index| self.projects.get(index))
                .map(|project| project.path.clone())
                .unwrap_or_default(),
        }
    }

    pub(super) fn handoff_section(&self, key: u64, width: u16) -> Option<(View<Action>, u16)> {
        let board = &self.dock.board;
        if !board.handoff.available() || (cfg!(target_os = "macos") && !self.workbench_available())
        {
            return None;
        }
        let task = board.items.get(board.keys.index(key)?)?;
        board.handoff.section(
            key,
            &task.id,
            &self.handoff_path(task),
            self.tasks_saved(),
            width,
        )
    }

    fn handoff_request(&self, task: &Task) -> WorkItemHandoffRequest {
        let selection = self
            .threads
            .get(&self.current)
            .map(|thread| thread.model.clone())
            .unwrap_or_default();
        let effort = selection
            .options
            .configured(OptionKind::Effort)
            .filter(|_| task_effort_supported(&selection.id))
            .map(str::to_owned);
        WorkItemHandoffRequest {
            item: task.planning_record(),
            project_path: self.handoff_path(task),
            model: selection.id,
            effort,
            permission_mode: if cfg!(target_os = "macos")
                && self
                    .threads
                    .get(&self.current)
                    .zip(self.live.as_ref())
                    .is_some_and(|(thread, live)| live.turn_access(thread) == PermissionMode::Plan)
            {
                PermissionMode::Plan
            } else {
                PermissionMode::Default
            },
        }
    }

    fn handoff_task(&self, key: u64) -> Option<&Task> {
        let board = &self.dock.board;
        if self.dock.page != Page::Tasks
            || self.dock.open()
            || board.selected != Some(key)
            || (cfg!(target_os = "macos") && !self.workbench_available())
        {
            return None;
        }
        board.items.get(board.keys.index(key)?).map(AsRef::as_ref)
    }

    fn view_handoff(&mut self, key: u64, source: String, id: ThreadId, cx: &mut Context<Action>) {
        if cfg!(target_os = "macos") {
            let Some(mut endpoint) = self.workbench_url() else {
                return;
            };
            let fragment = url::form_urlencoded::Serializer::new(String::new())
                .append_pair("handoff", id.as_str())
                .finish();
            endpoint.set_fragment(Some(&fragment));
            self.show_workbench(endpoint.into(), Some((key, source)), cx);
        } else if let Some(host) = self.dock.board.handoff.host.clone() {
            cx.latest(OPEN, move || change(Change::Opened(source, host.open(&id))));
        }
    }

    pub(in crate::dock) fn return_to_handoff(
        &mut self,
        key: u64,
        item: &str,
        cx: &mut Context<Action>,
    ) {
        if self.handoff_task(key).is_some_and(|task| task.id == item) {
            self.lookup_handoff(key, true, cx);
        }
    }

    fn lookup_handoff(&mut self, key: u64, returning: bool, cx: &mut Context<Action>) {
        let Some(task) = self.handoff_task(key) else {
            return;
        };
        let Some(host) = self.dock.board.handoff.host.clone() else {
            return;
        };
        let request = Arc::new(Lookup {
            key,
            item: task.id.clone(),
            returning,
            endpoint: self.workbench_url(),
        });
        let state = &mut self.dock.board.handoff;
        if state.checking.is_some() && !returning {
            return;
        }
        state.checking = Some(request.clone());
        state.last_run = None;
        if returning {
            cx.focus("task-detail-close");
        }
        cx.latest(CHECK, move || {
            let result = host.latest_run(&request.item);
            change(Change::Checked(request, result))
        });
    }

    pub(super) fn handoff(&mut self, event: Change, cx: &mut Context<Action>) {
        match event {
            Change::Review(key) => {
                if self.dock.board.handoff.pending.is_some() || !self.tasks_saved() {
                    return;
                }
                let Some(task) = self.handoff_task(key) else {
                    return;
                };
                let Some(host) = self.dock.board.handoff.host.clone() else {
                    return;
                };
                let pending = Arc::new(Pending {
                    key,
                    request: self.handoff_request(task),
                    endpoint: self.workbench_url(),
                });
                let job = pending.clone();
                if !cx.submit(PREPARE, move || {
                    let result = host.prepare(&job.request).map(Arc::new);
                    change(Change::Prepared {
                        pending: job,
                        result,
                    })
                }) {
                    return;
                }
                let state = &mut self.dock.board.handoff;
                state.pending = Some(pending);
                state.error = None;
                state.last_run = None;
                state.checking = None;
            }
            Change::Check(key) => self.lookup_handoff(key, false, cx),
            Change::Checked(source, result) => {
                let state = &mut self.dock.board.handoff;
                if !state
                    .checking
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &source))
                {
                    return;
                }
                state.checking = None;
                if self
                    .handoff_task(source.key)
                    .is_none_or(|task| task.id != source.item)
                    || self.workbench_url() != source.endpoint
                {
                    return;
                }
                let (run, label) = match result {
                    Ok(Some((run, label))) => (Some(run), label),
                    Ok(None) => (None, NO_RUN.to_owned()),
                    Err(error) => (None, format!("Could not check agent work. {error}")),
                };
                if source.returning
                    && matches!(
                        cx.focused(),
                        None | Some("task-detail-close" | "workbench-task")
                    )
                {
                    cx.focus(STATUS);
                    cx.announce(&label);
                }
                self.dock.board.handoff.last_run = Some(LastRun { source, run, label });
            }
            Change::Prepared { pending, result } => {
                let state = &mut self.dock.board.handoff;
                if !state
                    .pending
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(p, &pending))
                {
                    return;
                }
                state.pending = None;
                let Some(task) = self.handoff_task(pending.key) else {
                    return;
                };
                if !self.tasks_saved()
                    || self.handoff_request(task) != pending.request
                    || self.workbench_url() != pending.endpoint
                {
                    return;
                }
                let source = task.id.clone();
                let error = match result {
                    Ok(handoff) if handoff.request == pending.request => {
                        self.view_handoff(pending.key, source, handoff.id.clone(), cx);
                        return;
                    }
                    Ok(_) => "Workbench returned a different task. Review the saved changes again."
                        .into(),
                    Err(error) => error,
                };
                self.dock.board.handoff.error = Some((source, error));
            }
            Change::Open(key, run) => {
                let Some(task) = self.handoff_task(key) else {
                    return;
                };
                let Some(last) = &self.dock.board.handoff.last_run else {
                    return;
                };
                if last.source.key == key
                    && task.id == last.source.item
                    && last.run.as_ref() == Some(&run)
                    && self.workbench_url() == last.source.endpoint
                {
                    self.view_handoff(key, task.id.clone(), run, cx);
                }
            }
            Change::Opened(item, result) => {
                if let Err(error) = result {
                    self.dock.board.handoff.error = Some((item, error));
                }
            }
        }
    }
}
