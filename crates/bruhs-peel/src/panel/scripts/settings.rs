use super::*;

impl Form {
    pub(crate) fn id(&self) -> &str {
        &self.value.id
    }
    pub(crate) fn existing(&self) -> bool {
        self.existing
    }
    pub(crate) fn new(value: Option<ProjectAction>) -> Self {
        let existing = value.is_some();
        let value = value.unwrap_or_else(|| ProjectAction {
            id: bruhs_models::Uuid::new_v4().to_string(),
            name: String::new(),
            command: String::new(),
            shortcut: None,
            preview_url: None,
            auto_open_preview: false,
            lifecycle: Default::default(),
        });
        Self {
            value,
            existing,
            error: None,
            deleting: false,
        }
    }
    pub(crate) fn update(&mut self, cmd: Command) {
        match cmd {
            Command::Text(field, value) => {
                self.error = None;
                self.deleting = false;
                match field {
                    Field::Name => self.value.name = value,
                    Field::Command => self.value.command = value,
                    Field::Shortcut => self.value.shortcut = Some(value),
                    Field::Preview => self.value.preview_url = Some(value),
                }
            }
            Command::AutoPreview => {
                self.value.auto_open_preview = !self.value.auto_open_preview;
                self.deleting = false;
                self.error = None;
            }
            cmd @ (Command::Create | Command::Setup | Command::Settle | Command::Stop) => {
                let life = &mut self.value.lifecycle;
                match cmd {
                    Command::Create => {
                        life.run_on_worktree_create = !life.run_on_worktree_create;
                        life.wait_for_setup &= life.run_on_worktree_create;
                    }
                    Command::Setup if life.run_on_worktree_create => {
                        life.wait_for_setup = !life.wait_for_setup
                    }
                    Command::Settle => life.run_on_settle = !life.run_on_settle,
                    Command::Stop => life.stop_on_settle = !life.stop_on_settle,
                    _ => return,
                }
                self.error = None;
                self.deleting = false;
            }

            _ => {}
        }
    }

    pub(crate) fn dialog(&self, bounds: peel::Rect) -> peel::Dialog<Action> {
        let width = (bounds.width - 16.).clamp(0., 460.);
        let height =
            (bounds.height - 16.).clamp(0., if self.error.is_some() { 598. } else { 552. });
        peel::Dialog {
            bounds: peel::Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: crate::appearance::controls().modal_panel(view::editor(self), None),
            dismiss: action(Command::Back),
        }
    }
}

impl Sidebar {
    pub(crate) fn settings_checkout(
        &self,
        path: &str,
    ) -> Result<
        (
            String,
            impl FnOnce() -> Result<String, String> + Send + 'static,
        ),
        String,
    > {
        let current = &self.threads[&self.current];
        let (checkout, cwd) = if current.project.is_some() && current.reply.settings_path() == path
        {
            (
                self.thread_checkout(&self.current)?,
                current.reply.project_path().to_owned(),
            )
        } else {
            (
                super::super::file::Checkout::project(path, self.trust.host.clone()),
                path.to_owned(),
            )
        };
        Ok((cwd, move || checkout.trusted_root().map(str::to_owned)))
    }

    pub(crate) fn settings_script_preview(&mut self, url: String, cx: &mut Context<Action>) {
        #[cfg(target_os = "macos")]
        {
            self.panel.preview.navigate(Some(url), cx);
            self.show_tool(super::super::Tool::Preview, cx);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (url, cx);
    }
}
