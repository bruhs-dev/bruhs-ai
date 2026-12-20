use super::{projection::label, Choices, ModelSource, Workspace};
use bruhs_models::{
    logic::app_link::PromptDestination,
    mobile::{
        MobileLinkStatus, MobileLinkTarget, MobileLinkedDraft, MobileProject, MobileReadReply,
        RESPONSE_BYTES,
    },
    Uuid,
};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct Projects {
    offered: HashMap<usize, (Uuid, String)>,
    latest: Option<(Uuid, Reservation)>,
    scratch: Option<Scratch>,
}

#[derive(Default)]
struct Scratch {
    offer: Option<Uuid>,
    owned: HashMap<String, String>,
}

enum Reservation {
    Preparing,
    Failed,
    Ready {
        thread: String,
        path: String,
        model: String,
    },
}

pub struct ScratchJob {
    host: Arc<dyn crate::chat::ScratchHost>,
    link: Uuid,
    selection: crate::model_picker::Selection,
}

pub struct ScratchResult {
    link: Uuid,
    id: String,
    path: Option<String>,
    selection: crate::model_picker::Selection,
}

impl ScratchJob {
    /// Create a managed folder on a worker. Never return local paths to the phone.
    pub fn run(self) -> ScratchResult {
        let id = Uuid::new_v4().to_string();
        let path = crate::chat::scratch_folder(self.host.as_ref(), &id).ok();
        ScratchResult {
            link: self.link,
            id,
            path,
            selection: self.selection,
        }
    }
}

const CHANGED: &str = "Refresh the shared projects and check agent setup on the computer.";

impl Projects {
    pub fn scratch_enabled(&self) -> bool {
        self.scratch.is_some()
    }

    pub fn allow_scratch(&mut self, enabled: bool) {
        if enabled != self.scratch_enabled() {
            self.scratch = enabled.then(Scratch::default);
            if matches!(self.latest, Some((_, Reservation::Preparing))) {
                self.latest = None;
            }
        }
    }

    pub fn is_scratch_target(&self, target: &MobileLinkTarget) -> bool {
        target.project_id.is_some() && target.project_id == self.scratch_offer()
    }

    pub(super) fn scratch_offer(&self) -> Option<Uuid> {
        self.scratch.as_ref()?.offer
    }

    pub(super) fn owns(&self, id: &str, thread: &crate::Thread) -> bool {
        thread.is_scratch()
            && self
                .scratch
                .as_ref()
                .and_then(|s| s.owned.get(id))
                .is_some_and(|path| {
                    thread.reply.place().worktree.as_ref() == Some(path)
                        && path == thread.reply.project_path()
                })
    }

    pub fn finish_scratch(&mut self, workspace: &mut Workspace<'_>, result: ScratchResult) {
        if !matches!(self.latest,Some((link, Reservation::Preparing)) if link == result.link) {
            return;
        }
        let Some(scratch) = &mut self.scratch else {
            return;
        };
        let Some(path) = result.path.filter(|_| workspace.supports_scratch()) else {
            self.latest = Some((result.link, Reservation::Failed));
            return;
        };
        let sidebar = &mut workspace.sidebar;
        let model = result.selection.id.clone();
        let id = result.id;
        sidebar.insert_thread(
            None,
            crate::ThreadStart::Scratch {
                id: id.clone(),
                path: path.clone(),
            },
            result.selection,
            workspace.cx,
        );
        scratch.owned.insert(id.clone(), path.clone());
        self.latest = Some((
            result.link,
            Reservation::Ready {
                thread: id,
                path,
                model,
            },
        ));
        sidebar.refresh();
        sidebar.schedule_checkpoint(workspace.cx, false);
    }

    pub fn list(&mut self, workspace: &Workspace<'_>) -> Result<MobileReadReply, &'static str> {
        let sidebar = &workspace.sidebar;
        let mut offered = HashMap::new();
        let mut rows = Vec::new();
        let mut remaining = RESPONSE_BYTES - 128;
        for thread in std::iter::once(&sidebar.current).chain(&sidebar.ids) {
            let Some(index) = sidebar.threads.get(thread).and_then(|t| t.project) else {
                continue;
            };
            if offered.contains_key(&index) {
                continue;
            }
            let Some(path) = workspace.project(thread) else {
                continue;
            };
            let id = self
                .offered
                .get(&index)
                .filter(|(_, old)| old == path)
                .map_or_else(Uuid::new_v4, |(id, _)| *id);
            let row = MobileProject {
                existing_only: true,
                id,
                name: label(&sidebar.projects[index].name, 128),
                branch: None,
                current: *thread == sidebar.current,
            };
            remaining = remaining
                .checked_sub(serde_json::to_vec(&row).map_err(|_| CHANGED)?.len() + 1)
                .ok_or("Too many projects to list. Choose a project on the computer.")?;
            offered.insert(index, (id, path.to_owned()));
            rows.push(row);
        }
        if let Some(scratch) = self
            .scratch
            .as_mut()
            .filter(|_| workspace.supports_scratch())
        {
            let id = scratch.offer.unwrap_or_else(Uuid::new_v4);
            let row = MobileProject {
                existing_only: true,
                current: false,
                id,
                name: "New scratch chat".into(),
                branch: None,
            };
            if serde_json::to_vec(&row).map_err(|_| CHANGED)?.len() + 1 > remaining {
                return Err("Too many projects to list. Choose a project on the computer.");
            }
            rows.push(row);
            scratch.offer = Some(id);
        }
        self.offered = offered;
        if rows.is_empty() {
            return Err(CHANGED);
        }
        Ok(MobileReadReply::Projects(rows))
    }

    fn resolve<'a>(&'a self, workspace: &'a Workspace<'_>, id: Uuid) -> Option<(usize, &'a str)> {
        let (&index, (_, path)) = self.offered.iter().find(|(_, (key, _))| *key == id)?;
        let sidebar = &workspace.sidebar;
        let thread = sidebar.ids.iter().find(|thread| {
            sidebar
                .threads
                .get(*thread)
                .is_some_and(|t| t.project == Some(index))
                && workspace.project(thread) == Some(path.as_str())
        })?;
        Some((index, thread))
    }

    pub fn model_source(&self, workspace: &Workspace<'_>, id: Uuid) -> Option<ModelSource> {
        if self.scratch_offer() == Some(id) && workspace.supports_scratch() {
            return Some(ModelSource::Scratch(id));
        }
        self.resolve(workspace, id)
            .map(|(_, thread)| ModelSource::Thread(thread.to_owned()))
    }

    pub fn open(
        &mut self,
        workspace: &mut Workspace<'_>,
        link: Uuid,
        target: &MobileLinkTarget,
        choices: Option<&Choices>,
    ) -> Result<Option<ScratchJob>, &'static str> {
        if matches!(self.latest, Some((_, Reservation::Preparing))) {
            return Err("Wait for the current scratch chat to open.");
        }
        let Some(id) = target.project_id else {
            return Err("Choose an existing shared project on this computer.");
        };
        let Ok(PromptDestination::New {
            repository: None,
            model,
        }) = target.destination()
        else {
            return Err("Choose a shared project and a valid model.");
        };
        let source = self.model_source(workspace, id).ok_or(CHANGED)?;
        let scoped = workspace.for_device(Some(self));
        let path = scoped.model_path(&source).ok_or(CHANGED)?;
        let sidebar = &scoped.sidebar;
        let selection = if let Some(model) = model {
            let invalid = "Refresh the model list for this project before sending.";
            let catalog = choices
                .filter(|c| c.source == source && c.path == path)
                .ok_or(invalid)?;
            sidebar
                .phone_selection(
                    &catalog.catalog,
                    model.provider.as_deref(),
                    model.id.as_deref().ok_or(invalid)?,
                )
                .ok_or(invalid)?
        } else {
            sidebar.models.initial.clone()
        };
        if matches!(source, ModelSource::Scratch(_)) {
            let host = sidebar
                .live
                .as_ref()
                .and_then(|live| live.places.scratch.clone())
                .ok_or(CHANGED)?;
            self.latest = Some((link, Reservation::Preparing));
            return Ok(Some(ScratchJob {
                host,
                link,
                selection,
            }));
        }
        let (index, _) = self.resolve(workspace, id).ok_or(CHANGED)?;
        let sidebar = &mut workspace.sidebar;
        let model = selection.id.clone();
        let key = sidebar.insert_thread(
            Some(index),
            crate::ThreadStart::New,
            selection,
            workspace.cx,
        );
        self.latest = Some((
            link,
            Reservation::Ready {
                thread: sidebar.id(key).to_owned(),
                path: sidebar.projects[index].path.clone(),
                model,
            },
        ));
        sidebar.refresh();
        sidebar.schedule_checkpoint(workspace.cx, false);
        Ok(None)
    }

    pub fn status(&self, workspace: &Workspace<'_>, link_id: Uuid) -> Option<MobileReadReply> {
        let (link, latest) = self.latest.as_ref()?;
        if *link != link_id {
            return None;
        }
        let state = match latest {
            Reservation::Preparing => MobileLinkStatus::Preparing,
            Reservation::Failed => MobileLinkStatus::Failed {
                message: "Could not create the scratch folder.".into(),
            },
            Reservation::Ready {
                thread,
                path,
                model,
            } => {
                let sidebar = &workspace.sidebar;
                if !sidebar.phone_visible_for(thread, Some(self))
                    || sidebar.threads[thread].reply.project_path() != path
                {
                    return None;
                }
                MobileLinkStatus::Ready {
                    thread_id: thread.clone(),
                    model: label(model, 256),
                    model_fallback: false,
                    without_project: false,
                }
            }
        };
        Some(MobileReadReply::LinkedDraft(MobileLinkedDraft {
            link_id,
            state,
        }))
    }
}
