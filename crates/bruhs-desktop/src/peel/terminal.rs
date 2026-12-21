use alacritty_terminal::{
    event::{Event, EventListener},
    grid::{Dimensions, Scroll},
    term::{Config, Term, TermMode},
    vte::ansi::Processor,
};
use bruhs_core::terminal::{TerminalManager, TerminalSpec};
use bruhs_models::{
    mobile::{MobileConsole, TerminalInput, RESPONSE_BYTES},
    Uuid,
};
use bruhs_peel::terminal::{Location, Shell, Status};
use bruhs_terminal::input::{key_bytes, paste_bytes, TermSize};
use peel::{DocumentId, DocumentKey, TextBuffer, TextSnapshot};
use std::{
    cell::RefCell,
    future::Future,
    pin::Pin,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    task::{self, Poll},
};
use tokio::{
    runtime::Handle,
    sync::{broadcast::error::RecvError, mpsc},
    task::JoinHandle,
};

#[cfg(test)]
#[path = "terminal/phone_tests.rs"]
mod phone_tests;

#[path = "terminal_screen.rs"]
mod screen;

struct Owner {
    script: bool,
    manager: TerminalManager,
    id: String,
}
impl Drop for Owner {
    fn drop(&mut self) {
        if self.script {
            let _ = self.manager.write(&self.id, &[3]);
        }
        self.manager.close(&self.id);
    }
}

#[derive(Clone)]
struct Bridge {
    owner: std::rc::Weak<Owner>,
    title: Rc<RefCell<Option<String>>>,
}
impl EventListener for Bridge {
    fn send_event(&self, event: Event) {
        match event {
            Event::PtyWrite(reply) => {
                if let Some(owner) = self.owner.upgrade() {
                    let _ = owner.manager.write(&owner.id, reply.as_bytes());
                }
            }
            Event::Title(value) => *self.title.borrow_mut() = Some(value),
            Event::ResetTitle => *self.title.borrow_mut() = None,
            _ => {}
        }
    }
}

enum Message {
    Chunk(Arc<[u8]>),
    Lagged,
}
struct Running {
    owner: Rc<Owner>,
    bridge: Bridge,
    task: JoinHandle<()>,
    rx: mpsc::Receiver<Message>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) fn launcher(
    runtime: Handle,
    manager: TerminalManager,
) -> impl Fn(Location) -> Box<dyn Shell> {
    move |location| {
        let title = location.title.clone().unwrap_or_else(|| {
            bruhs_models::logic::terminal::terminal_title(
                location.cwd.as_deref(),
                location.project.as_deref(),
            )
        });
        let manager = manager.clone();
        let cancelled = location
            .script
            .as_ref()
            .map(|_| Arc::new(AtomicBool::new(false)));
        let check = cancelled.clone();
        let launch = runtime.spawn_blocking(move || {
            let stopped = || {
                check
                    .as_ref()
                    .is_some_and(|flag| flag.load(Ordering::Acquire))
            };
            if stopped() {
                return Err("Script cancelled.".into());
            }
            let cwd = location.cwd.map(std::path::PathBuf::from);
            if let Some(path) = &cwd {
                if !path.canonicalize().is_ok_and(|actual| actual == *path) {
                    return Err(
                        "Project folder changed or is unavailable. Choose the folder again.".into(),
                    );
                }
            }
            let spec = TerminalSpec {
                cwd,
                project_name: location.project,
                title: location.title,
                cols: Some(location.cols),
                rows: Some(location.rows),
            };
            let info = match (location.prefill, location.script) {
                (Some(command), None) => manager.create_prefilled(spec, &command),
                (None, None) => manager.create(spec),
                (None, Some(command))
                    if spec.cwd.is_some()
                        && !command.trim().is_empty()
                        && !command.chars().any(char::is_control) =>
                {
                    let info = manager.create(spec).map_err(|e| e.to_string())?;
                    if stopped() {
                        manager.close(&info.id);
                        return Err("Script cancelled.".into());
                    }
                    if let Err(error) = manager.write(&info.id, format!("{command}\r").as_bytes()) {
                        manager.close(&info.id);
                        return Err(error.to_string());
                    }
                    Ok(info)
                }
                _ => return Err("Invalid project command.".into()),
            }
            .map_err(|e| e.to_string())?;
            Ok(Owner {
                script: check.is_some(),
                manager,
                id: info.id,
            })
        });
        Box::new(Pty {
            cancelled,
            runtime: runtime.clone(),
            title,
            launch: Some(launch),
            running: None,
            size: TermSize {
                cols: usize::from(location.cols),
                rows: usize::from(location.rows),
            },
            term: None,
            parser: Processor::new(),
            identity: DocumentId::default(),
            family: None,
            palette: screen::Palette::default(),
            frame: TextBuffer::default().snapshot(),
            pending: Vec::new(),
        })
    }
}

struct Pty {
    cancelled: Option<Arc<AtomicBool>>,
    runtime: Handle,
    title: String,
    launch: Option<JoinHandle<Result<Owner, String>>>,
    running: Option<Running>,
    size: TermSize,
    term: Option<Term<Bridge>>,
    parser: Processor,
    identity: DocumentId,
    family: Option<peel::FontFamily>,
    palette: screen::Palette,
    frame: TextSnapshot,
    pending: Vec<DocumentKey>,
}

fn phone_frame<T: EventListener>(id: &str, term: &Term<T>) -> Option<MobileConsole> {
    let session = Uuid::parse_str(id).ok()?;
    if session.is_nil() || id != session.to_string() {
        return None;
    }
    Some(MobileConsole {
        session,
        text: bruhs_terminal::visible_text(term, RESPONSE_BYTES - 128)?,
    })
}

fn phone_bytes(id: &str, session: Uuid, input: &TerminalInput, mode: TermMode) -> Option<Vec<u8>> {
    if session.is_nil() || id != session.to_string() || !input.valid() {
        return None;
    }
    let name = match input {
        TerminalInput::Text(text) => return Some(paste_bytes(text, mode)),
        TerminalInput::Enter => "enter",
        TerminalInput::Backspace => "backspace",
        TerminalInput::Tab => "tab",
        TerminalInput::Escape => "escape",
        TerminalInput::Interrupt => "c",
        TerminalInput::Up => "up",
        TerminalInput::Down => "down",
        TerminalInput::Left => "left",
        TerminalInput::Right => "right",
    };
    key_bytes(
        name,
        None,
        false,
        false,
        matches!(input, TerminalInput::Interrupt),
        mode,
    )
}

impl Drop for Pty {
    fn drop(&mut self) {
        if let Some(flag) = &self.cancelled {
            flag.store(true, Ordering::Release);
        }
        if let Some(launch) = &self.launch {
            launch.abort();
        }
    }
}

impl Pty {
    fn phone_target(&self) -> Option<(&Owner, &Term<Bridge>)> {
        let run = self.running.as_ref()?;
        if self.launch.is_some() || run.rx.is_closed() || run.task.is_finished() {
            return None;
        }
        Some((&run.owner, self.term.as_ref()?))
    }

    fn attach(&mut self, owner: Rc<Owner>) -> Result<(), String> {
        let attachment = owner.manager.attach(&owner.id).map_err(|e| e.to_string())?;
        let bridge = Bridge {
            owner: Rc::downgrade(&owner),
            title: Rc::default(),
        };
        let mut term = Term::new(
            Config {
                scrolling_history: 5000,
                ..Default::default()
            },
            &self.size,
            bridge.clone(),
        );
        self.parser = Processor::new();
        self.parser.advance(&mut term, &attachment.replay);
        self.term = Some(term);
        let (tx, rx) = mpsc::channel(64);
        let mut output = attachment.output;
        let task = self.runtime.spawn(async move {
            loop {
                let message = match output.recv().await {
                    Ok(chunk) => Message::Chunk(chunk),
                    Err(RecvError::Closed) => break,
                    Err(RecvError::Lagged(_)) => {
                        let _ = tx.send(Message::Lagged).await;
                        break;
                    }
                };
                if tx.send(message).await.is_err() {
                    break;
                }
            }
        });
        self.running = Some(Running {
            owner,
            bridge,
            rx,
            task,
        });
        self.apply_size()?;
        for key in std::mem::take(&mut self.pending) {
            self.input(key)?;
        }
        self.refresh();
        Ok(())
    }

    fn apply_size(&self) -> Result<(), String> {
        if let Some(r) = &self.running {
            let owner = &r.owner;
            owner
                .manager
                .resize(
                    &owner.id,
                    u16::try_from(self.size.cols).unwrap_or(u16::MAX),
                    u16::try_from(self.size.rows).unwrap_or(u16::MAX),
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn refresh(&mut self) {
        if let Some(term) = &self.term {
            self.frame = screen::render_with(term, &self.identity, self.family, self.palette);
        }
    }

    fn drain(&mut self, cx: &mut task::Context<'_>) -> Poll<Result<Status, String>> {
        if let Some(launch) = self.launch.as_mut() {
            let owner = task::ready!(Pin::new(launch).poll(cx)).map_err(|e| e.to_string())??;
            self.launch = None;
            self.attach(Rc::new(owner))?;
            return Poll::Ready(Ok(Status::Live));
        }
        let Some(run) = &mut self.running else {
            return Poll::Ready(Ok(Status::Ended));
        };
        let mut status = Status::Live;
        for i in 0..64 {
            match run.rx.poll_recv(cx) {
                Poll::Pending if i == 0 => return Poll::Pending,
                Poll::Pending => break,
                Poll::Ready(None) => {
                    status = Status::Ended;
                    break;
                }
                Poll::Ready(Some(Message::Lagged)) => {
                    let owner = run.owner.clone();
                    self.attach(owner)?;
                    return Poll::Ready(Ok(Status::Live));
                }
                Poll::Ready(Some(Message::Chunk(bytes))) => {
                    self.parser
                        .advance(self.term.as_mut().expect("attached PTY"), &bytes);
                }
            }
        }
        self.refresh();
        Poll::Ready(Ok(status))
    }
}

impl Shell for Pty {
    fn poll(&mut self, cx: &mut task::Context<'_>) -> Poll<Result<Status, String>> {
        let result = self.drain(cx);
        if matches!(result, Poll::Ready(Err(_) | Ok(Status::Ended))) {
            self.title = self.title();
            self.running = None;
            if matches!(result, Poll::Ready(Err(_))) {
                self.term = None;
            }
            self.pending.clear();
        }
        result
    }
    fn title(&self) -> String {
        self.running
            .as_ref()
            .and_then(|r| r.bridge.title.borrow().clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.title.clone())
    }
    fn phone_console(&self) -> Option<MobileConsole> {
        let (owner, term) = self.phone_target()?;
        owner.manager.get(&owner.id)?;
        phone_frame(&owner.id, term)
    }
    fn phone_input(&mut self, session: Uuid, input: &TerminalInput) -> Result<(), String> {
        let (owner, term) = self.phone_target().ok_or("The terminal is unavailable.")?;
        let bytes = phone_bytes(&owner.id, session, input, *term.mode())
            .ok_or("The terminal or input changed. Check the screen before sending.")?;
        owner
            .manager
            .write(&owner.id, &bytes)
            .map_err(|_| "Terminal input could not be delivered.".into())
    }
    fn set_font_family(&mut self, family: Option<peel::FontFamily>) {
        if self.family != family {
            self.family = family;
            self.refresh();
        }
    }
    fn set_colors(
        &mut self,
        dark: bool,
        background: peel::Rgb,
        foreground: peel::Rgb,
        cursor: peel::Rgb,
    ) {
        let next = screen::Palette {
            dark,
            background,
            foreground,
            cursor,
        };
        if self.palette != next {
            self.palette = next;
            self.refresh();
        }
    }

    fn background(&self) -> Option<peel::Rgb> {
        self.term
            .as_ref()
            .map(|term| self.palette.fill(term.colors()))
    }

    fn scrollback(&self) -> Option<(u16, u16)> {
        let term = self.term.as_ref()?;
        let grid = term.grid();
        if grid.history_size() == 0 || term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        Some((
            u16::try_from(grid.history_size()).ok()?,
            u16::try_from(grid.display_offset()).ok()?,
        ))
    }

    fn screen(&self) -> TextSnapshot {
        self.frame.clone()
    }
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String> {
        let next = TermSize {
            cols: usize::from(cols.max(2)),
            rows: usize::from(rows.max(1)),
        };
        if self.size == next {
            return Ok(());
        }
        self.size = next;
        if let Some(t) = &mut self.term {
            t.resize(next);
            self.refresh();
        }
        self.apply_size()
    }
    fn scroll(&mut self, lines: i32) -> Result<(), String> {
        let Some(term) = &mut self.term else {
            return Ok(());
        };
        let mode = *term.mode();
        if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            let Some(run) = &self.running else {
                return Ok(());
            };
            let key = if lines > 0 { "up" } else { "down" };
            let arrow = key_bytes(key, None, false, false, false, mode).expect("cursor key");
            let count = usize::try_from(lines.unsigned_abs().min(1024)).unwrap_or(0);
            let owner = &run.owner;
            owner
                .manager
                .write(&owner.id, &arrow.repeat(count))
                .map_err(|e| e.to_string())?;
        } else {
            term.scroll_display(Scroll::Delta(lines));
            self.refresh();
        }
        Ok(())
    }
    fn input(&mut self, key: DocumentKey) -> Result<(), String> {
        let (Some(run), Some(term)) = (&self.running, &mut self.term) else {
            if self.launch.is_some() && self.pending.len() < 256 {
                self.pending.push(key);
                return Ok(());
            }
            return Err("Terminal is not ready".into());
        };
        let mode = *term.mode();
        let bytes = match key {
            DocumentKey::Text(s) => s.into_bytes(),
            DocumentKey::Paste(s) => paste_bytes(&s, mode),
            DocumentKey::Key {
                name,
                shift,
                control,
                alt,
            } => {
                if shift
                    && !alt
                    && !control
                    && !mode.contains(TermMode::ALT_SCREEN)
                    && matches!(name.as_str(), "pageup" | "pagedown")
                {
                    term.scroll_display(if name == "pageup" {
                        Scroll::PageUp
                    } else {
                        Scroll::PageDown
                    });
                    self.refresh();
                    return Ok(());
                }
                let Some(bytes) = key_bytes(&name, None, shift, alt, control, mode) else {
                    return Ok(());
                };
                bytes
            }
        };
        let owner = &run.owner;
        owner
            .manager
            .write(&owner.id, &bytes)
            .map_err(|e| e.to_string())?;
        if term.grid().display_offset() != 0 {
            term.scroll_display(Scroll::Bottom);
            self.refresh();
        }
        Ok(())
    }
}
