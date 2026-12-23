use super::*;
use commands::Effect;
use jobs::Pick;
use prompt::{Prompt, ResultKind};

impl Seat {
    fn pointer_layout(&mut self, event: &mut DrawEvent) {
        let editor = &self.input.editor;
        match event {
            DrawEvent::Press {
                x,
                y,
                shift: false,
                pan: false,
                clicks: 2,
            } if self.input.tool == BoardTool::Select => {
                if let Some(first) = self.pointer.take() {
                    let movement = first.height - self.size.1;
                    if (movement == f64::from(controls::SELECTION_HEIGHT)
                        || movement
                            == f64::from(controls::SELECTION_HEIGHT + controls::REVIEW_HEIGHT))
                        && editor.selection.len() == 1
                    {
                        if let Some(anchor) = first.anchor {
                            let near =
                                (*x - anchor.x).abs() < 5. && (*y + movement - anchor.y).abs() < 5.;
                            if near
                                && editor
                                    .hit(editor.camera.world(anchor), 6. / editor.camera.zoom)
                                    .is_some_and(|id| editor.selection.contains(&id))
                            {
                                *x = anchor.x;
                                *y = anchor.y;
                            }
                        }
                    }
                }
            }
            DrawEvent::Press {
                x,
                y,
                pan: false,
                shift,
                ..
            } if self.input.tool == BoardTool::Select => {
                let selected = !editor.selection.is_empty();
                self.pointer = Some(PointerLayout {
                    selected,
                    anchor: (!selected && !*shift).then_some(board::Point::new(*x, *y)),
                    height: self.size.1,
                });
            }
            DrawEvent::Drag { .. } => {
                if let Some(pointer) = &mut self.pointer {
                    pointer.anchor = None;
                }
            }
            DrawEvent::Release { .. } => {}
            _ => self.pointer = None,
        }
    }
}

impl Boards {
    pub(super) fn update(&mut self, cmd: Command, cx: &mut Context<Action>) {
        #[cfg(target_os = "macos")]
        {
            self.agent.defer_review = match &cmd {
                Command::Draw(DrawEvent::Press { .. }) => !self.show_review_action(),
                Command::Draw(DrawEvent::Drag { .. }) => self.agent.defer_review,
                _ => false,
            };
        }
        let result = match cmd {
            Command::Prompt(change) => self.dialog_change(change, cx),
            _ if self.prompt.is_some() => return,
            Command::Refresh if self.seat.is_none() => {
                self.list(cx);
                return;
            }
            Command::Open(id) if self.seat.is_none() => {
                self.open(id, cx);
                return;
            }
            Command::New => self.run(Tool::Action(Op::NewBoard), cx),
            Command::Back => self.run(Tool::Action(Op::AllBoards), cx),
            Command::Draw(event) => self.draw(event, cx),
            Command::Recover {
                fault,
                revision,
                op,
            } => {
                if !matches!(op, Op::Save | Op::SaveCopy)
                    || !self
                        .fault
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &fault))
                    || !self.seat.as_ref().is_some_and(|seat| {
                        seat.writer.is_some()
                            && !seat.saving
                            && seat.input.editor.document().revision == revision
                    })
                {
                    return;
                }
                self.run(Tool::Action(op), cx)
            }
            Command::Selection(selected, op) => {
                if !self
                    .seat
                    .as_ref()
                    .is_some_and(|seat| selected.current(seat, op))
                {
                    return;
                }
                self.run(Tool::Action(op), cx)
            }
            Command::Links => {
                let Some(seat) = &self.seat else { return };
                let links = links::selected(&seat.input);
                if !links.is_empty() {
                    let prompt = Prompt::targets(links, &mut self.next);
                    self.show(prompt, cx);
                }
                return;
            }
            Command::Tools | Command::Files => {
                self.tools(matches!(cmd, Command::Files), cx);
                return;
            }
            Command::Run(command) => self.run(command, cx),
            _ => return,
        };
        if let Err(error) = result {
            if let Some(p) = &mut self.prompt {
                p.error(error);
                cx.focus(p.focus())
            } else {
                self.notice = error;
                self.focus(cx)
            }
        }
        self.save(cx);
    }
    fn tools(&mut self, files: bool, cx: &mut Context<Action>) {
        if let Some(s) = &mut self.seat {
            s.input.cancel();
            s.drawing = None;
            let frozen = s.writer.is_none();
            self.show(
                if files {
                    Prompt::files(frozen)
                } else {
                    Prompt::commands(frozen)
                },
                cx,
            );
        } else if !files && !self.project.is_empty() {
            self.show(Prompt::catalog(), cx);
        }
    }
    fn draw(&mut self, mut event: DrawEvent, cx: &mut Context<Action>) -> Result<(), String> {
        let Some(s) = &mut self.seat else {
            return Ok(());
        };
        let frozen = s.writer.is_none();
        if frozen
            && matches!(&event,DrawEvent::Key{key,primary:false,..} if !matches!(key.as_str(),"h"|"v"|"tab"|"escape"))
        {
            return Ok(());
        }
        if cfg!(target_os = "macos") && !frozen {
            s.pointer_layout(&mut event);
        }
        let selecting = matches!(event, DrawEvent::Press { pan: false, .. })
            && s.input.tool == BoardTool::Select;
        let double = selecting && matches!(event, DrawEvent::Press { clicks: 2, .. });
        s.drawing = None;
        let effect = commands::handle(&mut s.input, event, s.size.0, s.size.1, now())
            .map_err(|e| e.to_string())?;
        if selecting && (frozen || double) {
            s.input.cancel();
            if double && !frozen && !s.input.editor.selection.is_empty() {
                return self.run(Tool::Action(Op::EditText), cx);
            }
        }
        match effect {
            Effect::Commands => self.tools(false, cx),
            Effect::Image => return self.run(Tool::Tool(BoardTool::Image), cx),
            Effect::Action(op) => return self.run(Tool::Action(op), cx),
            Effect::None => {}
        }
        Ok(())
    }
    fn run(&mut self, command: Tool, cx: &mut Context<Action>) -> Result<(), String> {
        if self.project.is_empty() {
            return Err("Open a project chat to use Whiteboard.".into());
        }
        let frozen = self.seat.as_ref().is_some_and(|s| s.writer.is_none());
        if !prompt::available(command, frozen) {
            return Err("This command is unavailable on this board.".into());
        }
        self.notice = self.fault.as_deref().unwrap_or_default().to_owned();
        if !self.can_replace()
            && matches!(
                command,
                Tool::Action(Op::AllBoards | Op::NewBoard | Op::Import | Op::ImportMermaid)
            )
        {
            return Err("Finish saving or save a copy before leaving this board.".into());
        }
        match command {
            Tool::Action(Op::AllBoards) => {
                self.seat = None;
                self.list(cx);
                return Ok(());
            }
            Tool::Action(Op::NewBoard) => {
                let board = BoardDocument::empty(
                    bruhs_models::Uuid::new_v4().to_string(),
                    self.project.clone(),
                    "Untitled board".into(),
                    now(),
                );
                self.create(
                    PortableBoard {
                        board,
                        payloads: BTreeMap::new(),
                    },
                    cx,
                );
                return Ok(());
            }
            Tool::Action(Op::Import) => return self.choose(Pick::Import, cx),
            Tool::Action(Op::ImportMermaid) => {
                let source = if cfg!(target_os = "macos") {
                    "flowchart LR\n  Browser --> API\n  API --> Database"
                } else {
                    ""
                };
                self.show(Prompt::form(Op::ImportMermaid, source.into()), cx);
                return Ok(());
            }
            _ => {}
        }
        let Some(s) = &mut self.seat else {
            return Ok(());
        };
        s.input.cancel();
        s.drawing = None;
        cx.focus(SURFACE);
        let editor = &s.input.editor;
        match command {
            Tool::Tool(BoardTool::Image) => return self.choose(Pick::Image, cx),
            Tool::Tool(tool) => s.input.set_tool(tool),
            Tool::Action(Op::Link) => {
                if editor.selection.is_empty() {
                    return Err("Select a shape to link.".into());
                }
                self.show(Prompt::form(Op::Link, String::new()), cx);
            }
            Tool::Action(Op::RefreshSources) => return self.sources(cx),
            Tool::Action(Op::Save) => {
                self.fault = None;
                self.notice.clear();
            }
            Tool::Action(Op::SaveCopy) => {
                if s.saving {
                    return Err("Wait for the current save to finish.".into());
                }
                let copy = s
                    .portable(editor.document().clone())
                    .import_copy(self.project.clone(), now())
                    .map_err(|e| e.to_string())?;
                self.create(copy, cx);
            }
            Tool::Action(
                op @ (Op::ExportJson | Op::ExportSvg | Op::ExportMermaid | Op::ExportPng),
            ) => return self.choose(Pick::Export(op), cx),
            Tool::Action(op @ (Op::Rename | Op::EditText | Op::ConnectNext)) => {
                let text = match op {
                    Op::Rename => editor.document().title.clone(),
                    Op::EditText => editor
                        .selection
                        .first()
                        .and_then(|id| editor.document().shapes.get(id))
                        .ok_or("Select a shape to edit its text.")?
                        .text
                        .clone(),
                    _ => String::new(),
                };
                self.show(Prompt::form(op, text), cx);
            }
            Tool::Action(Op::Copy) => {
                let copy = s.portable(editor.copy_selection().map_err(|e| e.to_string())?);
                let json = serde_json::to_string(&copy).map_err(|e| e.to_string())?;
                if !cx.copy_text(&format!("bruhs-whiteboard:{json}")) {
                    return Err("The clipboard is unavailable.".into());
                }
                self.notice = "Selection copied.".into();
            }
            Tool::Action(Op::Paste) => return self.paste(cx),
            Tool::Action(Op::Fit) => s.input.fit(s.size.0, s.size.1).map_err(|e| e.to_string())?,
            Tool::Action(op) => {
                if !op.apply(&mut s.input, now()).map_err(|e| e.to_string())? {
                    return Err("This command is unavailable.".into());
                }
            }
        }
        Ok(())
    }

    fn dialog_change(
        &mut self,
        change: prompt::Change,
        cx: &mut Context<Action>,
    ) -> Result<(), String> {
        let Some(p) = &mut self.prompt else {
            return Ok(());
        };
        match p.update(change, cx) {
            ResultKind::Stay => return Ok(()),
            ResultKind::Cancel => self.pending_import = None,
            ResultKind::Run(command) => {
                self.prompt = None;
                return self.run(command, cx);
            }
            ResultKind::Confirm => {
                if let Some(data) = self.pending_import.take() {
                    if self.can_replace()
                        && self.project == data.board.project_path
                        && !data.board.agent_read
                    {
                        self.create(data, cx);
                    } else {
                        self.notice = "The board changed. Review the import again.".into();
                    }
                }
            }
            ResultKind::Apply(Op::ImportMermaid, text) => {
                let board = board::import_mermaid(
                    &text,
                    self.project.clone(),
                    if cfg!(target_os = "macos") {
                        "Mermaid board"
                    } else {
                        "Mermaid diagram"
                    }
                    .into(),
                    now(),
                )
                .map_err(|e| e.to_string())?;
                let portable = PortableBoard {
                    board,
                    payloads: BTreeMap::new(),
                };
                if cfg!(target_os = "macos") {
                    self.review_import(
                        board::BoardImport {
                            portable,
                            warnings: Vec::new(),
                        },
                        BTreeMap::new(),
                    )?;
                    self.focus(cx);
                    return Ok(());
                }
                self.create(portable, cx);
            }
            ResultKind::Follow(link) => cx.emit(edit(Command::Follow(link))),
            ResultKind::Link(link) => {
                let s = self.seat.as_mut().ok_or("Open a board first.")?;
                if s.writer.is_none() {
                    return Err("This board is read-only.".into());
                }
                s.input
                    .editor
                    .link(link, now())
                    .map_err(|e| e.to_string())?;
                s.drawing = None;
            }
            ResultKind::Apply(kind, text) => {
                let Some(s) = &mut self.seat else {
                    return Ok(());
                };
                if s.writer.is_none() {
                    return Err("This board is read-only.".into());
                }
                let editor = &mut s.input.editor;
                match kind {
                    Op::Rename => editor.edit(
                        vec![board::BoardOperation::Title {
                            title: text.trim().into(),
                        }],
                        now(),
                    ),
                    Op::EditText => editor.set_text(text, now()),
                    Op::ConnectNext => editor.connect_next(text, now()).map(|_| ()),
                    _ => return Ok(()),
                }
                .map_err(|e| e.to_string())?;
                s.drawing = None;
            }
        }
        self.prompt = None;
        self.focus(cx);
        Ok(())
    }
}
