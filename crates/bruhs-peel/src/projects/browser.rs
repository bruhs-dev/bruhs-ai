pub(super) mod clone;
mod completion;
mod create;
use super::{Action, Project, Sidebar};
use bruhs_models::logic::project_picker::{directory_input, matches_folder, split_path};
use peel::{button, column, input, label, list_box, row, Context, Item, Rows, View};
use std::{
    io,
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};

const WINDOWS: bool = cfg!(windows);
pub(crate) const READ: &str = "project-directory";

#[derive(Clone)]
pub(crate) enum Event {
    Clone(clone::Change),
    Linked(super::links::Change),
    Browse,
    Scratch,
    MoveSource(bool),
    MoveFolder(bool),
    Complete,
    Create(peel::ButtonBinding),
    Edit(String),
    Enter(u64),
    Choose,
    Listed(Result<Arc<Listing>, String>),
    Chosen(Result<Project, String>),
}

pub(crate) struct Listing {
    first_id: u64,
    folder: Project,
    parent: Option<String>,
    children: Vec<Project>,
}

impl Project {
    pub(crate) fn from_directory(path: &Path) -> io::Result<Self> {
        let path = path.canonicalize()?;
        if !path.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Expected a project directory",
            ));
        }
        let path = path.to_str().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Project path must be UTF-8")
        })?;
        Ok(Self {
            name: Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path)
                .to_owned(),
            path: path.to_owned(),
        })
    }
}

fn resolve(input: &str, home: &Path) -> Result<Project, String> {
    let trimmed = input.trim();
    let path = Path::new(trimmed);
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        home.join(path.strip_prefix("~").unwrap_or(path))
    };
    let folder =
        Project::from_directory(&path).map_err(|_| "Choose an existing, readable folder.")?;
    if !Path::new(&folder.path).starts_with(home) {
        return Err("Path must be within your home directory.".into());
    }
    Ok(folder)
}

fn home() -> Result<std::path::PathBuf, String> {
    std::env::home_dir()
        .and_then(|p| p.canonicalize().ok())
        .ok_or_else(|| "Cannot locate your home directory.".into())
}

fn list(directory: &str, home: &Path) -> Result<Listing, String> {
    let folder = resolve(directory, home)?;
    let path = Path::new(&folder.path);
    let mut children: Vec<_> = std::fs::read_dir(path)
        .map_err(|_| "Cannot read directory.")?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with('.') || !entry.file_type().ok()?.is_dir() {
                return None;
            }
            Some(Project {
                name,
                path: entry.path().into_os_string().into_string().ok()?,
            })
        })
        .collect();
    children.sort_by(|a, b| a.name.cmp(&b.name));
    let parent = path
        .parent()
        .filter(|p| p.starts_with(home))
        .and_then(Path::to_str)
        .map(String::from);
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    Ok(Listing {
        first_id: NEXT_ID.fetch_add(children.len() as u64 + 2, Ordering::Relaxed),
        folder,
        parent,
        children,
    })
}

pub(super) struct Browser {
    path: String,
    listing: Option<Arc<Listing>>,
    entries: Rows,
    highlighted: Option<u64>,
    error: Option<String>,
    selecting: bool,
    creation: Option<peel::ButtonBinding>,
    pub(super) clone_form: Option<clone::Form>,
}

impl Browser {
    fn edit(&mut self, path: String, cx: &mut Context<Action>) {
        let (directory, _) = split_path(&path, WINDOWS);
        let reload = self.error.is_some()
            || self.selecting
            || split_path(&self.path, WINDOWS).0 != directory;
        if reload {
            self.listing = None;
            self.selecting = false;
            self.error = None;
            let directory = directory.to_owned();
            cx.latest(READ, move || {
                Action::Folder(Event::Listed(
                    home()
                        .and_then(|home| list(&directory, &home))
                        .map(Arc::new),
                ))
            });
        }
        self.path = path;
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Action>) {
        self.creation = None;
        self.highlighted = None;
        self.entries = Rows::default();
        let Some(list) = &self.listing else { return };
        let (_, prefix) = split_path(&self.path, WINDOWS);
        if self.clone_form.is_none()
            && bruhs_models::logic::project_picker::needs_folder(
                &self.path,
                WINDOWS,
                list.children.iter().map(|p| p.name.as_str()),
            )
        {
            self.creation = Some(peel::ButtonBinding::default());
        }
        let mut items = Vec::new();
        if prefix.is_empty() {
            if !cfg!(target_os = "macos") {
                items.push(
                    Item::new(list.first_id, format!("Use {}", list.folder.name))
                        .detail(list.folder.path.as_str()),
                );
            }
            if let Some(parent) = &list.parent {
                items.push(Item::new(list.first_id + 1, "Parent folder").detail(parent.as_str()));
            }
        }
        items.extend(
            (list.first_id + 2..)
                .zip(&list.children)
                .filter(|(_, p)| matches_folder(&p.name, prefix))
                .map(|(id, p)| Item::new(id, p.name.as_str()).detail(p.path.as_str())),
        );
        if !cfg!(target_os = "macos") {
            if let Some(item) = items.first() {
                cx.select("folders", item.id);
            }
        }
        self.entries = Rows::new(items).expect("unique folder indices");
    }

    pub(super) fn view(&self, can_clone: bool) -> View<Action> {
        if let Some(form) = &self.clone_form {
            return form.view(&self.path);
        }
        let body = if let Some(message) = &self.error {
            label("folder-error", message)
        } else if self.selecting || self.listing.is_none() {
            label("folder-loading", "Checking folder…")
        } else if self.entries.items().is_empty() {
            label("folder-empty", "No matching folders")
        } else {
            let list = list_box("folders", "Folders", self.entries.clone(), |id| {
                Action::Folder(Event::Enter(id))
            })
            .wrap_navigation();
            if cfg!(target_os = "macos") {
                list.active_row(self.highlighted.unwrap_or(u64::MAX))
            } else {
                list
            }
        };
        let mut submit = button("use-folder", "Use folder", Action::Folder(Event::Choose))
            .enabled(!self.path.trim().is_empty() && !self.selecting)
            .width(112);
        let mut path = input("project-path", "Folder path", &self.path, |value| {
            Action::Folder(Event::Edit(value))
        })
        .on_cancel(Action::CloseProjects)
        .height(32);
        let mut hint = None;
        let mut direct = Event::Choose;
        if let Some(binding) = self
            .creation
            .as_ref()
            .filter(|_| can_clone && !self.selecting && self.error.is_none())
        {
            direct = Event::Create(binding.clone());
            submit = button("use-folder", "Create & Add", Action::Folder(direct.clone()))
                .button_binding(binding)
                .width(132);
            let message = if self.highlighted.is_none() {
                "Enter creates this folder and adds it as a project."
            } else {
                "Enter opens the selected folder. ⌘ Return creates the typed folder."
            };
            hint = Some(label("folder-create", message).height(28));
        }
        path = if cfg!(target_os = "macos") {
            self.path_keys(path, direct)
        } else {
            path.navigates("folders")
        };
        let mut controls = vec![
            path,
            body,
            row([
                button("project-recents", "Recent projects", Action::Projects).width(146),
                peel::spacer(),
                submit,
            ])
            .height(32),
        ];
        if let Some(hint) = hint {
            controls.insert(2, hint);
        }
        if can_clone {
            controls.insert(1, clone::open());
        }
        column(controls)
    }
}

impl Sidebar {
    pub(crate) fn folder(&mut self, event: Event, cx: &mut Context<Action>) {
        if let Event::MoveSource(down) = event {
            return self.move_source(down, cx);
        }
        if let Event::Create(binding) = event {
            return self.create_folder(binding, cx);
        }
        if matches!(event, Event::Scratch) {
            if self.picker_scratch()
                && self
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.browser.is_none() && p.hero.is_none() && p.links.is_none())
            {
                self.close_picker(cx);
                self.new_scratch(cx);
            }
            return;
        }
        if let Event::Clone(change) = event {
            return self.clone_event(change, cx);
        }
        if let Event::Linked(change) = event {
            return self.linked_event(change, cx);
        }
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        if matches!(event, Event::Browse) {
            let mut browser = Browser {
                path: String::new(),
                listing: None,
                entries: Rows::default(),
                highlighted: None,
                error: None,
                selecting: false,
                creation: None,
                clone_form: None,
            };
            let start = self.dock.code.prefs.start_folder().map_or_else(
                || "~/".to_owned(),
                |folder| directory_input(folder, WINDOWS),
            );
            browser.edit(start, cx);
            picker.browser = Some(browser);
            cx.focus("project-path");
            return;
        }
        let Some(browser) = &mut picker.browser else {
            return;
        };
        match event {
            Event::Browse
            | Event::MoveSource(_)
            | Event::Scratch
            | Event::Create(_)
            | Event::Linked(_)
            | Event::Clone(_) => unreachable!(),
            Event::MoveFolder(down) => browser.move_folder(down, cx),
            Event::Complete => browser.complete(cx),
            Event::Edit(path) if browser.clone_form.is_some() => {
                if let Some(form) = &mut browser.clone_form {
                    if !form.running {
                        form.error = None;
                        browser.edit(path, cx);
                    }
                }
            }
            Event::Choose | Event::Enter(_) if browser.clone_form.is_some() => (),
            Event::Edit(path) => browser.edit(path, cx),
            Event::Listed(Ok(list)) => {
                browser.listing = Some(list);
                browser.refresh(cx);
            }
            Event::Listed(Err(message)) | Event::Chosen(Err(message)) => {
                browser.error = Some(message);
                browser.selecting = false;
                cx.focus("project-path");
            }
            Event::Enter(id) => {
                if !browser.entries.items().iter().any(|item| item.id == id) {
                    return;
                }
                let Some(list) = &browser.listing else { return };
                let Some(offset) = id.checked_sub(list.first_id) else {
                    return;
                };
                if offset == 0 {
                    return self.folder(Event::Choose, cx);
                }
                let path = if offset == 1 {
                    list.parent.as_deref()
                } else {
                    usize::try_from(offset - 2)
                        .ok()
                        .and_then(|i| list.children.get(i))
                        .map(|p| p.path.as_str())
                };
                if let Some(path) = path {
                    browser.edit(directory_input(path, WINDOWS), cx);
                    cx.focus("project-path");
                }
            }
            Event::Choose => {
                let path = browser.path.clone();
                browser.selecting = true;
                browser.error = None;
                cx.latest(READ, move || {
                    Action::Folder(Event::Chosen(home().and_then(|home| resolve(&path, &home))))
                });
            }
            Event::Chosen(Ok(project)) => {
                let index = self
                    .projects
                    .iter()
                    .position(|p| p.path == project.path)
                    .unwrap_or_else(|| {
                        self.projects.push(project);
                        self.projects.len() - 1
                    });
                self.set_project(Some(index), cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_project_browser_filters_and_bounds_directory_reads() {
        let temp = bruhs_os::temp::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap().join("home");
        std::fs::create_dir(&home).unwrap();
        for name in ["z", "a café", ".hidden"] {
            std::fs::create_dir(home.join(name)).unwrap();
        }
        std::fs::write(home.join("file"), b"").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(temp.path(), home.join("outside")).unwrap();

        let root = list("~/", &home).unwrap();
        assert!(root.parent.is_none());
        assert_eq!(
            root.children
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["a café", "z"]
        );
        let child = list("~/a café/", &home).unwrap();
        assert!(child.children.is_empty());
        assert_eq!(child.parent.as_deref(), home.to_str());
        assert!(child.first_id.abs_diff(root.first_id) >= 2);
        assert!(resolve("file", &home).is_err());
        assert!(list("../", &home).is_err());
        #[cfg(unix)]
        assert!(resolve("~/outside", &home).is_err());
    }
}
