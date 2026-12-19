use crate::{Control, Key, Rect, Role, View};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Weak},
};

#[path = "runtime_drag.rs"]
mod drag;
#[path = "runtime_range.rs"]
mod range;
pub use drag::{RowPointer, RowPreview};
pub use range::ViewportPointer;
#[path = "runtime_alert.rs"]
mod alert;
#[path = "runtime_local.rs"]
mod local;
#[path = "runtime_shortcut.rs"]
mod shortcut;
pub use alert::{Alert, Delivery};
pub use shortcut::{ShortcutFocus, ShortcutPress, ShortcutRelease};

/// A desktop shortcut with the primary modifier, Alt, or both.
/// Alt without the primary modifier is reserved for native text input in editors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    /// Command on macOS and Control on Windows and Linux.
    pub primary: bool,
    pub key: ShortcutKey,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutKey {
    Character(char),
    Up,
    Down,
    Left,
    Right,
    Enter,
    Tab,
    Escape,
    Backspace,
    Home,
    End,
    Insert,
    Delete,
    PageUp,
    PageDown,
    /// F1 through F24, numbered from one.
    Function(u8),
}

impl ShortcutKey {
    /// Canonical key spelling for shortcut lookup or recording. The scratch
    /// space holds one UTF-8 character. Unsupported function keys return None.
    pub fn name(self, scratch: &mut [u8; 4]) -> Option<&str> {
        const FUNCTIONS: [&str; 24] = [
            "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12", "f13",
            "f14", "f15", "f16", "f17", "f18", "f19", "f20", "f21", "f22", "f23", "f24",
        ];
        Some(match self {
            Self::Character(' ') => "space",
            Self::Character(ch) if !ch.is_control() => ch.to_ascii_lowercase().encode_utf8(scratch),
            Self::Character(_) => return None,
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::Enter => "enter",
            Self::Tab => "tab",
            Self::Escape => "escape",
            Self::Backspace => "backspace",
            Self::Home => "home",
            Self::End => "end",
            Self::Insert => "insert",
            Self::Delete => "delete",
            Self::PageUp => "pageup",
            Self::PageDown => "pagedown",
            Self::Function(n) => *FUNCTIONS.get(usize::from(n.checked_sub(1)?))?,
        })
    }
}

impl Shortcut {
    /// Construct a primary shortcut, normalizing shifted letters and brackets.
    pub fn character(ch: char, shift: bool, alt: bool) -> Self {
        let key = match ch {
            '{' if shift => '[',
            '}' if shift => ']',
            _ => ch.to_ascii_lowercase(),
        };
        Self {
            primary: true,
            key: ShortcutKey::Character(key),
            shift,
            alt,
        }
    }
}

/// A single transient surface in window coordinates. While presented, only
/// its controls receive input. Desktop hosts retain the covered editors.
pub struct Dialog<A> {
    pub bounds: Rect,
    pub body: View<A>,
    pub dismiss: A,
}

/// Draw the window content beneath the native macOS title bar.
/// Other platforms keep their normal window decorations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleBar {
    /// Top-left offset of the close button in logical points.
    pub buttons: (u16, u16),
    /// Width to reserve for the window controls in the top row.
    pub leading: u16,
}

pub trait App: 'static {
    type Action: Clone + Send + 'static;
    /// Opt into integrated window controls. Read once at window creation.
    fn title_bar(&self) -> Option<TitleBar> {
        None
    }
    /// Reserve this much space at the leading edge of the first row.
    /// The host releases the space while the window is in full screen.
    fn set_title_bar_inset(&mut self, _leading: u16) {}
    /// Keep one desktop editor alive while navigating to another page.
    /// Return its key and document ID only while absent. The editor retains
    /// selection and undo history, but receives no input on the other page.
    fn suspended_editor(&self) -> Option<(Key, u64)> {
        None
    }

    /// Handle Escape inside a group of controls after any field-specific
    /// cancel action and before the enclosing dialog is dismissed.
    fn cancel(&self, _focus: Key) -> Option<Self::Action> {
        None
    }
    /// A fresh, unmodified ASCII letter or digit outside text input, local
    /// access-key groups and dialogs. Return None to preserve native behavior.
    fn page_key(&self, _ch: char, _focus: Option<Key>) -> Option<Self::Action> {
        None
    }
    /// Handle an unmodified printable ASCII key inside the current dialog.
    /// Text entry and local access keys take precedence. Return None to
    /// preserve native behavior. Page shortcuts remain suspended.
    fn dialog_key(&self, _ch: char, _focus: Option<Key>) -> Option<Self::Action> {
        None
    }

    /// Return an action to claim this shortcut. Otherwise native editing and
    /// menu handling continue. Focus is the current native responder's key.
    fn shortcut(&self, _shortcut: Shortcut, _focus: Option<Key>) -> Option<Self::Action> {
        None
    }
    /// Override for push-to-talk or other commands that need an editor
    /// selection or a matching release after the first responder changes.
    /// The reader returns only validated UTF-8 ranges from mounted editors.
    fn shortcut_press(
        &self,
        shortcut: Shortcut,
        focus: Option<ShortcutFocus>,
        _selection: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
    ) -> Option<ShortcutPress<Self::Action>> {
        self.shortcut(shortcut, focus.map(|f| f.key))
            .map(ShortcutPress::Action)
    }
    /// Run once before the first view. Queue work here instead of starting
    /// background jobs from a view that can be rebuilt on each resize.
    fn start(&mut self, _cx: &mut Context<Self::Action>) {}
    /// Window or UIKit scene activation. Release capture sessions when
    /// leaving the foreground.
    fn activation_changed(&mut self, _active: bool, _cx: &mut Context<Self::Action>) {}
    /// Turn an incoming platform URL into a review action. Unknown links are ignored.
    fn open_url(&self, _url: &str) -> Option<Self::Action> {
        None
    }
    /// Turn a clicked banner's [`crate::Alert::target`] into an action.
    /// Unknown targets are ignored.
    fn alert_activated(&self, _target: &str) -> Option<Self::Action> {
        None
    }
    /// Choose the window's initial appearance. By default use the system theme.
    fn theme(&self) -> Option<crate::Theme> {
        None
    }
    /// Default presentation for ordinary text inputs. Plain fields, inline
    /// row titles and controls with an explicit style keep their own appearance.
    /// The background is the closest fill in the view tree, or None at the window root.
    fn input_style(
        &self,
        _multiline: bool,
        _background: Option<crate::Rgb>,
    ) -> Option<crate::ControlStyle> {
        None
    }
    /// Opt into persistent themed overlays for overflowing AppKit lists,
    /// text editors and documents. By default the host uses system scrollbars.
    fn scrollbar_style(&self) -> Option<crate::ScrollbarStyle> {
        None
    }
    /// UIKit reports the scene's preferred appearance at layout and on a change.
    /// A fixed-theme application can ignore it.
    fn system_appearance_changed(&mut self, _dark: bool) {}
    /// UIKit normally reserves the full safe area. A bottom dock with its
    /// own home-indicator padding can cap the extra inset. This never
    /// reduces the space reserved for a visible software keyboard.
    fn bottom_safe_area_limit(&self) -> Option<u16> {
        None
    }
    /// Reconcile layout-dependent state before choosing the dialog or main
    /// view. Called once per commit, including initial layout and resizes.
    /// Keep this independent of the number of offscreen items.
    fn prepare_view(&mut self, _bounds: Rect) {}
    /// Return an active dialog before building the regular view. Model
    /// updates continue while it is open. Dismissal rebuilds the main view.
    fn dialog(&self, _bounds: Rect) -> Option<Dialog<Self::Action>> {
        None
    }
    /// Tint above the covered view on hosts that keep it visible (AppKit).
    /// Alpha ranges from 0 for an undimmed menu to 255 for an opaque cover.
    /// None keeps the host default. Input stays confined to the dialog.
    fn dialog_backdrop(&self) -> Option<(crate::Rgb, u8)> {
        None
    }
    /// The list row an open dialog hangs from, such as a picker opened from
    /// the row's menu or one of its quick actions, by list key and row ID.
    /// AppKit keeps that row's actions revealed while it is returned.
    fn dialog_row(&self) -> Option<(Key, u64)> {
        None
    }
    fn view(&self) -> View<Self::Action>;
    /// Override for responsive layouts. Bounds exclude platform insets.
    fn view_for(&self, _bounds: Rect) -> View<Self::Action> {
        self.view()
    }
    fn update(&mut self, action: Self::Action, cx: &mut Context<Self::Action>);
}

/// Input for a focused document. Named keys use lowercase names such
/// as "enter" and "pageup". Text preserves the keyboard layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentKey {
    Text(String),
    Paste(String),
    Key {
        name: String,
        shift: bool,
        alt: bool,
        control: bool,
    },
}

/// Input resolved to a mounted control. Row input carries an ID, never an index.
#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Divider(crate::DividerEvent),
    DocumentKey(DocumentKey),
    Edit(String),
    EditRow,
    DoubleClick(u64),
    Blur,
    Cancel,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Select(u64),
    /// Change a specific row's checkbox to the requested state.
    Check(u64, bool),
    /// Keyboard equivalent for the currently selected row.
    ToggleCheck,
    Activate,
    Open(u64),
    Extend,
    ExtendOpen(u64),
    ContextMenu(u64, Key),
}

pub struct Node<A> {
    pub scroll: Option<Key>,
    /// The list whose scrolling header holds this control, laid out in
    /// window points over the list's leading band.
    pub header_of: Option<Key>,
    pub key: Key,
    pub bounds: Rect,
    pub control: Control<A>,
    pub selected: Option<u64>,
    retained: Option<u64>,
    /// Keep a mounted list's viewport when selection changes externally.
    pub preserve_scroll: bool,
    /// Last commit that changed this control's native presentation.
    /// Compare only within a session and key. Always handle frame, theme,
    /// scale and mount changes separately. Input routes use the current node.
    pub presentation_revision: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    Read(Key),
    Submission(Key),
    FilePrompt,
}

#[derive(Default)]
struct Owner {
    #[cfg(any(
        test,
        all(feature = "native", any(target_os = "linux", target_os = "windows"))
    ))]
    waiting: std::sync::OnceLock<std::sync::mpsc::Sender<()>>,
}

/// The desktop host presents one native multi-file chooser at a time.
/// Cancellation returns an empty selection. No paths are read by Peel.
pub type FileSelection = std::io::Result<Vec<std::path::PathBuf>>;

/// Whether [`Context::pick_folder`] can show a chooser on this host.
pub const FOLDER_PICKER: bool = cfg!(any(target_os = "macos", target_os = "linux"));

pub struct FilePrompt<A> {
    pub suggested_name: Option<&'static str>,
    pub title: &'static str,
    /// Choose one folder instead of files.
    pub folder: bool,
    owner: Weak<Owner>,
    respond: Box<dyn FnOnce(FileSelection) -> A + Send>,
}

impl<A> FilePrompt<A> {
    pub fn finish(self, files: FileSelection) -> Option<Completion<A>> {
        self.owner.upgrade()?;
        Some(Completion {
            key: Slot::FilePrompt,
            owner: self.owner,
            unless_focused: None,
            action: (self.respond)(files),
        })
    }
}

/// A background operation with a result bound to its original session.
pub struct Request<A> {
    key: Slot,
    owner: Weak<Owner>,
    delay: Option<std::time::Duration>,
    unless_focused: Option<Key>,
    work: Box<dyn FnOnce() -> A + Send>,
}

/// Opaque result. Only the originating session can accept it, and only once.
pub struct Completion<A> {
    key: Slot,
    owner: Weak<Owner>,
    unless_focused: Option<Key>,
    action: A,
}

impl<A> Request<A> {
    /// Native hosts wait for this interval before running a timer. Tests
    /// can deliver it immediately or simulate cancellation deterministically.
    pub fn delay(&self) -> Option<std::time::Duration> {
        self.delay
    }

    /// The key a read, timer or submission was scheduled under, so a test
    /// can tell a recurring timer from the work it is checking.
    pub fn key(&self) -> Option<Key> {
        match self.key {
            Slot::Read(key) | Slot::Submission(key) => Some(key),
            Slot::FilePrompt => None,
        }
    }

    #[cfg(any(
        test,
        all(feature = "native", any(target_os = "linux", target_os = "windows"))
    ))]
    pub(crate) fn run_on_worker(self) -> Option<Completion<A>> {
        if let Some(delay) = self.delay {
            use std::sync::mpsc;
            let (cancel, wait) = mpsc::channel();
            self.owner
                .upgrade()?
                .waiting
                .set(cancel)
                .expect("one worker per timer");
            if wait.recv_timeout(delay) != Err(mpsc::RecvTimeoutError::Timeout) {
                return None;
            }
        }
        self.run()
    }

    pub fn run(self) -> Option<Completion<A>> {
        self.owner.upgrade()?;
        let action = (self.work)();
        self.owner.upgrade()?;
        Some(Completion {
            key: self.key,
            owner: self.owner,
            unless_focused: self.unless_focused,
            action,
        })
    }
}

#[test]
fn folder_prompts_ask_for_one_folder_and_share_the_single_chooser() {
    struct Chooser(Vec<String>);
    impl App for Chooser {
        type Action = Option<String>;
        fn view(&self) -> View<Option<String>> {
            crate::label("chosen", self.0.join(","))
        }
        fn update(&mut self, action: Option<String>, cx: &mut Context<Option<String>>) {
            match action {
                Some(path) => self.0.push(path),
                None => {
                    let first = cx.pick_folder("Folder", |picked| {
                        picked
                            .ok()
                            .and_then(|paths| paths.into_iter().next())
                            .map(|path| path.display().to_string())
                    });
                    let second = cx.pick_folder("Again", |_| None);
                    self.0.push(format!("{first}:{second}"));
                }
            }
        }
    }
    let mut ui = Session::new(Chooser(Vec::new()), 100., 100.);
    ui.dispatch(None);
    let prompt = ui.take_file_prompt();
    if !FOLDER_PICKER {
        assert!(prompt.is_none());
        assert_eq!(ui.model().0, ["false:false"]);
        return;
    }
    assert_eq!(ui.model().0, ["true:false"]);
    let prompt = prompt.unwrap();
    assert!(prompt.folder);
    assert_eq!(prompt.title, "Folder");
    assert!(ui.complete(prompt.finish(Ok(vec!["/picked".into()])).unwrap()));
    assert_eq!(ui.model().0[1], "/picked");
}

#[test]
fn cancelling_a_timer_releases_the_sleeping_worker() {
    use std::{sync::mpsc, time::Duration};
    struct Clock;
    impl App for Clock {
        type Action = ();
        fn view(&self) -> View<()> {
            crate::label("time", "Time")
        }
        fn start(&mut self, cx: &mut Context<()>) {
            cx.after("deadline", Duration::from_secs(60), ());
        }
        fn update(&mut self, (): (), cx: &mut Context<()>) {
            cx.cancel("deadline");
        }
    }
    let mut ui = Session::new(Clock, 100., 100.);
    let timer = ui.take_requests().pop().unwrap();
    assert_eq!(timer.key(), Some("deadline"));
    let (tx, rx) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        tx.send(false).unwrap();
        tx.send(timer.run_on_worker().is_none()).unwrap();
    });
    assert!(!rx.recv().unwrap());
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(30)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    ui.dispatch(());
    assert_eq!(rx.recv_timeout(Duration::from_secs(2)), Ok(true));
    worker.join().unwrap();
}

#[cfg(all(feature = "native", any(target_os = "ios", target_os = "macos")))]
impl<A: Send + 'static> Request<A> {
    pub(crate) fn dispatch_on_apple(self, deliver: impl FnOnce(Completion<A>) + Send + 'static) {
        if let Some(delay) = self.delay {
            let when = dispatch2::DispatchTime::try_from(delay).expect("bounded delay");
            dispatch2::DispatchQueue::main()
                .after(when, move || {
                    if let Some(result) = self.run() {
                        deliver(result);
                    }
                })
                .expect("enqueue Peel timer");
            return;
        }
        std::thread::Builder::new()
            .name("peel-worker".into())
            .stack_size(2 * 1024 * 1024)
            .spawn(move || {
                let result = objc2::rc::autoreleasepool(|_| self.run());
                if let Some(result) = result {
                    dispatch2::DispatchQueue::main().exec_async(move || deliver(result));
                }
            })
            .expect("start Peel worker");
    }
}

type ClipboardWriter = Box<dyn Fn(&str) -> bool>;

pub struct Context<A> {
    menu_anchor: Option<Rect>,
    button_anchor: Option<Rect>,
    row_menu: Option<(Key, u64)>,
    file_prompt: Option<FilePrompt<A>>,
    clipboard: Option<ClipboardWriter>,
    read_clipboard: Option<Box<dyn Fn() -> Option<String>>>,
    actions: VecDeque<A>,
    owners: HashMap<Slot, Arc<Owner>>,
    work: Vec<Request<A>>,
    local: HashMap<(Key, Option<u64>), local::Local<A>>,
    ready: Option<Arc<std::sync::Mutex<local::Ready>>>,
    focus: Option<Key>,
    placement: Option<Placement>,
    selections: HashMap<Key, (u64, bool)>,
    kept: Vec<Key>,
    alerts: alert::Alerts,
}

enum Placement {
    Select(std::ops::Range<usize>),
    Edit(Box<crate::edit::TextEdit>),
}

impl<A> Context<A> {
    /// Bounds of the button that started this update, in window points.
    /// Scrolling hosts own the offset inside scroll areas, so those
    /// buttons have no window anchor until the host reports it with
    /// `Session::set_scroll_offset`.
    pub fn button_anchor(&self) -> Option<Rect> {
        self.button_anchor
    }

    /// Visible row that opened a native context menu, in window points.
    /// Only set while delivering the menu action on hosts with row geometry.
    pub fn menu_anchor(&self) -> Option<Rect> {
        self.menu_anchor
    }

    /// Ask the host to open the context menu of row `id` in list `key` once
    /// this update is drawn, as its menu button would. Hosts without row
    /// menus, and rows without commands, ignore the request.
    pub fn open_row_menu(&mut self, key: Key, id: u64) {
        self.row_menu = Some((key, id));
    }

    /// Request a native chooser on macOS, Linux or Windows. The result
    /// belongs to this session even if the user switches views meanwhile.
    #[must_use]
    pub fn pick_files(
        &mut self,
        title: &'static str,
        respond: impl FnOnce(FileSelection) -> A + Send + 'static,
    ) -> bool {
        if self.owners.contains_key(&Slot::FilePrompt) {
            return false;
        }
        let owner = self.owners.entry(Slot::FilePrompt).or_default();
        self.file_prompt = Some(FilePrompt {
            suggested_name: None,
            title,
            folder: false,
            owner: Arc::downgrade(owner),
            respond: Box::new(respond),
        });
        true
    }
    /// Request a destination on hosts supporting save dialogs. Returns false
    /// on unsupported hosts or when another dialog owns the window.
    #[must_use]
    pub fn save_file(
        &mut self,
        name: &'static str,
        respond: impl FnOnce(FileSelection) -> A + Send + 'static,
    ) -> bool {
        if !cfg!(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux"
        )) || !self.pick_files("Save", respond)
        {
            return false;
        }
        if let Some(prompt) = &mut self.file_prompt {
            prompt.suggested_name = Some(name);
        }
        true
    }

    /// Request one folder from a native chooser. Returns false on hosts
    /// without one or when another dialog owns the window.
    #[must_use]
    pub fn pick_folder(
        &mut self,
        title: &'static str,
        respond: impl FnOnce(FileSelection) -> A + Send + 'static,
    ) -> bool {
        if !FOLDER_PICKER || !self.pick_files(title, respond) {
            return false;
        }
        if let Some(prompt) = &mut self.file_prompt {
            prompt.folder = true;
        }
        true
    }

    /// Deliver after the current action returns, before committing the next view.
    pub fn emit(&mut self, action: A) {
        self.actions.push_back(action);
    }

    pub fn focus(&mut self, key: Key) {
        self.focus = Some(key);
        self.placement = None;
    }

    /// Focus a desktop editor and place the caret at a UTF-8 byte boundary
    /// in the next committed value. Invalid offsets leave selection alone.
    pub fn focus_at(&mut self, key: Key, byte: usize) {
        self.focus_selection(key, byte..byte);
    }

    /// Restore a UTF-8 range in the next committed editor value.
    pub fn focus_selection(&mut self, key: Key, selection: std::ops::Range<usize>) {
        self.focus = Some(key);
        self.placement = Some(Placement::Select(selection));
    }

    /// Restore selection after a user edit made outside the editor. Commit the
    /// resulting text in the model too. A retained host can then apply just
    /// the replacement through its native undo system.
    pub fn focus_after_edit(&mut self, key: Key, edit: crate::edit::TextEdit) {
        self.focus = Some(key);
        self.placement = Some(Placement::Edit(Box::new(edit)));
    }

    /// Read plain text on explicit paste. Headless hosts provide no clipboard by default.
    pub fn paste_text(&self) -> Option<String> {
        self.read_clipboard.as_ref()?()
    }

    /// Copy plain text during an explicit user action. Returns false when
    /// the host has no clipboard or cannot acquire it.
    #[must_use]
    pub fn copy_text(&self, value: &str) -> bool {
        !value.contains('\0') && self.clipboard.as_ref().is_some_and(|write| write(value))
    }

    /// Restore a row by stable key when the next view mounts the list.
    pub fn select(&mut self, list: Key, id: u64) {
        self.selections.insert(list, (id, false));
    }

    /// Keep the selected row of `list`, by stable key and in place, when
    /// the next view replaces its rows for reasons unrelated to selection.
    pub fn keep_selection(&mut self, list: Key) {
        self.kept.push(list);
    }

    /// Select without revealing the row while it keeps its position.
    /// Remounting, moving the row or using arrow keys still reveals it.
    pub fn select_in_place(&mut self, list: Key, id: u64) {
        self.selections.insert(list, (id, true));
    }

    /// Only the latest result in this slot can update the model. Running jobs
    /// may finish, so reserve this for read-only work.
    pub fn latest(&mut self, key: Key, work: impl FnOnce() -> A + Send + 'static) {
        self.cancel(key);
        self.queue(Slot::Read(key), None, None, work);
    }

    /// Deliver a single action after a delay. Scheduling a new read or
    /// timer with the same key, or calling cancel, invalidates the old one.
    pub fn after(&mut self, key: Key, delay: std::time::Duration, action: A)
    where
        A: Send + 'static,
    {
        self.timer(key, delay, None, action);
    }

    /// Skip the delayed action if a control has focus when the timer fires.
    /// Use this for automatic navigation that must yield to native editing,
    /// even before the first keystroke or during uncommitted composition.
    pub fn after_unless_focused(
        &mut self,
        key: Key,
        delay: std::time::Duration,
        control: Key,
        action: A,
    ) where
        A: Send + 'static,
    {
        self.timer(key, delay, Some(control), action);
    }

    fn timer(
        &mut self,
        key: Key,
        delay: std::time::Duration,
        unless_focused: Option<Key>,
        action: A,
    ) where
        A: Send + 'static,
    {
        self.cancel(key);
        let delay = delay.min(std::time::Duration::from_secs(u32::MAX.into()));
        self.queue(Slot::Read(key), Some(delay), unless_focused, move || action);
    }

    /// Accept one explicit submission at a time per key. Unlike a replaceable
    /// read, this slot remains occupied through delivery of the completion.
    /// No automatic retry or rollback is implied if the window closes.
    #[must_use]
    pub fn submit(&mut self, key: Key, work: impl FnOnce() -> A + Send + 'static) -> bool {
        self.submit_with(key, || work)
    }

    /// Build a worker only when the submission slot is free. The factory runs
    /// immediately on the UI thread and may borrow the model. Only the returned
    /// job crosses threads. A busy slot drops the factory without calling it.
    /// As with [Self::submit], delivery frees the slot. No retry is scheduled.
    #[must_use]
    pub fn submit_with<W>(&mut self, key: Key, prepare: impl FnOnce() -> W) -> bool
    where
        W: FnOnce() -> A + Send + 'static,
    {
        let slot = Slot::Submission(key);
        if self.owners.contains_key(&slot) {
            return false;
        }
        self.queue(slot, None, None, prepare());
        true
    }

    fn queue(
        &mut self,
        key: Slot,
        delay: Option<std::time::Duration>,
        unless_focused: Option<Key>,
        work: impl FnOnce() -> A + Send + 'static,
    ) {
        let token = self.owners.entry(key).or_default();
        self.work.push(Request {
            key,
            delay,
            unless_focused,
            owner: Arc::downgrade(token),
            work: Box::new(work),
        });
    }

    /// Discard only replaceable reads. An accepted submission is independent.
    pub fn cancel(&mut self, key: Key) {
        self.local.remove(&(key, None));
        let key = Slot::Read(key);
        self.owners.remove(&key);
        self.work.retain(|request| request.key != key);
    }
}

#[derive(Default)]
struct CachedInput {
    used: bool,
    style: Option<std::rc::Rc<crate::ControlStyle>>,
}

#[derive(Default)]
struct InputStyles(HashMap<(bool, Option<crate::Rgb>), CachedInput>);

impl InputStyles {
    fn apply<M: App>(
        &mut self,
        control: &mut Control<M::Action>,
        background: Option<crate::Rgb>,
        model: &M,
    ) {
        let (multiline, style) = match control {
            Control::Field {
                style,
                plain: false,
                row_title: None,
                ..
            } => (false, style),
            Control::Editor { style, .. } => (true, style),
            _ => return,
        };
        if style.is_some() {
            return;
        }
        let cached = self.0.entry((multiline, background)).or_default();
        if !cached.used {
            let next = model.input_style(multiline, background);
            if cached.style.as_deref() != next.as_ref() {
                cached.style = next.map(std::rc::Rc::new);
            }
            cached.used = true;
        }
        style.clone_from(&cached.style);
    }

    fn finish(&mut self) {
        self.0.retain(|_, cached| std::mem::take(&mut cached.used));
    }
}

/// A window's model and retained interaction state. No timers or event loop
/// are required for headless tests.
pub struct Session<M: App> {
    title_bar: Option<TitleBar>,
    full_screen: bool,
    model: M,
    drag: Option<drag::Drag>,
    range: Option<range::Gesture>,
    transfer: Option<range::Transfer>,
    scrollbar_drag: Option<crate::view::scrollbar::Drag>,
    scrollbar_hover: Option<Key>,
    pressed: Option<shortcut::Pressed<M::Action>>,
    wheel: Option<(crate::DocumentId, f64)>,
    viewports: Vec<crate::view::WheelTarget<M::Action>>,
    nodes: Vec<Node<M::Action>>,
    spare_nodes: Vec<Node<M::Action>>,
    input_styles: InputStyles,
    positions: HashMap<Key, usize>,
    backgrounds: Vec<crate::Background>,
    scrolls: Option<Vec<crate::ScrollArea>>,
    scroll_offsets: HashMap<Key, f64>,
    bounds: Rect,
    context: Context<M::Action>,
    revision: u64,
    system_dark: Option<bool>,
    dialog: Option<(Rect, M::Action)>,
    covered_selections: HashMap<Key, u64>,
}

#[cfg(all(
    feature = "native",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
pub(crate) struct SuspendedEditors<T> {
    page: Option<(Key, u64, T)>,
    dialog: Option<(Key, u64, T)>,
}

#[cfg(all(
    feature = "native",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
impl<T> Default for SuspendedEditors<T> {
    fn default() -> Self {
        Self {
            page: None,
            dialog: None,
        }
    }
}

impl<M: App> Session<M> {
    #[cfg(all(
        feature = "native",
        any(target_os = "macos", target_os = "linux", target_os = "windows")
    ))]
    pub(crate) fn sync_suspended_editor<T>(
        &self,
        editors: &mut SuspendedEditors<T>,
        mounted: &mut HashMap<Key, T>,
        editor_id: impl Fn(&T) -> Option<u64>,
        detach: impl Fn(&T),
        attach: impl Fn(&mut T),
    ) {
        let (slot, requested) = if self.dialog_bounds().is_some() {
            let mut hidden = mounted.iter().filter_map(|(&key, control)| {
                let id = editor_id(control)?;
                self.node(key).is_none().then_some((key, id))
            });
            let requested = match (hidden.next(), hidden.next()) {
                (Some(only), None) => Some(only),
                _ => editors.dialog.as_ref().map(|(key, id, _)| (*key, *id)),
            };
            (&mut editors.dialog, requested)
        } else {
            editors.dialog = None;
            (&mut editors.page, self.model().suspended_editor())
        };
        if let Some((key, id, mut control)) = slot.take() {
            if requested == Some((key, id)) && self.node(key).is_none() {
                *slot = Some((key, id, control));
                return;
            }
            let returning = matches!(
                self.node(key).map(|n| &n.control),
                Some(Control::Editor { document_id, .. }) if *document_id == id
            );
            if returning {
                mounted.entry(key).or_insert_with(|| {
                    attach(&mut control);
                    control
                });
            }
        }
        if let Some((key, id)) = requested {
            if self.node(key).is_none() && mounted.get(key).and_then(editor_id) == Some(id) {
                let editor = mounted.remove(key).expect("matched editor");
                detach(&editor);
                *slot = Some((key, id, editor));
            }
        }
    }

    pub fn new(model: M, width: f64, height: f64) -> Self {
        let title_bar = if cfg!(target_os = "macos") {
            model.title_bar()
        } else {
            None
        };
        Self::create(model, width, height, None, title_bar)
    }

    /// Use the same scrollable layout as the UIKit host.
    pub fn with_scroll_areas(model: M, width: f64, height: f64) -> Self {
        Self::create(model, width, height, Some(Vec::new()), None)
    }

    pub fn scroll_areas(&self) -> &[crate::ScrollArea] {
        self.scrolls.as_deref().unwrap_or_default()
    }

    /// Record a host's native scroll position for an area, in points from
    /// the top of its content. Buttons inside a reported area then carry
    /// window anchors. Unknown keys are ignored.
    pub fn set_scroll_offset(&mut self, key: &str, offset: f64) {
        let Some(area) = self.scroll_areas().iter().find(|area| area.key == key) else {
            return;
        };
        let limit = (area.content_height - area.viewport.height).max(0.);
        let offset = if offset.is_finite() {
            offset.clamp(0., limit)
        } else {
            0.
        };
        self.scroll_offsets.insert(area.key, offset);
    }

    /// The last scroll position a host reported for an area.
    pub fn scroll_offset(&self, key: &str) -> Option<f64> {
        self.scroll_offsets.get(key).copied()
    }

    fn window_rect(&self, scroll: Option<Key>, bounds: Rect) -> Option<Rect> {
        let Some(key) = scroll else {
            return Some(bounds);
        };
        let area = self.scroll_areas().iter().find(|area| area.key == key)?;
        let offset = self.scroll_offset(key)?;
        Some(Rect {
            x: area.viewport.x + bounds.x,
            y: area.viewport.y + bounds.y - offset,
            ..bounds
        })
    }

    pub(crate) fn create(
        mut model: M,
        width: f64,
        height: f64,
        scrolls: Option<Vec<crate::ScrollArea>>,
        title_bar: Option<TitleBar>,
    ) -> Self {
        if let Some(bar) = title_bar {
            model.set_title_bar_inset(bar.leading);
        }
        let mut ui = Self {
            title_bar,
            full_screen: false,
            model,
            pressed: None,
            drag: None,
            range: None,
            transfer: None,
            scrollbar_drag: None,
            scrollbar_hover: None,
            wheel: None,
            viewports: Vec::new(),
            scrolls,
            scroll_offsets: HashMap::new(),
            nodes: Vec::new(),
            spare_nodes: Vec::new(),
            input_styles: InputStyles::default(),
            positions: HashMap::new(),
            backgrounds: Vec::new(),
            revision: 0,
            system_dark: None,
            dialog: None,
            covered_selections: HashMap::new(),
            bounds: Rect {
                width: width.max(0.),
                height: height.max(0.),
                ..Rect::default()
            },
            context: Context {
                menu_anchor: None,
                button_anchor: None,
                row_menu: None,
                file_prompt: None,
                clipboard: None,
                read_clipboard: None,
                actions: VecDeque::new(),
                owners: HashMap::new(),
                work: Vec::new(),
                local: HashMap::new(),
                ready: None,
                focus: None,
                placement: None,
                selections: HashMap::new(),
                kept: Vec::new(),
                alerts: alert::Alerts::default(),
            },
        };
        ui.model.start(&mut ui.context);
        ui.flush();
        ui
    }

    pub fn model(&self) -> &M {
        &self.model
    }

    /// Connect the host clipboard to explicit paste actions.
    pub fn set_clipboard_reader(&mut self, read: impl Fn() -> Option<String> + 'static) {
        self.context.read_clipboard = Some(Box::new(read));
    }

    /// Install the window's text clipboard. Headless sessions start without
    /// one, so replaying an action cannot overwrite a user's clipboard.
    pub fn set_clipboard_writer(&mut self, write: impl Fn(&str) -> bool + 'static) {
        self.context.clipboard = Some(Box::new(write));
    }
    /// Back-to-front order, below all native controls.
    pub fn backgrounds(&self) -> &[crate::Background] {
        &self.backgrounds
    }
    pub fn nodes(&self) -> &[Node<M::Action>] {
        &self.nodes
    }
    pub fn node(&self, key: &str) -> Option<&Node<M::Action>> {
        self.node_index(key).map(|index| &self.nodes[index])
    }

    fn node_index(&self, key: &str) -> Option<usize> {
        if self.positions.is_empty() {
            self.nodes.iter().position(|n| n.key == key)
        } else {
            self.positions.get(key).copied()
        }
    }
    pub fn find(&self, role: Role, name: &str) -> Option<&Node<M::Action>> {
        self.nodes
            .iter()
            .find(|n| n.control.role() == role && n.control.name() == name)
    }
    /// Count model/layout commits, excluding native scroll and focus changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// Consume a request from [`Context::open_row_menu`].
    pub fn take_row_menu(&mut self) -> Option<(Key, u64)> {
        self.context.row_menu.take()
    }

    pub fn take_focus(&mut self) -> Option<Key> {
        self.take_editor_focus().map(|(key, _)| key)
    }

    /// Consume a focus request and its optional validated editor caret.
    pub fn take_editor_focus(&mut self) -> Option<(Key, Option<usize>)> {
        self.take_editor_selection()
            .map(|(key, range)| (key, range.map(|r| r.end)))
    }

    /// Consume a focus request, validating both UTF-8 boundaries against the mounted editor.
    pub fn take_editor_selection(&mut self) -> Option<(Key, Option<std::ops::Range<usize>>)> {
        let key = self.context.focus.take()?;
        let range = self.context.placement.take().and_then(|placement| {
            let range = match placement {
                Placement::Select(range) => range,
                Placement::Edit(change) => change.selection,
            };
            let Control::Editor { value, .. } = &self.node(key)?.control else {
                return None;
            };
            value.get(range.clone()).map(|_| range)
        });
        Some((key, range))
    }

    #[cfg(all(target_os = "macos", feature = "native"))]
    pub(crate) fn pending_editor_edit(&self) -> Option<(Key, &crate::edit::TextEdit)> {
        let Placement::Edit(change) = self.context.placement.as_ref()? else {
            return None;
        };
        Some((self.context.focus?, change))
    }
    /// Hosts and headless tests return the result with `Session::complete`.
    pub fn take_file_prompt(&mut self) -> Option<FilePrompt<M::Action>> {
        self.context.file_prompt.take()
    }
    pub fn take_requests(&mut self) -> Vec<Request<M::Action>> {
        std::mem::take(&mut self.context.work)
    }

    /// Re-evaluate the view after an external invalidation with unchanged bounds.
    pub fn redraw(&mut self) {
        self.commit();
    }

    /// Returns true when an appearance transition invalidates mounted views.
    pub fn set_system_dark(&mut self, dark: bool) -> bool {
        if self.system_dark == Some(dark) {
            return false;
        }
        self.system_dark = Some(dark);
        let previous = self.model.theme();
        self.model.system_appearance_changed(dark);
        if previous == self.model.theme() {
            return false;
        }
        self.commit();
        true
    }

    pub fn resize(&mut self, width: f64, height: f64) {
        self.resize_window(width, height, self.full_screen);
    }

    /// Apply size and presentation changes together, including transitions
    /// between equal-sized windowed and full-screen content areas.
    pub fn resize_window(&mut self, width: f64, height: f64, full_screen: bool) {
        let bounds = Rect {
            width: width.max(0.),
            height: height.max(0.),
            ..Rect::default()
        };
        let transition = full_screen != self.full_screen;
        self.full_screen = full_screen;
        if transition {
            if let Some(bar) = self.title_bar {
                self.model
                    .set_title_bar_inset(if full_screen { 0 } else { bar.leading });
            }
        }
        if bounds != self.bounds || (transition && self.title_bar.is_some()) {
            self.bounds = bounds;
            self.commit();
        }
    }

    /// Current window content rectangle in logical points, including when a dialog is open.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn dialog_bounds(&self) -> Option<Rect> {
        self.dialog.as_ref().map(|(bounds, _)| *bounds)
    }

    pub fn dismiss_dialog(&mut self) -> bool {
        let Some((_, action)) = &self.dialog else {
            return false;
        };
        self.dispatch(action.clone());
        true
    }

    fn commit(&mut self) {
        self.model.prepare_view(self.bounds);
        let mut selections = std::mem::take(&mut self.context.selections);
        for key in std::mem::take(&mut self.context.kept) {
            if let Some(id) = self.node(key).and_then(|node| node.retained) {
                selections.entry(key).or_insert((id, true));
            }
        }
        let dialog = self.model.dialog(self.bounds);
        if self.dialog.is_some() != dialog.is_some() {
            if dialog.is_some() {
                self.covered_selections.extend(
                    self.nodes
                        .iter()
                        .filter_map(|n| n.retained.map(|id| (n.key, id))),
                );
            } else {
                for (key, id) in self.covered_selections.drain() {
                    selections.entry(key).or_insert((id, false));
                }
            }
            self.nodes.clear();
            self.positions.clear();
        }
        let (view, bounds) = if let Some(dialog) = dialog {
            self.dialog = Some((dialog.bounds, dialog.dismiss));
            (dialog.body, dialog.bounds)
        } else {
            self.dialog = None;
            (self.model.view_for(self.bounds), self.bounds)
        };
        let mut next = std::mem::take(&mut self.spare_nodes);
        next.reserve(self.nodes.len());
        let mut backgrounds = std::mem::take(&mut self.backgrounds);
        backgrounds.clear();
        let mut scrolls = self.scrolls.take();
        if let Some(areas) = scrolls.as_mut() {
            areas.clear();
        }
        let mut viewports = std::mem::take(&mut self.viewports);
        viewports.clear();
        let mut checks = None;
        view.place(
            bounds,
            &mut backgrounds,
            scrolls.as_mut(),
            Default::default(),
            &mut viewports,
            &mut |key, mut control, bounds, parent| {
                let scroll = parent.scroll;
                let header_of = parent.header_of;
                self.input_styles.apply(&mut control, parent.background, &self.model);
                if let Control::List { rows, transfer, .. } = &mut control {
                    rows.inherit_checks(transfer.is_some(), || *checks.get_or_insert_with(|| {
                        self.model.theme().and_then(|theme| theme.checks)
                    }));
                }
                let mut preserve_scroll = false;
                let mut preview_id = None;
                let retained = if let Control::List {
                    preview,
                    retain_on_replace,
                    rows,
                    initial,
                    auto_select,
                    active,
                    ..
                } = &control
                {
                    let current = self.node(key);
                    let same_rows = matches!(
                        current.map(|n| &n.control),
                        Some(Control::List { rows: old, .. }) if old.same_snapshot(rows)
                    );
                    let choice = selections.get(key);
                    let unmoved = |id: u64| match current.map(|n| &n.control) {
                        Some(Control::List { rows: old, .. }) => {
                            same_rows || old.position(id) == rows.position(id)
                        }
                        _ => false,
                    };
                    preserve_scroll = choice.is_some_and(|&(id, keep)| {
                        keep && rows.position(id).is_some() && unmoved(id)
                    });
                    let explicit = choice.map(|&(id, _)| id);
                    let retained = current.and_then(|node| node.retained);
                    let visible = |id: &u64| rows.position(*id).is_some();
                    if let Some(id) = preview.filter(visible) {
                        let overridden = same_rows && current.is_some_and(|old| {
                            matches!(&old.control, Control::List { preview: Some(previous), .. } if *previous == id)
                                && old.selected != Some(id)
                        });
                        if !overridden && explicit.is_none() {
                            preview_id = Some(id);
                        }
                    }
                    if let Some(id) = active {
                        let prior = if same_rows {
                            retained
                        } else if *retain_on_replace {
                            retained.filter(visible)
                        } else {
                            None
                        };
                        explicit.or(prior).or(Some(*id))
                            .filter(visible)
                    } else {
                        explicit
                            .or(retained)
                            .filter(visible)
                            .or_else(|| initial.filter(visible))
                            .or_else(|| rows.items().first().filter(|_| *auto_select).map(|row| row.id))
                    }
                } else {
                    None
                };
                let presentation_revision = self.nodes.get(next.len())
                    .filter(|n| n.key == key)
                    .or_else(|| self.node(key))
                    .filter(|n| control.same_presentation(&n.control))
                    .map_or(self.revision + 1, |n| n.presentation_revision);
                next.push(Node {
                    presentation_revision,
                    scroll,
                    header_of,
                    key,
                    control,
                    bounds,
                    selected: preview_id.or(retained),
                    retained,
                    preserve_scroll,
                });
            },
        );
        self.input_styles.finish();
        let areas = scrolls.as_deref().unwrap_or_default();
        self.scroll_offsets.retain(|key, offset| {
            let Some(area) = areas.iter().find(|area| area.key == *key) else {
                return false;
            };
            *offset = offset.min((area.content_height - area.viewport.height).max(0.));
            true
        });
        self.scrolls = scrolls;
        self.viewports = viewports;
        self.backgrounds = backgrounds;
        if next.len() != self.nodes.len()
            || !next.iter().zip(&self.nodes).all(|(a, b)| a.key == b.key)
        {
            self.positions.clear();
            if next.len() <= 8 {
                for (i, node) in next.iter().enumerate() {
                    let key = node.key;
                    assert!(
                        !next[..i].iter().any(|n| n.key == key),
                        "duplicate Peel control key: {key}"
                    );
                }
            } else {
                self.positions.reserve(next.len());
                for (i, node) in next.iter().enumerate() {
                    let key = node.key;
                    assert!(
                        self.positions.insert(key, i).is_none(),
                        "duplicate Peel control key: {key}"
                    );
                }
            }
        }
        std::mem::swap(&mut self.nodes, &mut next);
        if self.dialog.is_some()
            && self
                .context
                .focus
                .is_some_and(|key| self.node(key).is_none())
        {
            self.context.focus = None;
        }
        next.clear();
        if next.capacity() <= self.nodes.len().saturating_mul(4).max(32) {
            self.spare_nodes = next;
        }
        self.validate_drag();
        self.validate_range();
        self.revision += 1;
    }

    pub fn set_active(&mut self, active: bool) {
        if !active {
            self.scrollbar_hover = None;
            self.viewport_pointer(ViewportPointer::Cancel);
            self.row_pointer(RowPointer::Cancel);
        }
        self.model.activation_changed(active, &mut self.context);
        self.flush();
    }

    /// Present a URL to this application. Unhandled URLs leave the session unchanged.
    pub fn open_url(&mut self, url: &str) -> bool {
        let Some(action) = self.model.open_url(url) else {
            return false;
        };
        self.dispatch(action);
        true
    }

    pub fn dispatch(&mut self, action: M::Action) {
        self.context.emit(action);
        self.flush();
    }

    /// Scroll the innermost visible viewport at a window point. Positive
    /// distances move down the content. Native documents handle their own
    /// scrolling outside these regions.
    pub fn scroll_at(&mut self, x: f64, y: f64, distance: f64) -> bool {
        if !distance.is_finite() || distance == 0. {
            return false;
        }
        for target in self.viewports.iter().rev() {
            if target.bounds.contains(x, y) {
                let next = (target.offset + distance).clamp(0., target.limit);
                if (next - target.offset).abs() > f64::EPSILON {
                    self.dispatch((target.change)(next));
                    return true;
                }
            }
        }
        false
    }

    /// Route wheel input only to opted-in documents. Accumulate fractional
    /// lines per document so changing tabs cannot scroll the new shell.
    pub fn scroll_document(&mut self, key: Key, delta: f64, pixels: bool) -> bool {
        let Some(Control::Document {
            scroll_input: Some(binding),
            text,
            ..
        }) = self.node(key).map(|n| &n.control)
        else {
            return false;
        };
        if !delta.is_finite() {
            return false;
        }
        let id = text.identity();
        let previous = self
            .wheel
            .as_ref()
            .filter(|(old, _)| old.same(&id))
            .map_or(0., |(_, n)| *n);
        let lines = previous
            + if pixels {
                delta / f64::from(binding.line_height)
            } else {
                delta
            };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the finite line count is truncated and clamped to ±1024"
        )]
        let whole = lines.trunc().clamp(-1024., 1024.) as i32;
        let action = binding.action;
        self.wheel = Some((id, lines.fract()));
        if whole != 0 {
            self.dispatch(action(whole));
        }
        true
    }

    /// Resolve a fresh, translated desktop keystroke. Native text input and
    /// local choices take precedence over page-wide commands.
    pub fn character(&mut self, ch: char, focus: Option<Key>) -> bool {
        if !ch.is_ascii_graphic() {
            return false;
        }
        let ch = ch.to_ascii_lowercase();
        let group = match focus.map(|key| self.node(key).map(|node| &node.control)) {
            Some(control) if control.is_none_or(Control::accepts_text) => return false,
            Some(Some(Control::Button {
                access_key: Some((group, _)),
                enabled,
                ..
            })) => {
                if !enabled {
                    return false;
                }
                Some(*group)
            }
            _ => None,
        };
        if ch.is_ascii_digit() || group.is_some() {
            let mut matches = self.nodes.iter().filter(|node| {
                if node.bounds.height <= 0. || node.bounds.width <= 0. {
                    return false;
                }
                let Control::Button {
                    digit,
                    access_key,
                    enabled: true,
                    ..
                } = &node.control
                else {
                    return false;
                };
                if ch.is_ascii_digit() {
                    *digit == Some(ch)
                } else {
                    *access_key == group.map(|id| (id, ch))
                }
            });
            if let Some(key) = matches.next().map(|node| node.key) {
                return matches.next().is_none() && self.input(key, Input::Activate);
            }
        }
        if group.is_some() {
            return false;
        }
        let action = if self.dialog.is_some() {
            self.model.dialog_key(ch, focus)
        } else if ch.is_ascii_alphanumeric() {
            self.model.page_key(ch, focus)
        } else {
            None
        };
        let Some(action) = action else {
            return false;
        };
        self.dispatch(action);
        true
    }

    /// Route a number key through the same input and focus checks.
    pub fn digit(&mut self, digit: char, focus: Option<Key>) -> bool {
        digit.is_ascii_digit() && self.character(digit, focus)
    }

    fn flush(&mut self) {
        self.deliver_actions();
        self.commit();
    }

    fn deliver_actions(&mut self) {
        let mut delivered = 0;
        while let Some(next) = self.context.actions.pop_front() {
            delivered += 1;
            assert!(
                delivered <= 4096,
                "Peel action loop exceeded 4096 deliveries in one update"
            );
            self.model.update(next, &mut self.context);
        }
    }

    /// Reject superseded results even if they were already waiting in the UI queue.
    pub fn complete(&mut self, result: Completion<M::Action>) -> bool {
        self.complete_with_focus(result, |_| false)
    }

    /// Native hosts query only the control named by a live guarded timer.
    pub fn complete_with_focus(
        &mut self,
        result: Completion<M::Action>,
        focused: impl FnOnce(Key) -> bool,
    ) -> bool {
        if !self
            .context
            .owners
            .get(&result.key)
            .is_some_and(|owner| result.owner.ptr_eq(&Arc::downgrade(owner)))
        {
            return false;
        }
        self.context.owners.remove(&result.key);
        if result.unless_focused.is_some_and(focused) {
            return false;
        }
        self.dispatch(result.action);
        true
    }

    /// Simulate an editor command and return its new UTF-8 selection. A native
    /// backend applies the same replacement through the platform undo manager.
    pub fn editor_command(
        &mut self,
        key: Key,
        selection: std::ops::Range<usize>,
        command: crate::edit::Command,
    ) -> Option<std::ops::Range<usize>> {
        let Control::Editor {
            value,
            command: Some(handler),
            ..
        } = &self.node(key)?.control
        else {
            return None;
        };
        value.get(selection.clone())?;
        let Some((change, next)) =
            crate::edit::resolve_command(*handler, value, selection.clone(), command)
        else {
            if command == crate::edit::Command::Enter && self.input(key, Input::Activate) {
                let Control::Editor { value, .. } = &self.node(key)?.control else {
                    return None;
                };
                return Some(if value.get(selection.clone()).is_some() {
                    selection
                } else {
                    value.len()..value.len()
                });
            }
            return None;
        };
        self.input(key, Input::Edit(next));
        Some(change.selection)
    }

    /// Native desktop hosts supply a snapshot lazily for buttons and
    /// selection-aware edits. Reject stale, composing or invalid ranges.
    pub fn input_with_selection(
        &mut self,
        key: &str,
        event: Input,
        read: impl FnOnce(Key) -> Option<(String, std::ops::Range<usize>)>,
    ) -> bool {
        let Some(node) = self.node(key) else {
            return false;
        };
        match (&node.control, event) {
            (
                Control::Editor {
                    value,
                    change_at: Some(binding),
                    ..
                },
                Input::Edit(next),
            ) if *value != next && (binding.when)(&next) => {
                let range = read(node.key).and_then(|(source, range)| {
                    (source == next && next.get(range.clone()).is_some()).then_some(range)
                });
                self.dispatch((binding.action)(next, range));
            }
            (
                Control::Editor {
                    caret_guard: Some(guard),
                    ..
                },
                event @ (Input::Activate | Input::Up | Input::Down),
            ) => {
                if self.editor_range(node.key, read) == Some(guard.0..guard.0) {
                    return self.input(key, event);
                }
                self.dispatch(guard.1.clone());
            }
            (
                Control::Button {
                    selection: Some(binding),
                    enabled: true,
                    ..
                },
                Input::Activate,
            ) => {
                let Some(range) = self.editor_range(binding.editor, read) else {
                    return false;
                };
                self.dispatch_button(
                    self.window_rect(node.scroll, node.bounds),
                    (binding.action)(range),
                );
            }
            (_, other) => return self.input(key, other),
        }
        true
    }

    fn dispatch_button(&mut self, anchor: Option<Rect>, action: M::Action) {
        self.context.button_anchor = anchor;
        self.dispatch(action);
        self.context.button_anchor = None;
    }

    /// Deliver a native menu choice with the current bounds of the source row.
    /// As with other row input, the stable ID determines the target.
    pub fn context_menu_at(&mut self, key: &str, id: u64, command: Key, anchor: Rect) -> bool {
        self.context.menu_anchor = Some(anchor);
        let handled = self.input(key, Input::ContextMenu(id, command));
        self.context.menu_anchor = None;
        handled
    }

    /// Deliver a quick row action with the bounds of its row and of the
    /// pressed button, read through [`Context::menu_anchor`] and
    /// [`Context::button_anchor`].
    pub fn row_action_at(
        &mut self,
        key: &str,
        id: u64,
        command: Key,
        anchors: (Rect, Rect),
    ) -> bool {
        self.context.button_anchor = Some(anchors.1);
        let handled = self.context_menu_at(key, id, command, anchors.0);
        self.context.button_anchor = None;
        handled
    }

    /// Deliver local pointer or keyboard input only to a mounted interactive canvas.
    pub fn draw_input(&mut self, key: &str, event: crate::DrawEvent) -> bool {
        let Some(Control::Canvas {
            drawing: Some(layer),
            ..
        }) = self.node(key).map(|node| &node.control)
        else {
            return false;
        };
        let Some(action) = (layer.change)(event) else {
            return false;
        };
        self.dispatch(action);
        true
    }

    fn disclosure_input(&mut self, index: usize, event: &Input) -> Option<bool> {
        let node = &self.nodes[index];
        let Control::List { rows, activate, .. } = &node.control else {
            return None;
        };
        if !rows.has_disclosures() {
            return None;
        }
        let header = |id: u64| rows.position(id).and_then(|i| rows.disclosure_at(i));
        let (id, keyboard) = match *event {
            Input::Activate | Input::Extend | Input::ToggleCheck | Input::EditRow => {
                (node.selected?, true)
            }
            Input::Open(id) | Input::ExtendOpen(id) => (id, false),
            Input::DoubleClick(id) | Input::Check(id, _) | Input::ContextMenu(id, _) => {
                return header(id).map(|_| false);
            }
            _ => return None,
        };
        header(id)?;
        if matches!(event, Input::EditRow) {
            return Some(false);
        }
        let activate = *activate;
        let key = node.key;
        if keyboard {
            self.context.select_in_place(key, id);
            let list = &mut self.nodes[index];
            list.selected = Some(id);
            list.retained = Some(id);
        }
        self.dispatch(activate(id));
        Some(true)
    }

    /// Returns whether the target handled the event. Unknown keys and stale
    /// row activations are harmless, including after a list has been replaced.
    pub fn input(&mut self, key: &str, event: Input) -> bool {
        let Some(index) = self.node_index(key) else {
            return false;
        };
        if let Some(handled) = self.disclosure_input(index, &event) {
            return handled;
        }
        let node = &self.nodes[index];
        let action = match (&node.control, event) {
            (
                Control::Button {
                    radio: Some((group, _)),
                    enabled: true,
                    ..
                },
                direction @ (Input::Left | Input::Right | Input::Home | Input::End),
            ) => {
                let eligible = |n: &&Node<M::Action>| {
                    n.bounds.height > 0.
                        && n.bounds.width > 0.
                        && matches!(&n.control, Control::Button { radio: Some((g, _)), enabled: true, .. } if g == group)
                };
                let target = match direction {
                    Input::Left => self.nodes[..index]
                        .iter()
                        .rev()
                        .find(eligible)
                        .or_else(|| self.nodes.iter().rev().find(eligible)),
                    Input::Right => self.nodes[index + 1..]
                        .iter()
                        .find(eligible)
                        .or_else(|| self.nodes.iter().find(eligible)),
                    Input::Home => self.nodes.iter().find(eligible),
                    Input::End => self.nodes.iter().rev().find(eligible),
                    _ => unreachable!(),
                };
                let Some(target) = target else { return false };
                let Control::Button { action, .. } = &target.control else {
                    unreachable!()
                };
                self.context.focus(target.key);
                if target.key != node.key {
                    self.dispatch_button(
                        self.window_rect(target.scroll, target.bounds),
                        action.clone(),
                    );
                }
                return true;
            }
            (
                Control::Button {
                    focus_group: Some(group),
                    enabled: true,
                    ..
                },
                direction @ (Input::Up | Input::Down | Input::Home | Input::End),
            ) => {
                let candidate = |n: &&Node<M::Action>| {
                    n.bounds.height > 0.
                        && n.bounds.width > 0.
                        && matches!(&n.control, Control::Button { focus_group: Some(g), enabled: true, .. } if g == group)
                };
                let target = match direction {
                    Input::Up => self.nodes[..index].iter().rev().find(candidate),
                    Input::Down => self.nodes[index + 1..].iter().find(candidate),
                    Input::Home => self.nodes.iter().find(candidate),
                    Input::End => self.nodes.iter().rev().find(candidate),
                    _ => unreachable!(),
                };
                self.context.focus(target.unwrap_or(node).key);
                return true;
            }
            (Control::Divider { change, .. }, Input::Divider(event)) => change(event),
            (
                Control::Editor {
                    arrows: Some(actions),
                    ..
                },
                key @ (Input::Up | Input::Down),
            ) => actions[usize::from(matches!(key, Input::Down))].clone(),
            (
                Control::Editor {
                    submit: Some(action),
                    ..
                },
                Input::Activate,
            ) => action.clone(),
            (
                Control::Field {
                    submit: Some(action),
                    ..
                },
                Input::Activate,
            )
            | (
                Control::Field {
                    shift_submit: Some(action),
                    ..
                },
                Input::Extend,
            )
            | (
                Control::Field {
                    blur: Some(action), ..
                },
                Input::Blur,
            ) => action.as_ref().clone(),
            (
                Control::List {
                    edit_command: Some(command),
                    ..
                },
                Input::EditRow,
            ) => {
                let Some(id) = node.selected else {
                    return false;
                };
                return self.input(key, Input::ContextMenu(id, command));
            }
            (
                Control::List {
                    active: Some(active),
                    edit_command: Some(command),
                    ..
                },
                Input::DoubleClick(id),
            ) if id == *active => {
                return self.input(key, Input::ContextMenu(id, command));
            }
            (
                Control::List {
                    rows,
                    check: Some(check),
                    ..
                },
                input @ (Input::Check(..) | Input::ToggleCheck),
            ) => {
                let (id, desired) = match input {
                    Input::Check(id, desired) => (id, Some(desired)),
                    _ => {
                        let Some(id) = node
                            .selected
                            .or_else(|| rows.items().first().map(|row| row.id))
                        else {
                            return false;
                        };
                        (id, None)
                    }
                };
                let Some(current) = rows.position(id).and_then(|i| rows.items()[i].checked) else {
                    return false;
                };
                if desired == Some(current) {
                    return false;
                }
                check(id, !current)
            }
            (
                Control::List {
                    rows,
                    context: Some(handler),
                    ..
                },
                Input::ContextMenu(id, key),
            ) => {
                let Some(index) = rows.position(id) else {
                    return false;
                };
                let item = &rows.items()[index];
                if !item.command_enabled(key)
                    || !item
                        .commands
                        .as_ref()
                        .is_some_and(|items| items.iter().any(|command| command.key == key))
                {
                    return false;
                }
                handler(id, key)
            }
            (
                Control::Document {
                    key_input: Some(handler),
                    ..
                },
                Input::DocumentKey(key),
            ) => handler(key),
            (Control::Document { actions, .. }, Input::Open(id)) => {
                let Some(target) = actions.iter().find(|target| target.id() == id) else {
                    return false;
                };
                target.action.clone()
            }
            (
                Control::Button {
                    action,
                    enabled: true,
                    radio,
                    ..
                },
                Input::Activate,
            ) => {
                if radio.is_some() {
                    self.context.focus(node.key);
                }
                self.dispatch_button(self.window_rect(node.scroll, node.bounds), action.clone());
                return true;
            }
            (
                Control::Editor { value, change, .. } | Control::Field { value, change, .. },
                Input::Edit(next),
            ) if *value != next => change(next),
            (
                Control::Field {
                    cancel: Some(cancel),
                    ..
                },
                Input::Cancel,
            ) => cancel.clone(),
            (
                Control::Field {
                    target: Some(list), ..
                },
                event @ (Input::Up | Input::Down | Input::Activate | Input::Extend),
            ) if self
                .node(list)
                .is_some_and(|n| n.control.role() == Role::List) =>
            {
                return self.input(list, event);
            }
            (_, Input::Cancel) => match self.model.cancel(node.key) {
                Some(action) => action,
                None if self.dialog.is_some() => return self.dismiss_dialog(),
                None => return false,
            },
            (
                Control::List {
                    rows,
                    activate,
                    extend,
                    wrap,
                    ..
                },
                event,
            ) => {
                let Some(selected) = node
                    .selected
                    .or_else(|| rows.items().first().map(|row| row.id))
                else {
                    return false;
                };
                let Some(index) = rows.position(selected) else {
                    return false;
                };
                let id = match event {
                    Input::Activate | Input::Extend => selected,
                    Input::Select(id) | Input::Open(id) | Input::ExtendOpen(id)
                        if rows.position(id).is_some() =>
                    {
                        id
                    }
                    Input::Down if node.selected.is_none() => selected,
                    Input::Up if *wrap && index == 0 => {
                        rows.items().last().expect("selected row").id
                    }
                    Input::Down if *wrap && index + 1 == rows.items().len() => rows.items()[0].id,
                    Input::Up => rows.items()[index.saturating_sub(1)].id,
                    Input::Down => rows.items()[(index + 1).min(rows.items().len() - 1)].id,
                    _ => return false,
                };
                let handler = if matches!(event, Input::Extend | Input::ExtendOpen(_)) {
                    extend.unwrap_or(*activate)
                } else {
                    *activate
                };
                if let Some(list) = self.nodes.iter_mut().find(|n| n.key == key) {
                    list.selected = Some(id);
                    list.retained = Some(id);
                    list.preserve_scroll = false;
                }
                if matches!(event, Input::Select(_) | Input::Up | Input::Down) {
                    return true;
                }
                handler(id)
            }
            _ => return false,
        };
        self.dispatch(action);
        true
    }
}

#[cfg(all(
    test,
    feature = "native",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
#[path = "runtime_editor_tests.rs"]
mod editor_tests;
