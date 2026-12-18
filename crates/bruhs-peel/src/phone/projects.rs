use super::{projection::label, Choices, Workspace};
use bruhs_models::{
    logic::app_link::PromptDestination,
    mobile::{
        MobileLinkStatus, MobileLinkTarget, MobileLinkedDraft, MobileProject, MobileReadReply,
        RESPONSE_BYTES,
    },
    Uuid,
};
use std::collections::HashMap;

#[derive(Default)]
pub struct Projects {
    offered: HashMap<usize, (Uuid, String)>,
    latest: Option<Reservation>,
}

struct Reservation {
    link: Uuid,
    thread: String,
    path: String,
    model: String,
}

const CHANGED: &str = "Refresh the shared projects and check agent setup on the computer.";

impl Projects {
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

    pub fn model_source(&self, workspace: &Workspace<'_>, id: Uuid) -> Option<String> {
        self.resolve(workspace, id)
            .map(|(_, thread)| thread.to_owned())
    }

    pub fn open(
        &mut self,
        workspace: &mut Workspace<'_>,
        link: Uuid,
        target: &MobileLinkTarget,
        choices: Option<&Choices>,
    ) -> Result<(), &'static str> {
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
        let (index, source) = self.resolve(workspace, id).ok_or(CHANGED)?;
        let sidebar = &workspace.sidebar;
        let selection = if let Some(model) = model {
            let invalid = "Refresh the model list for this project before sending.";
            let catalog = choices
                .filter(|c| c.thread == source && c.path == sidebar.projects[index].path)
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
        let sidebar = &mut workspace.sidebar;
        let model = selection.id.clone();
        let key = sidebar.insert_thread(
            Some(index),
            crate::ThreadStart::New,
            selection,
            workspace.cx,
        );
        self.latest = Some(Reservation {
            link,
            thread: sidebar.id(key).to_owned(),
            path: sidebar.projects[index].path.clone(),
            model,
        });
        sidebar.refresh();
        sidebar.schedule_checkpoint(workspace.cx, false);
        Ok(())
    }

    pub fn status(&self, workspace: &Workspace<'_>, link_id: Uuid) -> Option<MobileReadReply> {
        let latest = self.latest.as_ref()?;
        if latest.link != link_id || workspace.visible_project(&latest.thread)? != latest.path {
            return None;
        }
        Some(MobileReadReply::LinkedDraft(MobileLinkedDraft {
            link_id,
            state: MobileLinkStatus::Ready {
                thread_id: latest.thread.clone(),
                model: label(&latest.model, 256),
                model_fallback: false,
                without_project: false,
            },
        }))
    }
}
