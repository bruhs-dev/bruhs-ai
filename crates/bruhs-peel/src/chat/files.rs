#[cfg(target_os = "macos")]
mod chips;
use super::{Action, Context, Sidebar, View};
use bruhs_models::logic::{
    attachments::{
        admit, kind_for_name, upload_label, FileKind, UploadedFile, COULD_NOT_READ,
        MAX_FILES_PER_MESSAGE, MAX_FILE_BYTES, TOO_MANY_FILES, UPLOAD_DID_NOT_FINISH,
    },
    composer_text::{visible_prompt, TextAttachment},
};
use peel::{button, column, label, row, ButtonBinding};
use std::{fs, io::Read, path::PathBuf, sync::Arc};

type WriteFile = dyn Fn(&str, &[u8]) -> Result<UploadedFile, &'static str> + Send + Sync;

/// The system picker can return an image even when optional text recognition fails.
#[derive(Clone)]
pub struct WindowCapture {
    pub image: Vec<u8>,
    pub text: Result<String, String>,
}

type Feedback = dyn Fn(&[u8]) + Send + Sync;
type PickWindow = dyn Fn() -> Result<Option<WindowCapture>, String> + Send + Sync;

#[derive(Clone)]
struct WindowPicker {
    pick: Arc<PickWindow>,
    feedback: Arc<Feedback>,
}

#[derive(Clone)]
pub struct FileStore {
    write: Arc<WriteFile>,
    valid: fn(&str) -> bool,
    window: Option<WindowPicker>,
}

impl FileStore {
    /// The launcher owns the private upload directory and its path policy.
    pub fn new(
        write: impl Fn(&str, &[u8]) -> Result<UploadedFile, &'static str> + Send + Sync + 'static,
        valid: fn(&str) -> bool,
    ) -> Self {
        Self {
            write: Arc::new(write),
            valid,
            window: None,
        }
    }

    /// The picker runs on a worker. Feedback runs on the UI thread only
    /// when the conversation that started the capture is still visible.
    #[must_use]
    pub fn with_window_capture(
        mut self,
        pick: impl Fn() -> Result<Option<WindowCapture>, String> + Send + Sync + 'static,
        feedback: impl Fn(&[u8]) + Send + Sync + 'static,
    ) -> Self {
        self.window = Some(WindowPicker {
            pick: Arc::new(pick),
            feedback: Arc::new(feedback),
        });
        self
    }

    pub(crate) fn can_capture(&self) -> bool {
        self.window.is_some()
    }

    pub(crate) fn accepts(&self, file: &UploadedFile) -> bool {
        (self.valid)(&file.path) && upload_label(&file.name) == file.name
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Saved {
    name: String,
    path: Option<String>,
}

#[derive(Default)]
pub(crate) struct Attachments {
    items: Vec<Offer>,
    index: usize,
    notice: Option<String>,
}

struct Offer {
    binding: ButtonBinding,
    name: String,
    phase: Phase,
    text: bool,
}

enum Phase {
    Waiting(Source),
    Working,
    Finished(Outcome),
}

enum Source {
    Path(PathBuf),
    Bytes(Arc<Vec<u8>>),
}

#[derive(Clone)]
pub(crate) enum Outcome {
    Ready(UploadedFile, u64),
    Failed(&'static str, Option<Arc<Vec<u8>>>),
}

#[derive(Clone)]
pub(crate) enum FileEvent {
    Pick,
    Capture,
    Captured(u64, Result<Option<Arc<WindowCapture>>, String>),
    Picked(u64, Result<Vec<PathBuf>, &'static str>),
    Pasted(u64, String, Arc<Vec<u8>>),
    PastedText(u64, String, Arc<Vec<u8>>),
    Done(u64, ButtonBinding, Outcome),
    Remove(ButtonBinding),
    Retry(ButtonBinding),
    Step(isize),
    #[cfg(target_os = "macos")]
    Page(ButtonBinding),
}

fn copy_file(store: FileStore, source: Source, name: &str, images: u64) -> Outcome {
    let read = || {
        let bytes = match source {
            Source::Path(path) => {
                let meta = fs::metadata(&path).map_err(|_| COULD_NOT_READ)?;
                if !meta.is_file() {
                    return Err(COULD_NOT_READ);
                }
                admit(0, images, name, meta.len())?;
                let mut bytes =
                    Vec::with_capacity(usize::try_from(meta.len()).map_err(|_| COULD_NOT_READ)?);
                fs::File::open(path)
                    .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
                    .map_err(|_| COULD_NOT_READ)?;
                Arc::new(bytes)
            }
            Source::Bytes(bytes) => bytes,
        };
        admit(0, images, name, bytes.len() as u64)?;
        Ok(bytes)
    };
    let bytes = match read() {
        Ok(bytes) => bytes,
        Err(error) => return Outcome::Failed(error, None),
    };
    match (store.write)(name, &bytes) {
        Ok(file) if store.accepts(&file) => Outcome::Ready(file, bytes.len() as u64),
        Ok(_) | Err(UPLOAD_DID_NOT_FINISH) => Outcome::Failed(UPLOAD_DID_NOT_FINISH, Some(bytes)),
        Err(error) => Outcome::Failed(error, None),
    }
}

impl Attachments {
    pub(super) fn save(&self) -> Vec<Saved> {
        self.items
            .iter()
            .map(|item| Saved {
                name: item.name.clone(),
                path: match &item.phase {
                    Phase::Finished(Outcome::Ready(file, _)) => Some(file.path.clone()),
                    _ => None,
                },
            })
            .collect()
    }

    pub(super) fn restore(saved: Vec<Saved>, store: Option<&FileStore>) -> Self {
        let mut result = Self::default();
        let mut images = 0;
        for Saved { name, path } in saved {
            let name = upload_label(&name);
            let ready = path.and_then(|path| {
                let file = UploadedFile {
                    name: name.clone(),
                    path,
                };
                if !store?.accepts(&file) {
                    return None;
                }
                let size = fs::metadata(&file.path).ok()?.len();
                if admit(result.items.len(), images, &name, size).ok()? == FileKind::Image {
                    images += size;
                }
                Some(Outcome::Ready(file, size))
            });
            let phase =
                Phase::Finished(ready.unwrap_or(Outcome::Failed("Remove and attach again.", None)));
            result.items.push(Offer {
                name,
                phase,
                binding: Default::default(),
                text: false,
            });
        }
        result
    }

    pub(super) fn uploaded(files: &[UploadedFile], store: Option<&FileStore>) -> Self {
        let saved = files
            .iter()
            .map(|file| Saved {
                name: file.name.clone(),
                path: Some(file.path.clone()),
            })
            .collect();
        Self::restore(saved, store)
    }

    fn offer(&mut self, name: String, source: Source) -> bool {
        if self.items.len() >= MAX_FILES_PER_MESSAGE {
            self.notice = Some(TOO_MANY_FILES.into());
            return false;
        }
        self.index = self.items.len();
        self.items.push(Offer {
            binding: Default::default(),
            name,
            phase: Phase::Waiting(source),
            text: false,
        });
        true
    }

    fn add(&mut self, paths: Vec<PathBuf>) {
        self.notice = None;
        for path in paths {
            let name = path
                .file_name()
                .map_or_else(String::new, |name| upload_label(&name.to_string_lossy()));
            if !self.offer(name, Source::Path(path)) {
                break;
            }
        }
    }

    fn captured(&mut self, capture: WindowCapture) {
        self.notice = None;
        if !self.offer("window.png".into(), Source::Bytes(Arc::new(capture.image))) {
            return;
        }
        match capture.text {
            Ok(text) if !text.trim().is_empty() => {
                self.offer(
                    "window-text.txt".into(),
                    Source::Bytes(Arc::new(text.into_bytes())),
                );
            }
            Err(error) => self.notice = Some(error),
            Ok(_) => {}
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|item| item.name.as_str())
    }

    pub(super) fn ready(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item.phase, Phase::Finished(Outcome::Ready(..))))
    }

    pub(super) fn blocked(&self) -> bool {
        self.items
            .iter()
            .any(|item| !matches!(item.phase, Phase::Finished(Outcome::Ready(..))))
    }

    pub(super) fn take(&mut self, text: &str) -> (String, Vec<UploadedFile>) {
        debug_assert!(!self.blocked());
        let files: Vec<_> = std::mem::take(self)
            .items
            .into_iter()
            .map(|item| match item.phase {
                Phase::Finished(Outcome::Ready(file, _)) => file,
                _ => unreachable!("submit checked uploads"),
            })
            .collect();
        let names: Vec<_> = files
            .iter()
            .map(|file| TextAttachment {
                name: file.name.clone(),
                text: String::new(),
            })
            .collect();
        (visible_prompt(text, &names), files)
    }

    pub(crate) fn panel(&self) -> Option<View<Action>> {
        let Some(item) = self.items.get(self.index) else {
            return self.notice.as_deref().map(|error| {
                label("file-status", error)
                    .control_style(peel::ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    })
                    .height(64)
            });
        };
        use crate::{appearance, icons};
        use peel::ControlStyle;
        let mac = cfg!(target_os = "macos");
        let icon_button = |key, title: &'static str, icon, event| {
            button(key, title, Action::Files(event))
                .control_style(ControlStyle {
                    accessibility_label: Some(title.into()),
                    ..Default::default()
                })
                .icon(appearance::icon(icon, "").bytes)
                .width(32)
        };
        let count = self.items.len();
        let mut controls = Vec::new();
        if count > 1 {
            controls.push(icon_button(
                "file-prev",
                "‹",
                icons::CHEVRON_LEFT,
                FileEvent::Step(-1),
            ));
            controls.push(icon_button(
                "file-next",
                "›",
                icons::CHEVRON_RIGHT,
                FileEvent::Step(1),
            ));
        }
        let name = if count == 1 {
            item.name.clone()
        } else {
            format!("{}/{}  {}", self.index + 1, count, item.name)
        };
        controls.push(label("file-name", name).control_style(ControlStyle {
            text: appearance::small_action(),
            ..Default::default()
        }));
        controls.push(
            icon_button(
                "remove-file",
                "Remove",
                icons::CLOSE,
                FileEvent::Remove(item.binding.clone()),
            )
            .width(if mac { 32 } else { 82 })
            .button_binding(&item.binding),
        );
        let (status, retry) = match &item.phase {
            Phase::Finished(Outcome::Failed(error, retry)) => (*error, retry.is_some()),
            Phase::Finished(Outcome::Ready(..)) => {
                (self.notice.as_deref().unwrap_or("Ready"), false)
            }
            _ => ("Uploading…", false),
        };
        let mut detail = vec![label("file-status", status).control_style(ControlStyle {
            text: appearance::small_label(),
            wrap_label: true,
            ..Default::default()
        })];
        if retry {
            detail.push(
                button(
                    "retry-file",
                    "Retry upload",
                    Action::Files(FileEvent::Retry(item.binding.clone())),
                )
                .button_binding(&item.binding)
                .width(110),
            );
        }
        Some(
            column([row(controls).height(30), row(detail)])
                .padding(2)
                .gap(0)
                .height(64),
        )
    }
}

impl Sidebar {
    pub(crate) fn composer_files(
        &self,
        thread: &crate::Thread,
        _width: f64,
        _height: f64,
    ) -> Option<(View<Action>, u16)> {
        #[cfg(target_os = "macos")]
        if self.panel.available()
            && self.live.as_ref().is_some_and(|live| live.store.is_some())
            && !thread.files.is_empty()
            && thread.files.absolute_copies()
        {
            return Some(thread.files.chips(thread, _width, _height));
        }
        thread.files.panel().map(|view| (view, 64))
    }

    pub(crate) fn dropped_files(&self, paths: Vec<PathBuf>) -> Option<Action> {
        self.live.as_ref()?.store.as_ref()?;
        let key = self.threads.get(&self.current)?.key;
        Some(Action::Files(FileEvent::Picked(key, Ok(paths))))
    }

    pub(crate) fn file_event(&mut self, event: FileEvent, cx: &mut Context<Action>) {
        let Some(live) = &mut self.live else { return };
        let Some(store) = live.store.clone() else {
            return;
        };
        let current = self.threads[&self.current].key;
        let target = |key: u64| {
            usize::try_from(key)
                .ok()
                .and_then(|index| self.ids.get(index))
        };
        let text = matches!(event, FileEvent::PastedText(..));
        match event {
            FileEvent::Capture => {
                let Some(picker) = store.window else { return };
                if live.capturing {
                    return;
                }
                let key = current;
                live.capturing = cx.submit("capture-window", move || {
                    Action::Files(FileEvent::Captured(
                        key,
                        (picker.pick)().map(|result| result.map(Arc::new)),
                    ))
                });
                cx.focus("draft");
                return;
            }
            FileEvent::Captured(key, result) => {
                live.capturing = false;
                let visible = current == key;
                let Some(thread) = target(key).and_then(|id| {
                    self.threads
                        .get_mut(id)
                        .or_else(|| self.archive.threads.get_mut(id))
                }) else {
                    return;
                };
                match result {
                    Ok(None) => return,
                    Err(error) => thread.files.notice = Some(error),
                    Ok(Some(window)) => {
                        if let Some(picker) = store.window.as_ref().filter(|_| visible) {
                            (picker.feedback)(&window.image);
                        }
                        thread.files.captured(Arc::unwrap_or_clone(window));
                    }
                }
            }
            FileEvent::Pick => {
                let key = current;
                let _ = cx.pick_files("Attach files", move |paths| {
                    Action::Files(FileEvent::Picked(
                        key,
                        paths.map_err(|_| "Could not open the file picker."),
                    ))
                });
                return;
            }
            FileEvent::Picked(key, paths) => {
                let Some(thread) = target(key).and_then(|id| {
                    self.threads
                        .get_mut(id)
                        .or_else(|| self.archive.threads.get_mut(id))
                }) else {
                    return;
                };
                match paths {
                    Ok(paths) if paths.is_empty() => (),
                    Ok(paths) => thread.files.add(paths),
                    Err(error) => thread.files.notice = Some(error.into()),
                }
                if self.threads[&self.current].key == key && !self.prompts.is_open() {
                    cx.focus("draft");
                }
            }
            FileEvent::Pasted(key, name, bytes) | FileEvent::PastedText(key, name, bytes) => {
                let Some(thread) = target(key).and_then(|id| {
                    self.threads
                        .get_mut(id)
                        .or_else(|| self.archive.threads.get_mut(id))
                }) else {
                    return;
                };
                thread.files.notice = None;
                if thread.files.offer(name, Source::Bytes(bytes)) && text {
                    if let Some(item) = thread.files.items.last_mut() {
                        item.text = true;
                    }
                }
            }
            FileEvent::Done(key, binding, outcome) => {
                live.upload_busy = false;
                if let Some(item) = target(key)
                    .and_then(|id| {
                        self.threads
                            .get_mut(id)
                            .or_else(|| self.archive.threads.get_mut(id))
                    })
                    .and_then(|t| {
                        t.files
                            .items
                            .iter_mut()
                            .find(|item| item.binding == binding)
                    })
                {
                    if let (true, Outcome::Ready(file, _)) = (item.text, &outcome) {
                        live.pasted_text.insert(file.path.clone());
                    }
                    item.phase = Phase::Finished(outcome);
                }
            }
            event => {
                let files = &mut self
                    .threads
                    .get_mut(&self.current)
                    .expect("current thread")
                    .files;
                let position = |id: ButtonBinding| {
                    #[cfg(target_os = "macos")]
                    if self.panel.available() && files.absolute_copies() {
                        return files.items.iter().position(|item| item.binding == id);
                    }
                    files
                        .items
                        .get(files.index)
                        .filter(|item| item.binding == id)
                        .map(|_| files.index)
                };
                match event {
                    FileEvent::Remove(id) => {
                        let Some(index) = position(id) else { return };
                        let item = &files.items[index];
                        if let Phase::Finished(Outcome::Ready(file, _)) = &item.phase {
                            live.pasted_text.remove(&file.path);
                        }
                        files.items.remove(index);
                        if index < files.index {
                            files.index -= 1;
                        }
                        files.index = files.index.min(files.items.len().saturating_sub(1));
                        files.notice = None;
                    }
                    FileEvent::Retry(id) => {
                        let Some(index) = position(id) else { return };
                        let item = &mut files.items[index];
                        if let Phase::Finished(Outcome::Failed(_, Some(bytes))) = &item.phase {
                            item.phase = Phase::Waiting(Source::Bytes(bytes.clone()));
                        }
                    }
                    #[cfg(target_os = "macos")]
                    FileEvent::Page(id) => {
                        let Some(index) = position(id) else { return };
                        files.index = index;
                    }
                    FileEvent::Step(delta) if !files.is_empty() => {
                        let count = files.items.len();
                        files.index = (files.index + if delta < 0 { count - 1 } else { 1 }) % count;
                    }
                    _ => return,
                }
                cx.focus("draft");
            }
        }
        if live.upload_busy {
            return;
        }
        for thread in self
            .threads
            .values_mut()
            .chain(self.archive.threads.values_mut())
        {
            let items = &mut thread.files.items;
            let images = items
                .iter()
                .filter(|item| kind_for_name(&item.name) == FileKind::Image)
                .map(|item| match &item.phase {
                    Phase::Finished(Outcome::Ready(_, size)) => *size,
                    Phase::Finished(Outcome::Failed(_, Some(bytes))) => bytes.len() as u64,
                    _ => 0,
                })
                .sum();
            if let Some(item) = items
                .iter_mut()
                .find(|item| matches!(item.phase, Phase::Waiting(_)))
            {
                let Phase::Waiting(source) = std::mem::replace(&mut item.phase, Phase::Working)
                else {
                    unreachable!()
                };
                let (key, binding, name) = (thread.key, item.binding.clone(), item.name.clone());
                live.upload_busy = cx.submit("upload-file", move || {
                    Action::Files(FileEvent::Done(
                        key,
                        binding,
                        copy_file(store, source, &name, images),
                    ))
                });
                break;
            }
        }
    }
}
