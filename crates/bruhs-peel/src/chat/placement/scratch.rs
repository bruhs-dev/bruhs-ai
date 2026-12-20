use super::{Action, Context, Event, Path, PathBuf, Service, Sidebar, Thread};
use crate::{chat::DesktopServices, ThreadStart};
use std::sync::Arc;

/// The desktop service for private, projectless working directories.
pub trait ScratchHost: Send + Sync {
    /// Check the application root and folder name without accessing the filesystem.
    /// The provider must also verify ownership and hold a lease throughout each turn.
    fn managed(&self, path: &Path) -> bool;

    /// Create the folder and its ownership record on a worker.
    fn create(&self, id: &str) -> Result<PathBuf, String>;

    /// Ask the owner to check the saved deletion and remove an unused folder.
    /// A conflict returns a reason to keep it. Return None to retry after relaunch.
    fn cleanup(
        &self,
        _request: &bruhs_models::coordination::worktree::ScratchCleanup,
    ) -> Option<Result<(), String>> {
        None
    }
}

pub(crate) fn scratch_folder(host: &dyn ScratchHost, id: &str) -> Result<String, String> {
    let path = host.create(id)?;
    if !host.managed(&path) || path.file_name().and_then(|n| n.to_str()) != Some(id) {
        return Err("Unexpected scratch folder.".into());
    }
    path.into_os_string()
        .into_string()
        .map_err(|_| "Invalid scratch path.".into())
}

impl DesktopServices {
    /// Enable scratch chats when using the shared desktop workspace.
    #[must_use]
    pub fn with_scratch(mut self, host: impl ScratchHost + 'static) -> Self {
        self.scratch = Some(Arc::new(host));
        self
    }
}

impl Thread {
    pub(crate) fn is_scratch(&self) -> bool {
        self.project.is_none()
            && (self.reply.place().worktree.is_some()
                || self.reply.place().unverified_scratch.is_some())
    }

    pub(crate) fn projectless_label(&self) -> &'static str {
        if self.is_scratch() {
            "Scratch"
        } else {
            "No project"
        }
    }
}

impl Service {
    pub(crate) fn restore_scratch(&self, thread: &mut Thread, saved: Option<String>) {
        let reply = &mut thread.reply;
        let folder = saved.unwrap_or_default();
        let managed = self
            .scratch
            .as_ref()
            .is_some_and(|host| host.managed(Path::new(&folder)));
        if !managed && reply.place().worktree.is_none() {
            return;
        }
        if managed
            && reply.place().worktree.as_ref() == Some(&folder)
            && reply.place().settings_root.is_none()
        {
            reply.place_on(folder, None);
        } else {
            reply.set_project_path(None);
            reply.place_mut().unverified_scratch = Some(folder);
        }
    }
}

impl Sidebar {
    pub(crate) fn supports_scratch(&self) -> bool {
        self.live.as_ref().is_some_and(|live| {
            live.switchable
                && live.places.scratch.is_some()
                && live.storage_warning().is_none()
                && !live.failed_save()
        })
    }

    pub(crate) fn new_scratch(&mut self, cx: &mut Context<Action>) {
        if !self.supports_scratch() {
            self.chat_feedback("Scratch folders are unavailable.", cx);
            return;
        };
        let live = self.live.as_mut().expect("scratch host");
        let host = live.places.scratch.clone().expect("scratch host");
        if live.places.creating_scratch.is_some() {
            return;
        }
        let id = bruhs_models::Uuid::new_v4().to_string();
        let key = self.threads[&self.current].key;
        live.places.creating_scratch = Some((id.clone(), key));
        if !cx.submit("new-scratch", move || {
            let result = crate::chat::scratch_folder(host.as_ref(), &id);
            Action::Placement(Event::Scratch(id, result))
        }) {
            live.places.creating_scratch = None;
            self.chat_feedback("Could not start scratch folder creation.", cx);
        }
    }

    pub(super) fn finish_scratch(
        &mut self,
        id: String,
        result: Result<String, String>,
        cx: &mut Context<Action>,
    ) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let Some((pending, origin)) = &live.places.creating_scratch else {
            return;
        };
        if pending != &id {
            return;
        }
        let activate = self.threads[&self.current].key == *origin
            && self.menu.is_none()
            && self.dock.page == crate::dock::Page::Chat;
        live.places.creating_scratch = None;
        let path = match result {
            Ok(path) => path,
            Err(error) => {
                self.chat_feedback(&format!("Could not create the scratch folder. {error}"), cx);
                return;
            }
        };
        let start = ThreadStart::Scratch { id, path };
        if activate {
            self.scope.clear();
            self.start_thread(None, start, cx);
        } else {
            self.insert_thread(None, start, self.models.initial.clone(), cx);
            self.refresh();
            cx.announce("Scratch chat created.");
        }
    }
}
