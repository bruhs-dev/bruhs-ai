use crate::{Control, Key, Rect, Role, View};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Weak},
};

#[path = "runtime_drag.rs"]
mod drag;
#[path = "runtime_range.rs"]
mod range;
pub use drag::{RowMove, RowPointer, RowPreview, RowSpot};
pub use range::ViewportPointer;
#[path = "runtime_alert.rs"]
mod alert;
#[path = "runtime_local.rs"]
mod local;
#[path = "runtime_shortcut.rs"]
mod shortcut;
pub use alert::{Alert, Delivery};
pub use shortcut::{ShortcutFocus, ShortcutPress, ShortcutRelease};
mod commit;
mod context;
mod drop;
mod focus;
mod input;
mod reveal;
#[cfg(test)]
mod tests;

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

pub(crate) const MAX_WIDGET_PACKET: usize = 512 * 1024;

mod compact;
pub use compact::CompactPanel;

pub trait App: 'static {
    type Action: Clone + Send + 'static;
    /// Present an ongoing activity in a compact window on supported hosts.
    fn compact_panel(&self) -> Option<CompactPanel> {
        None
    }
    /// Scale the macOS window content while keeping the native frame in points.
    /// The host lays out the app at the inverse scale. Invalid values use 100%.
    #[cfg(target_os = "macos")]
    fn window_zoom(&self) -> f64 {
        1.
    }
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

    /// A message from the trusted main frame of a currently mounted widget.
    fn widget_message(&self, _key: Key, _session: u64, _message: String) -> Option<Self::Action> {
        None
    }

    /// Handle Escape inside a group of controls after any field-specific
    /// cancel action and before the enclosing dialog is dismissed.
    fn cancel(&self, _focus: Key) -> Option<Self::Action> {
        None
    }
    fn page_punctuation(&self) -> bool {
        false
    }
    fn page_only(&self, _: &Self::Action) -> bool {
        false
    }
    fn dismiss_shortcut(&self, _: Shortcut, _: Option<ShortcutFocus>) -> bool {
        false
    }
    /// A fresh ASCII letter, digit or opted-in punctuation outside text input, local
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
    #[cfg(target_os = "macos")]
    fn control_return(&self, _focus: Key) -> Option<Self::Action> {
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
    /// Turn files dropped on a [`crate::View::accept_files`] zone into an
    /// action. `zone` is the key the zone was declared with. Returning None
    /// refuses the drop, so a view should declare a zone only while it can
    /// take files. AppKit and GTK highlight the zone while files hover;
    /// Win32 delivers drops without a highlight.
    fn drop_files(&self, _zone: Key, _paths: Vec<std::path::PathBuf>) -> Option<Self::Action> {
        None
    }
    /// Build a noninteractive preview after a row's hover delay, on hosts
    /// that support it. Returning None suppresses it for this row.
    fn row_tooltip(&self, _list: Key, _id: u64) -> Option<crate::RowTooltip> {
        None
    }
    /// Decide whether row `id` of a [`crate::View::movable_rows`] list may be
    /// dropped at `spot`, and what the drop does. None refuses the spot, so
    /// the host shows no mark there and a release does nothing.
    fn move_row(&self, _list: Key, _id: u64, _spot: RowSpot) -> Option<RowMove<Self::Action>> {
        None
    }
    /// Turn a double click on a label into an action, such as renaming the
    /// title it shows. AppKit and GTK report double clicks on labels
    /// outside scroll areas.
    fn label_double_clicked(&self, _label: Key) -> Option<Self::Action> {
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
    fn suspended_document(&self) -> Option<crate::DocumentId> {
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
    /// Ask AppKit to enter full screen for this dialog. The host restores
    /// only a transition it initiated. Other hosts retain the dialog bounds.
    fn dialog_full_screen(&self) -> bool {
        false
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
    /// Opt a button popover into reflow of its covered view on window resize.
    /// Return the unique binding of its opener, preparing it for reveal if needed.
    fn dialog_anchor(&mut self) -> Option<crate::ButtonBinding> {
        None
    }

    /// Update a popover from its opener in the new layout, or detach it if absent.
    fn reanchor_dialog(&mut self, _opener: Option<(Key, Rect)>) {}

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
    Widget(u64, String),
    Edit(String),
    /// Header start and optional anchor [x, y, width, height] in window points.
    EditorHeader(Option<usize>, Option<[i32; 4]>),
    /// The selection of a cursor-aware editor changed. Supply its native snapshot.
    EditorCursor,
    #[cfg(all(feature = "native", target_os = "macos"))]
    #[doc(hidden)]
    EditorReflow,
    /// An edit to a secure input. Hosts send it instead of [`Input::Edit`].
    Secret(crate::SecretText),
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
    RowsAbove(u64, usize),
}
pub struct Node<A> {
    pub scroll: Option<Key>,
    /// The owner of a scrolling header or footer. Bounds
    /// are relative to the owner's top left in window coordinates.
    pub header_of: Option<Key>,
    /// The innermost accessibility group around this node, if any.
    pub group: Option<Key>,
    pub key: Key,
    pub bounds: Rect,
    pub control: Control<A>,
    pub selected: Option<u64>,
    retained: Option<u64>,
    focus_group: Option<u32>,
    drop_zone: Option<u32>,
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
    pub suggested_name: Option<String>,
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
    read_transfer: Option<Box<dyn Fn() -> crate::Transfer>>,
    actions: VecDeque<A>,
    owners: HashMap<Slot, Arc<Owner>>,
    work: Vec<Request<A>>,
    local: HashMap<(Key, Option<u64>), local::Local<A>>,
    ready: Option<Arc<std::sync::Mutex<local::Ready>>>,
    focused: Option<Key>,
    focus: Option<Key>,
    focus_candidates: Vec<Key>,
    placement: Option<Placement>,
    selections: HashMap<Key, (u64, bool)>,
    kept: Vec<Key>,
    alerts: alert::Alerts,
}

enum Placement {
    Select(std::ops::Range<usize>),
    Edit(Box<crate::edit::TextEdit>),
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
    revealing: Vec<Key>,
    pointer: Option<(f64, f64)>,
    hover_fill: Option<usize>,
    pressed: Option<shortcut::Pressed<M::Action>>,
    wheel: Option<(crate::DocumentId, f64)>,
    viewports: Vec<crate::view::WheelTarget<M::Action>>,
    nodes: Vec<Node<M::Action>>,
    spare_nodes: Vec<Node<M::Action>>,
    #[cfg(all(feature = "native", target_os = "macos"))]
    pub(crate) editor_anchor: Option<crate::edit::measure::Anchor>,
    input_styles: InputStyles,
    positions: HashMap<Key, usize>,
    backgrounds: Vec<crate::Background>,
    scrolls: Option<Vec<crate::ScrollArea>>,
    scroll_offsets: HashMap<Key, (bool, f64)>,
    bounds: Rect,
    context: Context<M::Action>,
    revision: u64,
    system_dark: Option<bool>,
    dialog: Option<(Rect, M::Action)>,
    covered_selections: HashMap<Key, u64>,
    dropping: Option<u32>,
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
    /// its leading edge (left or top). Buttons inside a reported area carry
    /// window anchors. Unknown keys are ignored.
    pub fn set_scroll_offset(&mut self, key: &str, offset: f64) {
        let Some(area) = self.scroll_areas().iter().find(|area| area.key == key) else {
            return;
        };
        let limit = area.limit();
        let offset = if offset.is_finite() {
            offset.clamp(0., limit)
        } else {
            0.
        };
        self.scroll_offsets
            .insert(area.key, (area.horizontal(), offset));
    }

    /// The last scroll position a host reported for an area.
    pub fn scroll_offset(&self, key: &str) -> Option<f64> {
        self.scroll_offsets.get(key).map(|(_, offset)| *offset)
    }

    fn window_rect(&self, scroll: Option<Key>, bounds: Rect) -> Option<Rect> {
        let Some(key) = scroll else {
            return Some(bounds);
        };
        let area = self.scroll_areas().iter().find(|area| area.key == key)?;
        let offset = self.scroll_offset(key)?;
        Some(Rect {
            x: area.viewport.x + bounds.x - if area.horizontal() { offset } else { 0. },
            y: area.viewport.y + bounds.y - if area.horizontal() { 0. } else { offset },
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
            revealing: Vec::new(),
            pointer: None,
            hover_fill: None,
            wheel: None,
            viewports: Vec::new(),
            scrolls,
            scroll_offsets: HashMap::new(),
            nodes: Vec::new(),
            spare_nodes: Vec::new(),
            #[cfg(all(feature = "native", target_os = "macos"))]
            editor_anchor: None,
            input_styles: InputStyles::default(),
            positions: HashMap::new(),
            backgrounds: Vec::new(),
            revision: 0,
            system_dark: None,
            dialog: None,
            covered_selections: HashMap::new(),
            dropping: None,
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
                read_transfer: None,
                actions: VecDeque::new(),
                owners: HashMap::new(),
                work: Vec::new(),
                local: HashMap::new(),
                ready: None,
                focused: None,
                focus: None,
                focus_candidates: Vec::new(),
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
        if let Some(anchor) = self.begin_resize(width, height, full_screen) {
            self.finish_resize(&anchor);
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

    pub fn set_active(&mut self, active: bool) {
        if !active {
            self.scrollbar_hover = None;
            self.revealing.clear();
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
}

#[cfg(all(
    test,
    feature = "native",
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
#[path = "runtime_editor_tests.rs"]
mod editor_tests;
