use super::{home, Action, Context, Event, Path, Project, Sidebar, READ, WINDOWS};
use bruhs_models::logic::project_picker::split_path;
use peel::ButtonBinding;

impl Sidebar {
    pub(super) fn create_folder(&mut self, binding: ButtonBinding, cx: &mut Context<Action>) {
        if !self.offers_clone() {
            return;
        }
        let Some(host) = self.dock.code.host.clone() else {
            return;
        };
        let Some(browser) = self.picker.as_mut().and_then(|p| p.browser.as_mut()) else {
            return;
        };
        if browser.clone_form.is_some()
            || browser.selecting
            || browser.error.is_some()
            || browser.creation.as_ref() != Some(&binding)
        {
            return;
        }
        let Some(list) = &browser.listing else { return };
        let (_, leaf) = split_path(&browser.path, WINDOWS);
        let child = Path::new(&list.folder.path).join(leaf);
        browser.selecting = true;
        cx.latest(READ, move || {
            let created = home().and_then(|home| {
                let path = host.create_project_folder(&child, &home)?;
                let project = Project::from_directory(&path).map_err(|e| e.to_string())?;
                if !Path::new(&project.path).starts_with(&home) {
                    return Err("Path must be within your home directory.".into());
                }
                Ok(project)
            });
            Action::Folder(Event::Chosen(created))
        });
    }
}
