use super::*;
use bruhs_models::logic::attachments::{upload_label, MAX_FILES_PER_MESSAGE, TOO_MANY_FILES};
use std::{collections::VecDeque, path::Path};

#[derive(Default)]
pub(super) struct Transfer {
    paths: VecDeque<PathBuf>,
}
fn label_for(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let label = upload_label(name);
    (!label.is_empty() && label == name && !name.chars().any(char::is_control)).then_some(label)
}
impl Transfer {
    pub(super) fn prompt(&self) -> Option<View<Action>> {
        self.paths.front()?;
        let mut text = TextBuffer::default();
        text.push("Upload these files to the host before sending your message?\n\n");
        for path in &self.paths {
            text.push(&format!("{}\n", label_for(path)?))
        }
        Some(
            document(
                "linked-file-review",
                "Files to upload",
                text.snapshot().start_at_top(true),
            )
            .height(210),
        )
    }
}
impl Page {
    pub(super) fn pick_files(&mut self, cx: &mut Context<Action>) {
        let id = next_id();
        if self.controls.transfer.paths.is_empty()
            && cx.pick_files("Choose files for this host", move |result| {
                event(Edit::Picked(id, result.ok().map(Arc::new)))
            })
        {
            self.controls.picked = Some(id);
        }
    }
    pub(super) fn files_picked(
        &mut self,
        paths: Option<Arc<Vec<PathBuf>>>,
        cx: &mut Context<Action>,
    ) {
        self.controls.screen(Screen::Files, cx);
        let Some(paths) = paths else {
            self.controls.error = Some("Could not open the chosen files.".into());
            return;
        };
        if paths.is_empty() {
            return;
        }
        if paths.len().saturating_add(self.draft.files.len()) > MAX_FILES_PER_MESSAGE {
            self.controls.error = Some(TOO_MANY_FILES.into());
            return;
        }
        if paths
            .iter()
            .any(|p| !p.is_absolute() || label_for(p).is_none())
        {
            self.controls.error = Some("Choose files with valid names.".into());
            return;
        }
        self.controls.transfer.paths = paths.iter().cloned().collect();
        cx.focus("linked-review-cancel");
    }
    pub(super) fn upload_next(&mut self, host: Arc<dyn Host>, cx: &mut Context<Action>) {
        let Some(target) = self.target() else { return };
        let Some(path) = self.controls.transfer.paths.front().cloned() else {
            return;
        };
        let Some(name) = label_for(&path) else { return };
        let source = self.sources[self.source].clone();
        self.controls.run(
            host,
            source,
            false,
            Operation::Upload {
                target,
                path,
                prior: self.draft.files.clone(),
            },
            Pending::Upload(name),
            cx,
        );
    }
    pub(super) fn file_uploaded(&mut self, host: Arc<dyn Host>, cx: &mut Context<Action>) {
        self.controls.transfer.paths.pop_front();
        if self.controls.transfer.paths.is_empty() {
            self.controls.screen(Screen::Chat, cx);
            cx.announce("Files attached.");
        } else {
            self.upload_next(host, cx);
        }
    }
}
