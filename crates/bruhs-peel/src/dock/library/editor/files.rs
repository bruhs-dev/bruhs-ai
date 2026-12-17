use super::*;
use bruhs_models::backup::format_bytes;

pub(super) const ADD: Key = "knowledge-attach";
const LIST: Key = "knowledge-attachments";

#[derive(Clone)]
pub(crate) enum Event {
    Pick,
    Picked(u64, Result<Vec<PathBuf>, ()>),
    Open(u64),
    Opened(u64, Result<(), &'static str>),
}

fn file(event: Event) -> Action {
    command(Command::File(event))
}

pub(super) struct Panel {
    doc: Arc<KnowledgeDocument>,
    storage: Arc<dyn KnowledgeStorage>,
    rows: Rows,
    generation: u64,
}

impl Panel {
    pub(super) fn new(
        doc: Arc<KnowledgeDocument>,
        storage: Arc<dyn KnowledgeStorage>,
        generation: u64,
    ) -> Self {
        let rows = Rows::new(doc.attachments.iter().enumerate().map(|(index, meta)| {
            Item::new(index as u64, meta.file_name.as_str())
                .detail(format_bytes(meta.size_bytes))
                .trailing("Open")
        }))
        .expect("unique attachment positions");
        Self {
            doc,
            storage,
            rows,
            generation,
        }
    }

    pub(super) fn view(&self) -> View<Action> {
        let list = if self.rows.items().is_empty() {
            label("knowledge-files-empty", "No attachments").fill_height()
        } else {
            list_box(LIST, "Open attachment", self.rows.clone(), |id| {
                file(Event::Open(id))
            })
        };
        column([
            button(ADD, "Attach files", file(Event::Pick)).height(34),
            label("knowledge-file-limit", "Private copies · 10 MB per file").height(24),
            list,
        ])
        .gap(6)
        .fill_height()
    }
}

impl Editor {
    pub(super) fn file_event(&mut self, event: Event, path: &Path, cx: &mut Context<Action>) {
        let Form::Files(panel) = &self.form else {
            return;
        };
        let generation = panel.generation;
        match event {
            Event::Pick => {
                self.error = None;
                if !cx.pick_files("Attach files", move |files| {
                    file(Event::Picked(generation, files.map_err(|_| ())))
                }) {
                    self.error = Some("Finish choosing files in the other window first.");
                }
            }
            Event::Picked(id, result) if id == generation => {
                cx.focus(ADD);
                let Ok(paths) = result else {
                    self.error = Some("Could not open the file picker.");
                    return;
                };
                if !paths.is_empty() {
                    let storage = panel.storage.clone();
                    let doc = panel.doc.clone();
                    self.write(
                        Destination::Record(Kind::Documents, doc.id.clone()),
                        path.to_owned(),
                        move |path| storage::attach(path, doc, storage.as_ref(), paths),
                        cx,
                    );
                }
            }
            Event::Open(index) => {
                let Some(meta) = panel
                    .rows
                    .position(index)
                    .and_then(|i| panel.doc.attachments.get(i))
                else {
                    return;
                };
                let storage = panel.storage.clone();
                let id = meta.id.clone();
                if cx.submit("knowledge-open", move || {
                    file(Event::Opened(generation, storage.open(&id)))
                }) {
                    self.error = None;
                }
            }
            Event::Opened(id, result) if id == generation => {
                self.error = result.err();
            }
            _ => {}
        }
    }
}
