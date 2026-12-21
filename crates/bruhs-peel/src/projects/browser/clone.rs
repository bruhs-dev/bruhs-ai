use super::*;
use peel::{ButtonBinding, ControlStyle, Key};

const REMOTE: Key = "project-clone-remote";
const CLONE: Key = "project-clone";

#[derive(Default)]
pub(in crate::projects) struct Form {
    binding: ButtonBinding,
    remote: String,
    pub(super) error: Option<String>,
    pub(super) running: bool,
}

#[derive(Clone)]
pub(crate) enum Change {
    Open,
    Edit(String),
    Submit(ButtonBinding),
    Cancel,
    Finished(ButtonBinding, Result<Project, String>),
}

fn send(event: Change) -> Action {
    Action::Folder(Event::Clone(event))
}

pub(in crate::projects) fn open_action() -> Action {
    send(Change::Open)
}

pub(in crate::projects) fn open() -> View<Action> {
    button("project-clone-show", "Clone repository…", open_action()).height(32)
}

pub(in crate::projects) fn cancel() -> Action {
    send(Change::Cancel)
}

impl Form {
    pub(in crate::projects) fn height(&self) -> f64 {
        if self.error.is_some() {
            304.
        } else {
            252.
        }
    }
    pub(super) fn view(&self, base: &str) -> View<Action> {
        let path = input("project-path", "Destination folder", base, |path| {
            Action::Folder(Event::Edit(path))
        })
        .on_cancel(cancel())
        .enabled(!self.running)
        .height(32);
        let submit = send(Change::Submit(self.binding.clone()));
        let remote = input(
            REMOTE,
            "https://github.com/owner/repo.git",
            &self.remote,
            |remote| send(Change::Edit(remote)),
        )
        .control_style(ControlStyle {
            accessibility_label: Some("Repository URL".into()),
            ..Default::default()
        })
        .on_submit(submit.clone())
        .on_cancel(cancel())
        .enabled(!self.running)
        .height(32);
        let mut body = vec![
            label("project-clone-base", "Destination folder").height(22),
            path,
            label("project-clone-label", "Repository URL").height(22),
            remote,
        ];
        if let Some(error) = &self.error {
            body.push(
                label("project-clone-error", error)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        text: crate::appearance::theme().secondary,
                        ..Default::default()
                    })
                    .height(42),
            );
        }
        body.push(
            row([
                button(
                    "project-clone-back",
                    if self.running { "Hide" } else { "Cancel" },
                    cancel(),
                )
                .width(92),
                peel::spacer(),
                button(
                    "project-clone-submit",
                    if self.running {
                        "Cloning repository…"
                    } else {
                        "Clone into this folder"
                    },
                    submit,
                )
                .enabled(!self.running)
                .width(190),
            ])
            .height(32),
        );
        column(body)
            .gap(8)
            .scroll_y_fit("project-clone-form")
            .scroll_label("Clone repository")
    }
}

impl Sidebar {
    pub(crate) fn offers_clone(&self) -> bool {
        cfg!(target_os = "macos")
            && self.dock.page != crate::dock::Page::Tasks
            && self.dock.code.host.is_some()
            && self.can_choose_project()
            && !self.dock.code.cloning
    }

    pub(super) fn clone_event(&mut self, change: Change, cx: &mut Context<Action>) {
        if let Change::Finished(id, result) = change {
            self.dock.code.cloning = false;
            let form = self
                .picker
                .as_mut()
                .and_then(|p| p.browser.as_mut())
                .and_then(|b| b.clone_form.as_mut())
                .filter(|f| f.binding == id && f.running);
            match result {
                Ok(project) => {
                    let apply = form.is_some() && self.offers_clone();
                    let index = self
                        .projects
                        .iter()
                        .position(|p| p.path == project.path)
                        .unwrap_or_else(|| {
                            self.projects.push(project);
                            self.projects.len() - 1
                        });
                    if apply {
                        self.set_project(Some(index), cx);
                    } else {
                        cx.announce(&format!("Cloned to {}", self.projects[index].path));
                    }
                    self.schedule_checkpoint(cx, false);
                }
                Err(error) => {
                    cx.announce(&error);
                    if let Some(form) = form {
                        form.running = false;
                        form.error = Some(error);
                        cx.focus(REMOTE);
                    }
                }
            }
            return;
        }
        let allowed = self.offers_clone();
        if matches!(change, Change::Open)
            && allowed
            && self
                .picker
                .as_ref()
                .is_some_and(|p| p.browser.is_none() && p.links.is_none() && p.hero.is_none())
        {
            self.folder(Event::Browse, cx);
        }
        let Some(browser) = self.picker.as_mut().and_then(|p| p.browser.as_mut()) else {
            return;
        };
        if matches!(change, Change::Open)
            && allowed
            && browser.clone_form.is_none()
            && !browser.selecting
        {
            browser.clone_form = Some(Form::default());
            cx.focus(REMOTE);
            return;
        }
        let Some(form) = &mut browser.clone_form else {
            return;
        };
        if matches!(change, Change::Cancel) {
            if form.running {
                self.close_picker(cx);
            } else {
                browser.clone_form = None;
                cx.focus("project-path");
            }
            return;
        }
        if !allowed || form.running {
            return;
        }
        match change {
            Change::Edit(remote) => {
                form.error = None;
                form.remote = remote;
            }
            Change::Submit(id) if id == form.binding => {
                let remote = form.remote.trim().to_owned();
                if remote.is_empty() {
                    let message = "Enter a repository URL.";
                    form.error = Some(message.into());
                    cx.announce(message);
                    cx.focus(REMOTE);
                    return;
                }
                let Some(host) = self.dock.code.host.clone() else {
                    return;
                };
                let path = browser.path.clone();
                let grouped = self.dock.code.prefs.clone_host_folders;
                self.dock.code.cloning = true;
                form.running = true;
                form.error = None;
                cx.announce("Cloning repository…");
                cx.latest(CLONE, move || {
                    let result = home()
                        .and_then(|home| resolve(&path, &home))
                        .and_then(|base| {
                            let root = Path::new(&base.path);
                            let checkout = host.clone_project(root, &remote, grouped)?;
                            let project = Project::from_directory(&checkout)
                                .map_err(|_| "Cannot open the cloned repository.")?;
                            if Path::new(&project.path) == root
                                || !Path::new(&project.path).starts_with(root)
                            {
                                return Err(
                                    "Cloned folder is outside the selected directory.".into()
                                );
                            }
                            Ok(project)
                        });
                    send(Change::Finished(id, result))
                });
            }
            _ => {}
        }
    }
}
