//! The window owns the tabs. Hiding the drawer keeps the shells alive.
//! Closing a tab cancels its wakeup and drops the shell, even during startup.
use super::{appearance, dock, icons, Action, Sidebar};
mod page;
mod screen;
pub(crate) use screen::Colors;
mod workspace;
use bruhs_models::{
    mobile::{MobileConsole, TerminalInput, RESPONSE_BYTES},
    Uuid,
};
use peel::{
    button, column, document, label, row, spacer, Context, ControlStyle, DocumentKey, Rect,
    TextSnapshot, View,
};
use std::{
    cell::RefCell,
    future::poll_fn,
    rc::Rc,
    task::{self, Poll},
};

#[derive(Clone, Default)]
pub struct Location {
    pub cwd: Option<String>,
    pub project: Option<String>,
    pub cols: u16,
    pub rows: u16,
    /// The tab's title in place of the folder's.
    pub title: Option<String>,
    /// One line typed at the prompt and left for the user to run.
    pub prefill: Option<String>,
    /// A saved project command explicitly requested in a new terminal tab.
    pub script: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Starting,
    Live,
    Ended,
}

/// The desktop provides a nonblocking shell backed by its own PTY manager.
/// A pending poll must register the current waker. Dropping a shell closes it.
pub trait Shell {
    fn poll(&mut self, cx: &mut task::Context<'_>) -> Poll<Result<Status, String>>;
    fn input(&mut self, key: DocumentKey) -> Result<(), String>;
    fn resize(&mut self, cols: u16, rows: u16) -> Result<(), String>;
    fn scroll(&mut self, _lines: i32) -> Result<(), String> {
        Ok(())
    }
    /// Return only the bounded visible viewport of the current live PTY.
    fn phone_console(&self) -> Option<MobileConsole> {
        None
    }
    /// Write to this exact live PTY, without buffering input during startup.
    fn phone_input(&mut self, _session: Uuid, _input: &TerminalInput) -> Result<(), String> {
        Err(UNAVAILABLE.into())
    }
    fn scrollback(&self) -> Option<(u16, u16)> {
        None
    }
    fn set_colors(
        &mut self,
        _dark: bool,
        _background: peel::Rgb,
        _foreground: peel::Rgb,
        _cursor: peel::Rgb,
    ) {
    }
    fn background(&self) -> Option<peel::Rgb> {
        None
    }
    fn set_font_family(&mut self, _family: Option<peel::FontFamily>) {}
    fn screen(&self) -> TextSnapshot;
    fn title(&self) -> String;
}

pub(crate) type Launch = Box<dyn Fn(Location) -> Box<dyn Shell>>;
const STREAM: &str = "terminal-output";
const UNAVAILABLE: &str =
    "The terminal changed or is unavailable. Check the screen before sending.";

struct Tab {
    stop_for: Option<u64>,
    id: u64,
    location: Location,
    shell: Rc<RefCell<Box<dyn Shell>>>,
    status: Status,
    error: Option<String>,
}

impl Tab {
    fn listen(&self, cx: &mut Context<Action>) {
        let id = self.id;
        let shell = self.shell.clone();
        cx.local_for(
            STREAM,
            id,
            poll_fn(move |w| {
                shell
                    .borrow_mut()
                    .poll(w)
                    .map(|result| Action::Terminal(Event::Update(id, result)))
            }),
        );
    }
}

#[derive(Clone)]
pub(super) enum Event {
    Toggle,
    Workspace(workspace::Change),
    Show,
    Hide,
    New,
    Repeat,
    Close(u64),
    Select(u64),
    Input(DocumentKey),
    Scroll(i32),
    Update(u64, Result<Status, String>),
    Script(Location, Option<u64>),
    Prefilled { title: String, command: String },
}

#[derive(Default)]
pub(super) struct Drawer {
    pub launch: Option<Launch>,
    pub open: bool,
    tabs: Vec<Tab>,
    active: usize,
    serial: u64,
    grid: (u16, u16),
    side: bool,
    drawer: workspace::Height,
    pub(crate) movable: bool,
    scroll_binding: peel::ButtonBinding,
    scroll_id: u64,
}

impl Drawer {
    pub fn available(&self) -> bool {
        self.launch.is_some()
    }

    fn live_tab(&self) -> Option<&Tab> {
        self.tabs
            .get(self.active)
            .filter(|tab| tab.status == Status::Live)
    }

    pub(crate) fn phone_console(&self) -> Option<MobileConsole> {
        let shell = self.live_tab()?.shell.try_borrow().ok()?;
        let frame = shell.phone_console()?;
        let budget = RESPONSE_BYTES - 128;
        if frame.session.is_nil() || frame.text.len() > budget {
            return None;
        }
        let mut extra = budget - frame.text.len();
        for ch in frame.text.chars() {
            match ch {
                '\n' | '"' | '\\' => extra = extra.checked_sub(1)?,
                c if c.is_control() => return None,
                _ => {}
            }
        }
        Some(frame)
    }

    pub(crate) fn phone_input(
        &mut self,
        session: Uuid,
        input: &TerminalInput,
    ) -> Result<(), String> {
        if !input.valid()
            || self
                .phone_console()
                .is_none_or(|frame| frame.session != session)
        {
            return Err(UNAVAILABLE.into());
        }
        let tab = self.live_tab().ok_or(UNAVAILABLE)?;
        tab.shell
            .try_borrow_mut()
            .map_err(|_| UNAVAILABLE)?
            .phone_input(session, input)
    }

    fn add_tab(
        &mut self,
        mut location: Location,
        stop_for: Option<u64>,
        activate: bool,
        cx: &mut Context<Action>,
    ) {
        let Some(launch) = &self.launch else {
            return;
        };
        (location.cols, location.rows) = self.grid;
        self.serial += 1;
        let shell = launch(location.clone());
        location.script = None;
        let tab = Tab {
            stop_for,
            id: self.serial,
            shell: Rc::new(RefCell::new(shell)),
            location,
            status: Status::Starting,
            error: None,
        };
        tab.listen(cx);
        if activate {
            self.active = self.tabs.len();
        }
        self.tabs.push(tab);
    }

    fn remove_tab(&mut self, index: usize, cx: &mut Context<Action>) {
        cx.cancel_local_for(STREAM, self.tabs[index].id);
        self.tabs.remove(index);
        if index < self.active || self.active == self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
    }

    pub(crate) fn background_script(
        &mut self,
        location: Location,
        stop_for: Option<u64>,
        cx: &mut Context<Action>,
    ) {
        self.add_tab(location, stop_for, false, cx);
    }

    pub(crate) fn stop_scripts(&mut self, owner: u64, cx: &mut Context<Action>) -> bool {
        let before = self.tabs.len();
        for index in (0..before).rev() {
            if self.tabs[index].stop_for == Some(owner) {
                self.remove_tab(index, cx);
            }
        }
        before != self.tabs.len()
    }

    fn event(
        &mut self,
        event: Event,
        location: impl FnOnce() -> Location,
        standalone: bool,
        cx: &mut Context<Action>,
    ) {
        if !self.available() {
            return;
        }
        match event {
            Event::Workspace(_) => return,
            Event::Hide | Event::Toggle if self.open => {
                self.open = false;
                cx.focus("draft");
                return;
            }
            Event::Hide => return,
            Event::Toggle | Event::Show if !self.tabs.is_empty() => {}
            Event::New
            | Event::Repeat
            | Event::Toggle
            | Event::Show
            | Event::Script(..)
            | Event::Prefilled { .. } => {
                let location = if matches!(event, Event::Repeat) {
                    self.tabs
                        .get(self.active)
                        .map_or_else(location, |t| Location {
                            title: None,
                            prefill: None,
                            ..t.location.clone()
                        })
                } else {
                    location()
                };
                let stop_for = if let Event::Script(_, owner) = event {
                    owner
                } else {
                    None
                };
                self.add_tab(location, stop_for, true, cx);
            }
            Event::Update(id, result) => {
                let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) else {
                    return;
                };
                match result {
                    Ok(status) => tab.status = status,
                    Err(reason) => {
                        tab.error = Some(reason);
                        tab.status = Status::Ended;
                    }
                }
                if tab.status != Status::Ended {
                    tab.listen(cx);
                }
                return;
            }
            Event::Input(_) | Event::Scroll(_) => {
                if self.open || standalone {
                    if let Some(tab) = self.tabs.get_mut(self.active).filter(|t| {
                        t.status != Status::Ended
                            || (matches!(event, Event::Scroll(_))
                                && t.shell.borrow().scrollback().is_some())
                    }) {
                        let mut shell = tab.shell.borrow_mut();
                        tab.error = match event {
                            Event::Input(key) => shell.input(key),
                            Event::Scroll(lines) => shell.scroll(lines),
                            _ => unreachable!(),
                        }
                        .err();
                    }
                }
                return;
            }
            Event::Select(id) => {
                let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
                    return;
                };
                self.active = index;
            }
            Event::Close(id) => {
                let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
                    return;
                };
                self.remove_tab(index, cx);
            }
        }
        if !standalone {
            self.open = true;
        }
        cx.focus(if self.tabs.is_empty() {
            "terminal-new"
        } else {
            "terminal"
        });
    }

    fn height(&self, bounds: Rect) -> u16 {
        use bruhs_models::num::ToIntSaturating;
        if self.side {
            (bounds.height - 44.).max(56.).to_u16_saturating()
        } else {
            self.drawer.visible(bounds)
        }
    }

    fn extra_header(&self, width: f64) -> u16 {
        if cfg!(target_os = "macos") && width < 300. && !self.tabs.is_empty() {
            32
        } else {
            0
        }
    }

    pub fn chat_bounds(&self, mut bounds: Rect) -> Rect {
        if self.open && !self.side {
            bounds.height = (bounds.height - f64::from(self.height(bounds))).max(0.);
        }
        bounds
    }

    pub fn prepare(&mut self, bounds: Rect, width: f64, side: bool) -> bool {
        self.fit(bounds, width, side, self.open)
    }

    fn fit(&mut self, bounds: Rect, width: f64, side: bool, visible: bool) -> bool {
        self.side = side;
        if side {
            self.cancel_resize_if_covered(true);
        }
        use bruhs_models::num::ToIntSaturating;
        let cols = ((width - 48.) / 7.2)
            .floor()
            .clamp(2., 1000.)
            .to_u16_saturating();
        let rows = (self
            .height(bounds)
            .saturating_sub(54 + self.extra_header(width))
            / 17)
            .max(1);
        self.grid = (cols, rows);
        if !visible {
            return false;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        if self.scroll_id != tab.id {
            self.scroll_id = tab.id;
            self.scroll_binding = peel::ButtonBinding::default();
        }
        let changed = (tab.location.cols, tab.location.rows) != self.grid;
        let mut shell = tab.shell.borrow_mut();
        let colors = appearance::Desktop::current().terminal;
        shell.set_colors(
            colors.dark,
            colors.background,
            colors.foreground,
            colors.cursor,
        );
        shell.set_font_family(appearance::terminal_font());
        if changed {
            if let Err(error) = shell.resize(cols, rows) {
                tab.error = Some(error);
                return false;
            }
            (tab.location.cols, tab.location.rows) = self.grid;
        }
        changed && tab.status == Status::Live
    }

    pub fn panel(&self, bounds: Rect, width: f64) -> Option<View<Action>> {
        self.open.then(|| self.body(bounds, width, false))
    }

    fn body(&self, bounds: Rect, width: f64, standalone: bool) -> View<Action> {
        let theme = appearance::theme();
        let action = Action::Terminal;
        let mut header = Vec::new();
        let mut tabs = None;
        let mut contents = Vec::new();
        if let Some(tab) = self.tabs.get(self.active) {
            let shell = tab.shell.borrow();
            let keys = [
                "terminal-tab",
                "terminal-tab-2",
                "terminal-tab-3",
                "terminal-tab-4",
            ];
            let count = if width >= 960. {
                4
            } else if width >= 680. {
                2
            } else {
                1
            };
            let start = (self.active + 1).saturating_sub(count);
            if self.active > 0 {
                header.push(
                    button(
                        "terminal-before",
                        "Previous terminal",
                        action(Event::Select(self.tabs[self.active - 1].id)),
                    )
                    .width(28)
                    .height(24)
                    .icon(appearance::icon(icons::CHEVRON_LEFT, "").bytes),
                );
            }
            for (index, (key, item)) in keys
                .into_iter()
                .zip(self.tabs.iter().skip(start).take(count))
                .enumerate()
            {
                let mut b = button(
                    key,
                    item.shell.borrow().title(),
                    action(Event::Select(item.id)),
                )
                .radio_group("terminal-tabs", item.id == tab.id)
                .control_style(appearance::frameless(format!(
                    "{}, terminal {} of {}, {}",
                    item.shell.borrow().title(),
                    start + index + 1,
                    self.tabs.len(),
                    item.status.label()
                )))
                .height(24);
                if item.id == tab.id {
                    b = b.background(theme.selection).corner_radius(4);
                }
                header.push(b);
            }
            if self.active + 1 < self.tabs.len() {
                header.push(
                    button(
                        "terminal-after",
                        "Next terminal",
                        action(Event::Select(self.tabs[self.active + 1].id)),
                    )
                    .width(28)
                    .height(24)
                    .icon(appearance::icon(icons::CHEVRON_RIGHT, "").bytes),
                );
            }
            header.push(
                button(
                    "terminal-close",
                    "Close terminal",
                    action(Event::Close(tab.id)),
                )
                .width(28)
                .height(24)
                .icon(appearance::icon(icons::CLOSE, "").bytes),
            );
            if self.extra_header(width) > 0 {
                tabs = Some(std::mem::take(&mut header));
            }
            if cfg!(target_os = "macos") {
                header.push(workspace::cite_button());
            }
            if width >= 580. {
                header.push(
                    label("terminal-status", tab.status.label())
                        .width(116)
                        .control_style(ControlStyle {
                            text: theme.secondary,
                            ..Default::default()
                        }),
                );
            }
            if tab.status == Status::Ended && width >= 680. {
                header.push(
                    button(
                        "terminal-restart-here",
                        "New shell here",
                        action(Event::Repeat),
                    )
                    .width(132)
                    .height(24),
                );
            }
            if let Some(reason) = &tab.error {
                contents.push(label("terminal-error", reason.as_str()).height(24));
            }
            let height = self
                .height(bounds)
                .saturating_sub(self.extra_header(width))
                .saturating_sub(if tab.error.is_some() { 57 } else { 33 });
            contents.push(self.screen_view(&**shell, height));
        } else {
            header.push(label("terminal-title", "Terminal"));
            contents.push(spacer());
            contents.push(button("terminal-start", "New terminal", action(Event::New)).height(32));
            contents.push(spacer());
        }
        header.push(
            button("terminal-new", "New terminal here", action(Event::Repeat))
                .width(28)
                .height(24)
                .icon(appearance::icon(icons::PLUS, "").bytes),
        );
        if !standalone {
            if cfg!(target_os = "macos") {
                self.workspace_actions(&mut header, bounds, width);
            }
            header.push(
                button("terminal-hide", "Hide terminal", action(Event::Hide))
                    .width(28)
                    .height(24)
                    .icon(appearance::icon(icons::CHEVRON_DOWN, "").bytes),
            );
        }
        let bar = |items: Vec<View<Action>>| row(items).padding(4).gap(4).center_items().height(32);
        let mut body = vec![self.drawer.edge(!self.side && !standalone, theme.surface)];
        body.extend(tabs.map(bar));
        body.push(bar(header));
        body.push(column(contents).gap(0));
        column(body)
            .gap(0)
            .height(self.height(bounds))
            .background(theme.window)
    }
}

impl Sidebar {
    pub(super) fn terminal_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let standalone = self.dock.page == dock::Page::Terminal;
        if let Event::Workspace(change) = event {
            return self.terminal_workspace(change, cx);
        }
        let event = match event {
            Event::Toggle if standalone => Event::Show,
            Event::Hide if standalone => return,
            event => event,
        };
        if self.panel.side_terminal() && matches!(event, Event::Toggle | Event::Hide) {
            self.close_panel(cx);
            self.prepare_panel(self.panel.bounds);
            if matches!(event, Event::Hide) {
                return;
            }
        }
        let prefilled = match &event {
            Event::Script(location, _) => Some(location.clone()),
            Event::Prefilled { title, command } => Some(Location {
                title: Some(title.clone()),
                prefill: Some(command.clone()),
                ..Location::default()
            }),
            _ => None,
        };
        let location = || {
            if let Some(location) = prefilled {
                return location;
            }
            self.threads[&self.current]
                .project
                .map(|index| {
                    let p = &self.projects[index];
                    Location {
                        cwd: Some(p.path.clone()),
                        project: Some(p.name.clone()),
                        ..Location::default()
                    }
                })
                .unwrap_or_default()
        };
        self.terminal.event(event, location, standalone, cx);
        self.phone_terminal_changed();
    }
}

#[cfg(test)]
mod phone_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::{desktop_with_files, DesktopServices, FileStore};
    use peel::{Control, Input, Session, TextBuffer};
    use std::{cell::Cell, task::Waker};

    #[derive(Default)]
    struct Port {
        next: RefCell<Option<Result<Status, String>>>,
        ready: RefCell<Option<Waker>>,
        received: RefCell<Vec<DocumentKey>>,
        closed: Cell<bool>,
    }

    struct Pending(Rc<Port>);
    impl Drop for Pending {
        fn drop(&mut self) {
            self.0.closed.set(true);
        }
    }
    impl Shell for Pending {
        fn poll(&mut self, cx: &mut task::Context<'_>) -> Poll<Result<Status, String>> {
            if let Some(next) = self.0.next.take() {
                return Poll::Ready(next);
            }
            self.0.ready.replace(Some(cx.waker().clone()));
            Poll::Pending
        }
        fn title(&self) -> String {
            "Test shell".into()
        }
        fn screen(&self) -> TextSnapshot {
            TextBuffer::default().snapshot()
        }
        fn resize(&mut self, _: u16, _: u16) -> Result<(), String> {
            Ok(())
        }
        fn input(&mut self, key: DocumentKey) -> Result<(), String> {
            self.0.received.borrow_mut().push(key);
            Ok(())
        }
    }

    #[test]
    fn terminal_background_failure_and_stale_wake_do_not_steal_input() {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let ports = Rc::new(RefCell::new(Vec::new()));
        let launches = ports.clone();
        let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
        let services = DesktopServices::from(files).with_terminal(move |loc| {
            assert_eq!(loc.cwd.as_deref(), root.to_str());
            assert!(loc.cols > 0 && loc.rows > 0);
            let port = Rc::new(Port::default());
            launches.borrow_mut().push(port.clone());
            Box::new(Pending(port))
        });
        let model = desktop_with_files(
            None,
            Some(dir.path()),
            "codex/fixture".into(),
            |_| panic!("catalog"),
            None,
            services,
            |_| panic!("submitted"),
        )
        .unwrap();
        let mut ui = Session::new(model, 1280., 740.);
        assert!(ports.borrow().is_empty());
        assert!(ui.input("draft", Input::Edit("keep 🍊".into())));
        for key in ["terminal-toggle", "terminal-new"] {
            assert!(ui.input(key, Input::Activate));
            ui.poll_local(|| {});
            assert_eq!(ui.take_focus(), Some("terminal"));
        }
        let first = ports.borrow()[0].clone();
        let second = ports.borrow()[1].clone();
        first.next.replace(Some(Err("startup failed".into())));
        first.ready.take().unwrap().wake();
        ui.poll_local(|| {});
        assert!(ui.node("terminal-error").is_none());
        assert_eq!(ui.take_focus(), None);
        let key = DocumentKey::Paste("second only".into());
        assert!(ui.input("terminal", Input::DocumentKey(key.clone())));
        assert_eq!(*second.received.borrow(), [key]);
        assert!(first.received.borrow().is_empty());
        let late = second.ready.take().unwrap();
        assert!(ui.input("terminal-close", Input::Activate));
        assert!(second.closed.get(), "startup job retained a closed tab");
        assert_eq!(
            ui.node("terminal-error").unwrap().control.name(),
            "startup failed"
        );
        assert!(ui.input("terminal-hide", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        late.wake();
        ui.poll_local(|| {});
        assert_eq!(ui.take_focus(), None);
        assert!(ui.node("terminal").is_none());
        assert!(
            matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="keep 🍊")
        );
        drop(ui);
        assert!(first.closed.get());
    }
}
