use super::*;
use bruhs_models::{coordination::NewTask, delivery::generation::OptionKind, workbench_handoff};
use peel::{document, TextBuffer, TextSnapshot};
use std::sync::Arc;
use url::Url;

const CREATE: Key = "workbench-create";

#[derive(Clone)]
pub(crate) enum Edit {
    Refresh(u64),
    Task(u64),
    Cancel,
    Confirm,
    Created(u64, Result<(), String>),
}

fn edit(change: Edit) -> Action {
    action(Event::Workbench(change))
}

#[derive(Default)]
pub(super) struct Workbench {
    owner: EmbeddedPage,
    task: Option<Box<TaskPage>>,
    navigation: u64,
    review: Option<Review>,
}

#[derive(Default)]
struct EmbeddedPage {
    #[cfg(target_os = "macos")]
    session: peel::WebSession,
    address: String,
    revision: u64,
}

struct TaskPage {
    key: u64,
    id: String,
    page: EmbeddedPage,
}

struct Review {
    thread: u64,
    restore: Key,
    task: Arc<NewTask>,
    text: TextSnapshot,
    pending: bool,
    error: Option<String>,
}

impl Workbench {
    pub(super) fn reviewing(&self) -> bool {
        self.review.is_some()
    }

    pub(super) fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let review = self.review.as_ref()?;
        let width = (bounds.width - 24.).clamp(0., 570.);
        let height = (bounds.height - 24.).clamp(0., 590.);
        let mut contents=vec![
            heading("workbench-heading","Continue in Workbench").height(30),
            label("workbench-warning","This starts a local agent in the same folder. Your original chat and draft stay here.").height(54)
                .control_style(ControlStyle{wrap_label:true,text:appearance::theme().body,..Default::default()}),
            document("workbench-review","Task details and transcript",review.text.clone()),
        ];
        if let Some(error) = &review.error {
            contents.push(
                label("workbench-error", error.as_str())
                    .height(56)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
        }
        contents.push(
            row([
                spacer(),
                button(
                    "workbench-cancel",
                    if review.error.is_some() {
                        "Close"
                    } else {
                        "Cancel"
                    },
                    edit(Edit::Cancel),
                )
                .enabled(!review.pending)
                .width(90),
                button(
                    "workbench-start",
                    if review.pending {
                        "Starting…"
                    } else {
                        "Start task"
                    },
                    edit(Edit::Confirm),
                )
                .enabled(!review.pending && review.error.is_none())
                .width(104)
                .background(appearance::theme().selection)
                .corner_radius(8),
            ])
            .height(34)
            .gap(8),
        );
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) * 0.5,
                y: (bounds.height - height) * 0.5,
                width,
                height,
            },
            body: column(contents)
                .padding(18)
                .gap(8)
                .background(appearance::theme().surface)
                .corner_radius(14),
            dismiss: edit(Edit::Cancel),
        })
    }

    fn show(&mut self, address: String, task: Option<(u64, String)>) {
        self.navigation += 1;
        if self.owner.address.split('#').next() != address.split('#').next() {
            self.owner = EmbeddedPage::default();
        }
        self.task = if let Some((key, id)) = task {
            Some(Box::new(TaskPage {
                key,
                id,
                page: EmbeddedPage {
                    address,
                    ..Default::default()
                },
            }))
        } else {
            if self.owner.address != address {
                self.owner.address = address;
                self.owner.revision += 1;
            }
            None
        };
    }

    #[cfg(target_os = "macos")]
    fn surface(&self) -> View<Action> {
        let page = self.task.as_ref().map_or(&self.owner, |task| &task.page);
        peel::web_view(
            "workbench-page",
            "Workbench",
            &page.session,
            &page.address,
            page.revision,
        )
    }

    #[cfg(not(target_os = "macos"))]
    fn surface(&self) -> View<Action> {
        label("workbench-unavailable", "Workbench needs WebKit on macOS.")
    }
}

fn address(mut base: Url, project: &str) -> String {
    if !project.is_empty() {
        let fragment = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("project", project)
            .finish();
        base.set_fragment(Some(&fragment));
    }
    base.into()
}

impl Sidebar {
    pub(super) fn workbench_url(&self) -> Option<Url> {
        if !cfg!(target_os = "macos")
            || self
                .live
                .as_ref()
                .is_some_and(|live| live.read_only_store())
            || self.dock.library.available() && !self.dock.library.writable
        {
            return None;
        }
        let url = self.dock.board.handoff.host.as_ref()?.app_url()?;
        (url.scheme() == "http"
            && matches!(url.host_str(), Some("127.0.0.1" | "[::1]"))
            && url.port().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none()
            && url.path() == "/api/workbench/ui")
            .then_some(url)
    }

    pub(crate) fn workbench_available(&self) -> bool {
        self.workbench_url().is_some()
    }

    pub(crate) fn open_workbench(&mut self, cx: &mut Context<Action>) {
        let Some(base) = self.workbench_url().filter(|_| !self.dock.open()) else {
            return;
        };
        let project = project_folder(&self.threads[&self.current]).unwrap_or_default();
        self.show_workbench(address(base, project), None, cx);
    }

    pub(super) fn show_workbench(
        &mut self,
        address: String,
        task: Option<(u64, String)>,
        cx: &mut Context<Action>,
    ) {
        if self.panel.overlay {
            self.close_panel(cx);
        }
        self.details = None;
        self.dock.agenda.drawer = false;
        self.compact_detail = true;
        self.dock.page = Page::Workbench;
        let workbench = &mut self.dock.workbench;
        workbench.show(address, task);
        cx.focus(if workbench.task.is_some() {
            "workbench-task"
        } else {
            "workbench-refresh"
        });
    }

    pub(super) fn workbench_view(&self, compact: bool) -> View<Action> {
        let mut buttons = vec![self.dock_back(compact)];
        let workbench = &self.dock.workbench;
        if workbench.task.is_some() {
            buttons.push(
                button(
                    "workbench-task",
                    "Back to task",
                    edit(Edit::Task(workbench.navigation)),
                )
                .width(110),
            );
        }
        if !compact || workbench.task.is_none() {
            buttons.push(appearance::page_title("workbench-title", "Workbench"));
        } else {
            buttons.push(spacer());
        }
        buttons.push(
            button(
                "workbench-refresh",
                "Refresh",
                edit(Edit::Refresh(workbench.navigation)),
            )
            .width(76),
        );
        if !compact || workbench.task.is_none() {
            buttons.push(button("workbench-chat", "Chat", action(Event::Chat)).width(52));
        }
        let bar = row(buttons)
            .center_items()
            .gap(6)
            .padding_xy(12, 4)
            .height(if compact { 48 } else { 40 });
        let body = column([bar, self.dock.workbench.surface()]).gap(0);
        row((self.visible && !compact)
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([body]))
        .gap(0)
    }

    pub(crate) fn can_continue_workbench(&self) -> bool {
        let Some(thread) = self.threads.get(&self.current) else {
            return false;
        };
        self.dock.page == Page::Chat
            && thread.reply.has_messages()
            && project_folder(thread).is_some()
            && self
                .live
                .as_ref()
                .is_none_or(|live| !live.working(thread.key) && live.can_send(thread))
            && self.workbench_available()
            && self
                .dock
                .board
                .handoff
                .host
                .as_ref()
                .is_some_and(|host| host.can_continue())
    }

    fn chat_task(&self) -> Result<NewTask, &'static str> {
        if !self.can_continue_workbench() {
            return Err("Choose an idle conversation in a trusted local project.");
        }
        let thread = &self.threads[&self.current];
        let permission = self
            .live
            .as_ref()
            .map(|live| live.turn_access(thread))
            .unwrap_or_default();
        let effort = self
            .live
            .as_ref()
            .and_then(|live| live.resolved_role(thread.key))
            .and_then(|role| role.effort.as_deref())
            .or_else(|| thread.model.options.configured(OptionKind::Effort))
            .filter(|effort| *effort != "default");
        workbench_handoff::from_chat(
            &thread.title,
            thread.reply.project_path(),
            &thread.model.id,
            permission,
            effort,
            &thread.reply.thread_markdown(&thread.title),
        )
    }

    pub(crate) fn review_workbench(&mut self, restore: Key, cx: &mut Context<Action>) {
        if self.dock.open() {
            return;
        }
        let task = match self.chat_task() {
            Ok(task) => task,
            Err(error) => {
                cx.focus(restore);
                self.chat_feedback(error, cx);
                return;
            }
        };
        let mut text = TextBuffer::default();
        text.push_styled(&task.title, appearance::theme().heading);
        for (label, value) in [
            ("Project", task.project_path.as_str()),
            ("Model", task.model.as_str()),
            (
                "Effort",
                task.effort.as_deref().unwrap_or("Provider default"),
            ),
            ("Access", task.permission_mode.label()),
            ("Task prompt", task.prompt.as_str()),
        ] {
            text.push("\n\n");
            text.push_styled(label, appearance::theme().secondary);
            text.push("\n");
            text.push(value);
        }
        self.dock.workbench.review = Some(Review {
            task: Arc::new(task),
            text: text.snapshot().start_at_top(true),
            thread: self.threads[&self.current].key,
            restore,
            pending: false,
            error: None,
        });
        cx.focus("workbench-cancel");
    }

    pub(super) fn workbench_event(&mut self, change: Edit, cx: &mut Context<Action>) {
        if let Edit::Task(navigation) = change {
            if self.dock.page == Page::Workbench
                && !self.dock.open()
                && self.dock.workbench.navigation == navigation
            {
                if let Some(task) = self.dock.workbench.task.take() {
                    self.enter_tasks(cx);
                    self.return_to_handoff(task.key, &task.id, cx);
                }
            }
            return;
        }
        if let Edit::Refresh(navigation) = change {
            if self.dock.page == Page::Workbench
                && !self.dock.open()
                && self.dock.workbench.navigation == navigation
            {
                let Some(base) = self.workbench_url() else {
                    return;
                };
                let workbench = &mut self.dock.workbench;
                let page = workbench
                    .task
                    .as_mut()
                    .map_or(&mut workbench.owner, |task| &mut task.page);
                if page.address.split('#').next() == Some(base.as_str()) {
                    page.revision += 1;
                }
            }
            return;
        }
        let Some(review) = self.dock.workbench.review.as_ref() else {
            return;
        };
        let owner = review.thread;
        let restore = review.restore;
        let current = self.dock.page == Page::Chat
            && self
                .threads
                .get(&self.current)
                .is_some_and(|thread| thread.key == owner);
        match change {
            Edit::Cancel if !review.pending => {
                self.dock.workbench.review = None;
                cx.focus(if current {
                    restore
                } else {
                    self.dock.page.focus()
                });
            }
            Edit::Confirm if !review.pending && review.error.is_none() => {
                if !current || self.chat_task().as_ref().ok() != Some(review.task.as_ref()) {
                    self.dock.workbench.review = None;
                    cx.focus(self.dock.page.focus());
                    self.chat_feedback(
                        "The conversation changed. Review it again before starting a task.",
                        cx,
                    );
                    return;
                }
                let Some(host) = self.dock.board.handoff.host.clone() else {
                    return;
                };
                let task = review.task.clone();
                if cx.submit(CREATE, move || {
                    edit(Edit::Created(owner, host.continue_chat((*task).clone())))
                }) {
                    self.dock.workbench.review.as_mut().expect("review").pending = true;
                }
            }
            Edit::Created(id, result) if id == owner && review.pending => {
                if !current {
                    self.dock.workbench.review = None;
                    return;
                }
                match result {
                    Ok(()) => {
                        self.dock.workbench.review = None;
                        self.open_workbench(cx);
                        cx.announce("Task started in Workbench. The original chat is kept.");
                    }
                    Err(error) => {
                        let review = self.dock.workbench.review.as_mut().expect("review");
                        review.pending = false;
                        review.error = Some(error);
                        cx.focus("workbench-cancel");
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
