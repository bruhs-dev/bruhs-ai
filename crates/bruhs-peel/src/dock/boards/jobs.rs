use super::*;
use std::io::Write as _;

type Images = BTreeMap<String, Arc<[u8]>>;

#[derive(Clone, Copy)]
pub(super) enum Pick {
    Import,
    Image,
    Export(Op),
}

#[derive(Clone)]
pub(super) enum ResultData {
    Sources(String, u64, Vec<board::Source>),
    Listed(Vec<BoardSummary>),
    Unavailable(Vec<BoardSummary>),
    Opened(OpenedBoard, Images),
    Import(Box<board::BoardImport>, Images),
    Image(Box<files::Picture>),
    Paste(Box<PortableBoard>, Images),
    Export,
}
type Outcome = Result<ResultData, String>;

fn opened(project: &str, id: &str, item: OpenedBoard) -> Outcome {
    if item.data.board.id != id {
        return Err("The selected board no longer matches the stored board.".into());
    }
    if item.data.board.project_path != project {
        return Err("This board belongs to another project.".into());
    }
    let images = files::images(&item.data)?;
    Ok(ResultData::Opened(item, images))
}

impl Seat {
    pub(super) fn portable(&self, board: BoardDocument) -> PortableBoard {
        let payloads = board
            .assets
            .values()
            .filter_map(|a| self.payloads.get_key_value(&a.sha256))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        PortableBoard { board, payloads }
    }
}

impl Boards {
    fn job(&mut self, cx: &mut Context<Action>, work: impl FnOnce() -> Outcome + Send + 'static) {
        self.busy = cx.submit("board-job", move || {
            edit(Command::Finished(work().map(Arc::new)))
        });
        if !self.busy {
            self.notice = "Another board operation is in progress.".into();
        }
    }
    pub(super) fn list(&mut self, cx: &mut Context<Action>) {
        self.rows = Rows::default();
        self.ids.clear();
        if self.project.is_empty() {
            if self.can_choose() {
                self.notice.clear();
            } else {
                self.notice = "Open a project chat to use Whiteboard.".into();
            }
            self.focus(cx);
            return;
        }
        let Some(store) = self.storage.clone() else {
            self.focus(cx);
            return;
        };
        let project = self.project.clone();
        self.notice.clear();
        self.job(cx, move || store.list(&project).map(ResultData::Listed));
    }
    pub(super) fn open(&mut self, key: u64, cx: &mut Context<Action>) {
        let (Some(id), Some(store)) = (self.ids.get(&key).cloned(), self.storage.clone()) else {
            return;
        };
        let project = self.project.clone();
        self.job(cx, move || {
            opened(&project, &id, store.open(&project, &id)?)
        });
    }
    pub(super) fn reopen(&mut self, id: String, cx: &mut Context<Action>) {
        let Some(store) = self.storage.clone() else {
            return;
        };
        let project = self.project.clone();
        self.job(cx, move || {
            match store
                .open(&project, &id)
                .and_then(|item| opened(&project, &id, item))
            {
                Ok(data) => Ok(data),
                Err(_) => store.list(&project).map(ResultData::Unavailable),
            }
        });
    }
    pub(super) fn create(&mut self, data: PortableBoard, cx: &mut Context<Action>) {
        let Some(store) = self.storage.clone() else {
            return;
        };
        let project = self.project.clone();
        let id = data.board.id.clone();
        self.job(cx, move || {
            opened(&project, &id, store.create(&project, data)?)
        });
    }

    pub(super) fn save(&mut self, cx: &mut Context<Action>) {
        let Some(s) = &mut self.seat else { return };
        let Some(writer) = s.writer.clone() else {
            return;
        };
        let doc = s.input.editor.document();
        let revision = doc.revision;
        if s.saving || s.saved == revision || self.fault.is_some() {
            return;
        }
        s.saving = cx.submit_with("board-save", || {
            let snapshot = Arc::new(doc.clone());
            move || edit(Command::Saved(revision, writer.save(snapshot)))
        });
        if !s.saving {
            self.notice = "Save is busy. Retry save to keep these changes.".into();
            self.fault = Some(self.notice.as_str().into());
        }
    }

    pub(super) fn saved(
        &mut self,
        revision: u64,
        result: Result<(), String>,
        cx: &mut Context<Action>,
    ) {
        let Some(s) = &mut self.seat else { return };
        s.saving = false;
        match result {
            Ok(()) => {
                s.saved = revision;
                self.save(cx);
            }
            Err(message) => {
                self.notice = if cfg!(target_os = "macos") && !message.trim().is_empty() {
                    message
                } else {
                    format!("{message} Retry save or save a copy.")
                };
                self.fault = Some(self.notice.as_str().into());
            }
        }
    }

    pub(super) fn finished(
        &mut self,
        result: Result<Arc<ResultData>, String>,
        focus: bool,
        cx: &mut Context<Action>,
    ) {
        self.busy = false;
        self.notice = self.fault.as_deref().unwrap_or_default().to_owned();
        if let Err(e) = result.and_then(|data| self.receive(Arc::unwrap_or_clone(data), focus, cx))
        {
            self.notice = e;
        }
        if focus {
            self.focus(cx);
        }
    }
    fn receive(
        &mut self,
        data: ResultData,
        focus: bool,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        match data {
            ResultData::Sources(id, revision, changes) => {
                let seat = self.seat.as_mut().ok_or("The board has closed.")?;
                let editor = &mut seat.input.editor;
                let doc = editor.document();
                if seat.writer.is_none() || doc.id != id || doc.revision != revision {
                    return Err("The board changed. Check its sources again.".into());
                }
                let mut ops = Vec::new();
                for proposal in changes {
                    let mut source = doc
                        .sources
                        .get(&proposal.id)
                        .ok_or("Unknown board source.")?
                        .clone();
                    if source.stale != proposal.stale {
                        source.stale = proposal.stale;
                        ops.push(board::BoardOperation::Source { source });
                    }
                }
                if !ops.is_empty() {
                    editor.edit(ops, now()).map_err(|e| e.to_string())?;
                    seat.drawing = None;
                }
                let stale = editor
                    .document()
                    .sources
                    .values()
                    .filter(|s| s.stale)
                    .count();
                self.notice = if stale == 0 {
                    "All linked sources are current.".into()
                } else {
                    format!("Changed or unavailable sources: {stale}. Diagram edits are preserved.")
                };
                self.save(cx);
            }
            ResultData::Unavailable(list) => {
                self.notice =
                    "The previous board is unavailable. Choose a board in this project.".into();
                return self.receive(ResultData::Listed(list), focus, cx);
            }
            ResultData::Listed(list) => {
                self.rows = Rows::new(
                    list.into_iter()
                        .filter(|s| s.project_path == self.project)
                        .map(|s| {
                            self.next += 1;
                            self.ids.insert(self.next, s.id);
                            if cfg!(target_os = "macos") {
                                Item::new(
                                    self.next,
                                    format!("{} ({} shapes)", s.title, s.shape_count),
                                )
                            } else {
                                Item::new(self.next, s.title)
                                    .detail(format!("{} shapes", s.shape_count))
                            }
                        }),
                )
                .expect("distinct board positions");
                if cfg!(target_os = "macos") {
                    self.rows = self
                        .rows
                        .clone()
                        .with_cells(34, shell::card)
                        .with_full_width_cells()
                        .with_selection(peel::SelectionStyle {
                            fill: crate::appearance::theme().selection,
                            radius: 10,
                        });
                }
            }
            ResultData::Opened(item, images) => {
                let PortableBoard { board, payloads } = Arc::unwrap_or_clone(item.data);
                let saved = board.revision;
                let editor = board::BoardEditor::new(board).map_err(|e| e.to_string())?;
                self.seat = Some(Seat {
                    pointer: None,
                    input: board::BoardInput::new(editor),
                    writer: item.writer,
                    saved,
                    saving: false,
                    images,
                    payloads,
                    projection: Default::default(),
                    drawing: None,
                    size: (0., 0.),
                });
                self.fault = None;
                self.notice.clear();
            }
            ResultData::Import(data, images) if focus => self.review_import(*data, images)?,
            ResultData::Import(..) => {}
            ResultData::Image(picture) => {
                if let Some(s) = &mut self.seat {
                    files::insert(s, *picture, now())?;
                    self.save(cx);
                }
            }
            ResultData::Paste(copy, images) => {
                if let Some(s) = &mut self.seat {
                    files::budget(
                        s.images
                            .values()
                            .chain(
                                images
                                    .iter()
                                    .filter(|(id, _)| !s.images.contains_key(*id))
                                    .map(|(_, bytes)| bytes),
                            )
                            .map(|bytes| u64::try_from(bytes.len()).unwrap_or(u64::MAX)),
                    )?;
                    if images
                        .iter()
                        .any(|(id, bytes)| s.images.get(id).is_some_and(|old| old != bytes))
                    {
                        return Err("An image conflicts with the board history.".into());
                    }
                    s.input
                        .editor
                        .paste(&copy.board, board::Point::new(24., 24.), now())
                        .map_err(|e| e.to_string())?;
                    s.images.extend(images);
                    s.payloads.extend(copy.payloads);
                    s.drawing = None;
                    self.save(cx);
                }
            }
            ResultData::Export => self.notice = "Board exported.".into(),
        }
        Ok(())
    }
    pub(super) fn sources(&mut self, cx: &mut Context<Action>) -> Result<(), String> {
        let storage = self.storage.clone().ok_or("Board storage unavailable.")?;
        let seat = self.seat.as_ref().ok_or("Open a board first.")?;
        let doc = seat.input.editor.document();
        if doc.sources.is_empty() {
            self.notice = "This board has no linked sources.".into();
            return Ok(());
        }
        let project = self.project.clone();
        let (id, revision) = (doc.id.clone(), doc.revision);
        let sources = doc.sources.values().cloned().collect();
        self.job(cx, move || {
            storage
                .check_sources(&project, sources)
                .map(|changes| ResultData::Sources(id, revision, changes))
        });
        Ok(())
    }

    pub(super) fn paste(&mut self, cx: &mut Context<Action>) -> Result<(), String> {
        let text = cx.paste_text().ok_or("Copy a board selection first.")?;
        let writer = self
            .seat
            .as_ref()
            .and_then(|s| s.writer.clone())
            .ok_or("This board is read-only.")?;
        let project = self.project.clone();
        self.job(cx, move || {
            let json = text
                .strip_prefix("bruhs-whiteboard:")
                .ok_or("Copy a board selection first.")?;
            if json.len() as u64 > board::MAX_PORTABLE_BYTES {
                return Err("The clipboard exceeds the board budget.".into());
            }
            let mut data: PortableBoard = serde_json::from_str(json).map_err(|e| e.to_string())?;
            let images = files::images(&data)?;
            if data.board.project_path != project {
                data.board.sources.clear();
                for shape in data.board.shapes.values_mut() {
                    shape.source_id = None;
                    shape.links.clear();
                }
            }
            for asset in data.board.assets.values() {
                writer.put_asset(asset, &data.payloads[&asset.sha256])?;
            }
            Ok(ResultData::Paste(Box::new(data), images))
        });
        Ok(())
    }
    pub(super) fn choose(&mut self, pick: Pick, cx: &mut Context<Action>) -> Result<(), String> {
        let reply = move |paths: peel::FileSelection| {
            edit(Command::Selected(pick, paths.map_err(|e| e.to_string())))
        };
        self.busy = match pick {
            Pick::Image => cx.pick_files("Insert image", reply),
            Pick::Import => cx.pick_files("Import board", reply),
            Pick::Export(op) => cx.save_file(
                match op {
                    Op::ExportPng => "whiteboard.png",
                    Op::ExportSvg => "whiteboard.svg",
                    Op::ExportMermaid => "whiteboard.mmd",
                    _ => "whiteboard.bruhs-board.json",
                },
                reply,
            ),
        };
        if !self.busy {
            return Err("The file chooser is unavailable.".into());
        }
        Ok(())
    }

    pub(super) fn selected(
        &mut self,
        pick: Pick,
        paths: Result<Vec<PathBuf>, String>,
        visible: bool,
        cx: &mut Context<Action>,
    ) {
        self.busy = false;
        if !visible {
            return;
        }
        self.focus(cx);
        let path = match paths {
            Err(e) => {
                self.notice = e;
                return;
            }
            Ok(paths) if paths.len() > 1 => {
                self.notice = "Choose one file.".into();
                return;
            }
            Ok(mut paths) => match paths.pop() {
                Some(p) => p,
                None => return,
            },
        };
        let project = self.project.clone();
        match pick {
            Pick::Import => self.job(cx, move || {
                let data = files::import(&path, project, now())?;
                let images = if cfg!(target_os = "macos") {
                    files::images(&data.portable)?
                } else {
                    Images::new()
                };
                Ok(ResultData::Import(Box::new(data), images))
            }),
            Pick::Image => {
                let Some(writer) = self.seat.as_ref().and_then(|s| s.writer.clone()) else {
                    return;
                };
                self.job(cx, move || {
                    let pic = files::image(&path)?;
                    writer.put_asset(&pic.asset, &pic.payload)?;
                    Ok(ResultData::Image(Box::new(pic)))
                });
            }
            Pick::Export(kind) => {
                let Some(s) = &self.seat else { return };
                let editor = &s.input.editor;
                let data = s.portable(editor.document().clone());
                let selection = editor
                    .selection
                    .iter()
                    .any(|id| {
                        data.board.shapes.get(id).is_some_and(|shape| {
                            matches!(
                                shape.kind,
                                board::ShapeKind::Frame | board::ShapeKind::Group
                            )
                        })
                    })
                    .then(|| editor.selection.clone());
                let storage = self.storage.clone();
                self.job(cx, move || {
                    let value = if kind == Op::ExportPng {
                        storage.ok_or("PNG export unavailable.")?.png(&data)?
                    } else {
                        match kind {
                            Op::ExportSvg => board::export_svg(&data.board, &data.payloads, None)
                                .map_err(|e| e.to_string())?,
                            Op::ExportMermaid => {
                                board::export_mermaid_selection(&data.board, selection.as_ref())
                                    .map_err(|e| e.to_string())?
                            }
                            _ => serde_json::to_string_pretty(&data).map_err(|e| e.to_string())?,
                        }
                        .into_bytes()
                    };
                    let mut file = std::fs::File::create_new(&path).map_err(|e| e.to_string())?;
                    file.write_all(&value)
                        .and_then(|()| file.sync_all())
                        .map_err(|e| e.to_string())?;
                    Ok(ResultData::Export)
                });
            }
        }
    }
}
