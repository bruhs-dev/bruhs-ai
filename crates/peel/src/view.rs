use crate::{ControlStyle, Rows, Scene, TextAction, TextSnapshot};
use std::rc::Rc;

#[path = "viewport_scrollbar.rs"]
pub(crate) mod scrollbar;

/// Keys are unique across the mounted window. List rows have their own IDs.
pub type Key = &'static str;

/// Text for labels, headings and buttons. Short values live inside the
/// control. Longer owned strings move into the view without another copy.
#[derive(Clone, PartialEq, Eq)]
pub struct Caption(CaptionStorage);

const INLINE_BYTES: usize = 4 * std::mem::size_of::<usize>() - 2;

#[derive(Clone, PartialEq, Eq)]
enum CaptionStorage {
    Inline(u8, [u8; INLINE_BYTES]),
    Owned(String),
}

impl<T: AsRef<str> + Into<String>> From<T> for Caption {
    fn from(value: T) -> Self {
        let text = value.as_ref();
        let mut bytes = [0; INLINE_BYTES];
        if let Some(dst) = bytes.get_mut(..text.len()) {
            dst.copy_from_slice(text.as_bytes());
            Self(CaptionStorage::Inline(
                u8::try_from(text.len()).expect("inline length"),
                bytes,
            ))
        } else {
            Self(CaptionStorage::Owned(value.into()))
        }
    }
}

impl Caption {
    pub fn as_str(&self) -> &str {
        match &self.0 {
            CaptionStorage::Inline(len, bytes) => {
                std::str::from_utf8(&bytes[..usize::from(*len)]).expect("caption copied from str")
            }
            CaptionStorage::Owned(text) => text,
        }
    }
}

impl PartialEq<str> for Caption {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for Caption {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl std::ops::Deref for Caption {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Debug for Caption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), f)
    }
}

/// Create one binding per logical request. Clones keep its native button
/// alive through unrelated updates. A new binding cancels an in-flight touch.
#[derive(Clone, Default)]
pub struct ButtonBinding(std::sync::Arc<()>);

impl PartialEq for ButtonBinding {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for ButtonBinding {}

/// Logical points, measured from the top left.
#[derive(Default, Copy, Clone, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    /// Align a popover with the leading edge below this control. Slide
    /// it inside the viewport before shrinking it to fit a small window.
    pub fn popover_below(self, viewport: Rect, size: (f64, f64), gap: f64, margin: f64) -> Self {
        let area = viewport.inset(margin.max(0.));
        let width = size.0.clamp(0., area.width);
        let height = size.1.clamp(0., area.height);
        Self {
            x: self.x.clamp(area.x, area.x + (area.width - width)),
            y: (self.y + self.height + gap).clamp(area.y, area.y + (area.height - height)),
            width,
            height,
        }
    }

    fn inset(self, points: f64) -> Self {
        let n = points.min(self.width / 2.).min(self.height / 2.);
        Self {
            x: self.x + n,
            y: self.y + n,
            width: self.width - 2. * n,
            height: self.height - 2. * n,
        }
    }

    pub fn contains(self, x: f64, y: f64) -> bool {
        self.x <= x && x < self.x + self.width && self.y <= y && y < self.y + self.height
    }
}

/// A button can request a snapshot of the selection in a specific editor.
pub struct EditorSelection<A> {
    pub(crate) editor: Key,
    pub(crate) action: fn(std::ops::Range<usize>) -> A,
}

pub struct EditorChange<A> {
    pub(crate) when: fn(&str) -> bool,
    pub(crate) action: fn(String, Option<std::ops::Range<usize>>) -> A,
}

pub struct DocumentScroll<A> {
    pub(crate) line_height: u16,
    pub(crate) action: fn(i32) -> A,
}

/// A vertical divider tracks horizontal motion in window points. Using
/// window coordinates keeps the grab point stable as the divider moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerEvent {
    Hover(bool),
    Press(i32),
    Move(i32),
    Release,
    Cancel,
}

pub enum ButtonGesture<A> {
    Scrollbar,
    Selection(VerticalSelection<A>),
    Drag { group: Key, id: u64 },
}

/// Coordinates are in viewport content points. Returning None rejects the drop.
#[derive(Clone, Copy)]
pub struct ViewportDrop {
    /// Actual visible content origin after layout and clamping.
    pub offset: f64,
    /// Press position in the same content coordinates as y, even for a clipped source.
    pub press_y: f64,
    pub id: u64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
}

pub struct DropPreview<A> {
    pub bounds: Rect,
    pub color: crate::Rgb,
    pub action: A,
}

pub(crate) struct DropTarget<A> {
    pub group: Key,
    pub resolve: Box<dyn Fn(ViewportDrop) -> Option<DropPreview<A>>>,
}

pub struct VerticalSelection<A> {
    pub(crate) step: f64,
    pub(crate) steps: u16,
    pub(crate) color: crate::Rgb,
    pub(crate) action: Box<dyn Fn(std::ops::Range<u16>) -> A>,
}

/// A control's semantics and typed actions. Construct using the free functions.
pub enum Control<A> {
    #[cfg(all(target_os = "macos", feature = "webview"))]
    WebView {
        name: String,
        session: crate::WebSession,
        url: String,
        revision: u64,
    },
    Divider {
        name: String,
        change: fn(DividerEvent) -> A,
    },
    Document {
        style: Option<Box<ControlStyle>>,
        name: String,
        text: TextSnapshot,
        actions: Rc<[TextAction<A>]>,
        key_input: Option<fn(crate::DocumentKey) -> A>,
        scroll_input: Option<DocumentScroll<A>>,
    },
    Canvas {
        name: String,
        scene: Scene,
        drawing: Option<Box<DrawingLayer<A>>>,
    },
    Label {
        text: Caption,
        heading: bool,
        rich: Option<TextSnapshot>,
        style: Option<Box<ControlStyle>>,
    },
    Button {
        title: Caption,
        binding: Option<ButtonBinding>,
        selection: Option<Box<EditorSelection<A>>>,
        range: Option<Box<ButtonGesture<A>>>,
        digit: Option<char>,
        access_key: Option<(Key, char)>,
        focus_group: Option<Key>,
        radio: Option<(Key, bool)>,
        icon: Option<&'static [u8]>,
        action: A,
        enabled: bool,
        style: Option<Box<ControlStyle>>,
    },
    Editor {
        style: Option<Rc<ControlStyle>>,
        name: String,
        value: String,
        change: fn(String) -> A,
        document_id: u64,
        command: Option<crate::edit::CommandHandler>,
        change_at: Option<EditorChange<A>>,
        caret_guard: Option<Box<(usize, A)>>,
        arrows: Option<Box<[A; 2]>>,
        submit: Option<A>,
    },
    Field {
        name: String,
        value: String,
        change: fn(String) -> A,
        target: Option<Key>,
        plain: bool,
        cancel: Option<A>,
        submit: Option<Box<A>>,
        shift_submit: Option<Box<A>>,
        blur: Option<Box<A>>,
        row_title: Option<(Key, u64)>,
        select_on_focus: bool,
        style: Option<Rc<ControlStyle>>,
    },
    List {
        name: String,
        rows: Rows,
        initial: Option<u64>,
        auto_select: bool,
        active: Option<u64>,
        preview: Option<u64>,
        retain_on_replace: bool,
        activate: fn(u64) -> A,
        extend: Option<fn(u64) -> A>,
        check: Option<fn(u64, bool) -> A>,
        transfer: Option<RowTransfer<A>>,
        context: Option<fn(u64, Key) -> A>,
        edit_command: Option<Key>,
        wrap: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    #[cfg(all(target_os = "macos", feature = "webview"))]
    WebView,
    Divider,
    Document,
    Canvas,
    Label,
    Button,
    Editor,
    Field,
    List,
}

impl<A> Control<A> {
    pub(crate) fn accepts_text(&self) -> bool {
        matches!(
            self,
            Self::Editor { .. }
                | Self::Field { .. }
                | Self::Document {
                    key_input: Some(_),
                    ..
                }
        )
    }

    pub(crate) fn same_presentation(&self, old: &Self) -> bool {
        match (self, old) {
            (
                Self::Label {
                    text,
                    heading,
                    style,
                    rich: None,
                },
                Self::Label {
                    text: t,
                    heading: h,
                    style: s,
                    rich: None,
                },
            ) => text == t && heading == h && style == s,
            (
                Self::Button {
                    title,
                    enabled,
                    radio,
                    style,
                    icon,
                    ..
                },
                Self::Button {
                    title: t,
                    enabled: e,
                    radio: r,
                    style: s,
                    icon: i,
                    ..
                },
            ) => enabled == e && radio == r && title == t && style == s && icon == i,
            _ => false,
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[cfg(feature = "native")]
    pub(crate) fn is_scrollbar(&self) -> bool {
        matches!(self, Self::Button { range: Some(kind), .. } if matches!(kind.as_ref(), ButtonGesture::Scrollbar))
    }

    pub fn button_binding(&self) -> Option<&ButtonBinding> {
        match self {
            Self::Button { binding, .. } => binding.as_ref(),
            _ => None,
        }
    }

    /// A titleless button over a painted surface still needs a name
    /// for assistive technology and keyboard navigation.
    pub fn hit_label(&self) -> Option<&str> {
        match self {
            Self::Button {
                title,
                style: Some(style),
                ..
            } if title.is_empty() => style
                .accessibility_label
                .as_deref()
                .filter(|s| !s.is_empty()),
            _ => None,
        }
    }

    /// Explicit label for assistive technology, independent of the displayed text or placeholder.
    pub fn accessibility_label(&self) -> Option<&str> {
        let style = match self {
            Self::Button { style, .. } | Self::Label { style, .. } => style.as_deref(),
            Self::Field { style, .. } | Self::Editor { style, .. } => style.as_deref(),
            _ => None,
        }?;
        style
            .accessibility_label
            .as_deref()
            .filter(|label| !label.is_empty())
    }

    pub fn name(&self) -> &str {
        match self {
            #[cfg(all(target_os = "macos", feature = "webview"))]
            Self::WebView { name, .. } => name,
            Self::Divider { name, .. }
            | Self::Document { name, .. }
            | Self::Canvas { name, .. } => name,
            Self::Label { text, .. } => text,
            Self::Button { title, .. } => title,
            Self::Editor { name, .. } | Self::Field { name, .. } | Self::List { name, .. } => name,
        }
    }

    pub fn role(&self) -> Role {
        match self {
            #[cfg(all(target_os = "macos", feature = "webview"))]
            Self::WebView { .. } => Role::WebView,
            Self::Divider { .. } => Role::Divider,
            Self::Document { .. } => Role::Document,
            Self::Canvas { .. } => Role::Canvas,
            Self::Label { .. } => Role::Label,
            Self::Editor { .. } => Role::Editor,
            Self::Field { .. } => Role::Field,
            Self::Button { .. } => Role::Button,
            Self::List { .. } => Role::List,
        }
    }
}

/// A viewport in window coordinates. Descendant frames are relative to the
/// content origin, regardless of the current native scroll position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollArea {
    pub key: Key,
    pub viewport: Rect,
    pub content_height: f64,
    pub label: &'static str,
}

/// A flat fill behind a layout subtree. Backgrounds follow the same
/// clipping and coordinate system as the layout and never intercept input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Background {
    pub scroll: Option<Key>,
    pub bounds: Rect,
    pub color: crate::Rgb,
    pub radius: u16,
    pub drop_list: Option<Key>,
    pub(crate) ring: Option<crate::Rgb>,
    pub(crate) square: SquareEdges,
    pub(crate) header_of: Option<Key>,
}

/// Edges of a rounded fill that keep square corners, so stacked fills join
/// into one rounded group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SquareEdges {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
}

impl Background {
    /// Paint the drop indicator inside the same outer bounds on every host,
    /// and cover the corners of square edges with flat strips.
    pub fn layers(&self) -> impl Iterator<Item = Self> {
        let outer = self.ring.map(|color| Self {
            color,
            ring: None,
            ..*self
        });
        let inner = if outer.is_some() {
            Self {
                bounds: self.bounds.inset(2.),
                radius: self.radius.saturating_sub(2),
                ring: None,
                ..*self
            }
        } else {
            *self
        };
        outer
            .into_iter()
            .chain(std::iter::once(inner))
            .flat_map(Self::with_square_edges)
    }

    fn with_square_edges(self) -> impl Iterator<Item = Self> {
        let b = self.bounds;
        let tall = f64::from(self.radius).min(b.height);
        let wide = f64::from(self.radius).min(b.width);
        let flat = |bounds| Self {
            bounds,
            radius: 0,
            square: SquareEdges::default(),
            ..self
        };
        let rounded = self.radius > 0;
        let edge = |square: bool, bounds: Rect| (rounded && square).then(|| flat(bounds));
        let strips = [
            edge(self.square.top, Rect { height: tall, ..b }),
            edge(
                self.square.bottom,
                Rect {
                    y: b.y + b.height - tall,
                    height: tall,
                    ..b
                },
            ),
            edge(self.square.left, Rect { width: wide, ..b }),
            edge(
                self.square.right,
                Rect {
                    x: b.x + b.width - wide,
                    width: wide,
                    ..b
                },
            ),
        ];
        std::iter::once(Self {
            square: SquareEdges::default(),
            ..self
        })
        .chain(strips.into_iter().flatten())
    }
}

pub struct RowTransfer<A> {
    pub(crate) group: Key,
    pub(crate) action: fn(u64, Key) -> A,
}

/// A layout tree. Rows and columns share remaining space between flexible children.
pub struct View<A> {
    kind: Kind<A>,
    scroll: Option<(Key, f64, &'static str)>,
    width: Option<f64>,
    height: Option<f64>,
    flex_basis: u16,
    center_items: bool,
    flush_right: bool,
    gap: f64,
    padding: (f64, f64),
    background: Option<crate::Rgb>,
    background_inset: u16,
    drop_list: Option<Key>,
    radius: u16,
    square: SquareEdges,
    header: Option<(Box<View<A>>, bool)>,
}

enum Kind<A> {
    Viewport(Box<Viewport<A>>),
    Stack {
        horizontal: bool,
        children: Vec<View<A>>,
    },
    Leaf(Key, Control<A>),
}

const SCROLLING_HEADERS: bool = cfg!(all(feature = "native", target_os = "macos"));

#[derive(Clone, Copy, Default)]
pub(crate) struct Placement {
    pub scroll: Option<Key>,
    pub background: Option<crate::Rgb>,
    pub header_of: Option<Key>,
}

pub(crate) struct WheelTarget<A> {
    pub bar: Option<scrollbar::Bar>,
    pub drop_targets: Vec<DropTarget<A>>,
    pub bounds: Rect,
    pub offset: f64,
    pub limit: f64,
    pub change: fn(f64) -> A,
}

impl<A> WheelTarget<A> {
    pub(crate) fn content_bounds(&self) -> Rect {
        Rect {
            width: self.bounds.width - self.bar.as_ref().map_or(0., scrollbar::Bar::width),
            ..self.bounds
        }
    }
}

type PlaceContent<A> = Box<dyn FnOnce(Rect) -> Vec<(Rect, View<A>)>>;

struct Viewport<A> {
    scrollbar: Option<scrollbar::Scrollbar>,
    drop_targets: Vec<DropTarget<A>>,
    reveal: Option<std::ops::Range<f64>>,
    height: f64,
    offset: f64,
    change: fn(f64) -> A,
    content: PlaceContent<A>,
}

/// Position native children in a vertically scrollable plane. The model owns
/// the offset in points. The callback sees the visible content rectangle
/// after layout, so it can generate just the visible items. Child rectangles
/// use content coordinates and are intersected with the viewport before
/// laying out their contents. Offscreen controls are never mounted.
pub fn vertical_viewport<A>(
    height: f64,
    offset: f64,
    change: fn(f64) -> A,
    content: impl FnOnce(Rect) -> Vec<(Rect, View<A>)> + 'static,
) -> View<A> {
    assert!(height.is_finite() && height >= 0. && offset.is_finite());
    view(Kind::Viewport(Box::new(Viewport {
        reveal: None,
        scrollbar: None,
        height,
        offset,
        change,
        content: Box::new(content),
        drop_targets: Vec::new(),
    })))
}

fn view<A>(kind: Kind<A>) -> View<A> {
    View {
        kind,
        scroll: None,
        width: None,
        height: None,
        flex_basis: 0,
        center_items: false,
        flush_right: false,
        gap: 8.,
        padding: (0., 0.),
        background: None,
        background_inset: 0,
        drop_list: None,
        radius: 0,
        square: SquareEdges::default(),
        header: None,
    }
}

/// Occupy a share of a stack's free space without allocating a native view.
pub fn spacer<A>() -> View<A> {
    column([])
}

pub fn column<A>(children: impl IntoIterator<Item = View<A>>) -> View<A> {
    view(Kind::Stack {
        horizontal: false,
        children: children.into_iter().collect(),
    })
}

pub fn row<A>(children: impl IntoIterator<Item = View<A>>) -> View<A> {
    view(Kind::Stack {
        horizontal: true,
        children: children.into_iter().collect(),
    })
}

/// Selectable styled text with native scrolling. Append to the same buffer to
/// preserve selection and follow the tail while the reader is at the bottom.
pub fn document<A>(key: Key, name: impl Into<String>, text: TextSnapshot) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Document {
            style: None,
            name: name.into(),
            text,
            actions: Rc::default(),
            key_input: None,
            scroll_input: None,
        },
    ))
}

/// A one-point vertical strip with four additional hit points on each side.
/// The surrounding panes keep their full layout widths. Paint the strip
/// with `background` and use the drag events to size the adjacent panes.
pub fn vertical_divider<A>(
    key: Key,
    name: impl Into<String>,
    change: fn(DividerEvent) -> A,
) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Divider {
            name: name.into(),
            change,
        },
    ))
    .width(1)
}

#[cfg(all(target_os = "macos", feature = "webview"))]
/// Mount a single WebKit page. Keep one session per page across remounts.
/// A new URL navigates. Changing only the revision reloads the current page.
pub fn web_view<A>(
    key: Key,
    name: impl Into<String>,
    session: &crate::WebSession,
    url: &str,
    revision: u64,
) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::WebView {
            name: name.into(),
            session: session.clone(),
            url: url.into(),
            revision,
        },
    ))
}

/// A retained display list and its local input handler.
pub struct DrawingLayer<A> {
    pub drawing: crate::Drawing,
    pub change: fn(crate::DrawEvent) -> Option<A>,
}

/// An interactive vector canvas. Coordinates are in logical points from the top left.
/// Supply an accessible description and keyboard equivalents for pointer actions.
/// Return `None` for unhandled input to let window shortcuts run.
pub fn drawing<A>(
    key: Key,
    name: impl Into<String>,
    drawing: crate::Drawing,
    change: fn(crate::DrawEvent) -> Option<A>,
) -> View<A> {
    let [r, g, b, _] = drawing.background;
    view(Kind::Leaf(
        key,
        Control::Canvas {
            name: name.into(),
            scene: Scene::new(crate::Rgb(r, g, b)),
            drawing: Some(Box::new(DrawingLayer { drawing, change })),
        },
    ))
}

/// A retained Metal surface. Supply a text alternative for the graphic.
pub fn canvas<A>(key: Key, name: impl Into<String>, scene: Scene) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Canvas {
            name: name.into(),
            scene,
            drawing: None,
        },
    ))
}

pub fn label<A>(key: Key, text: impl Into<Caption>) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Label {
            text: text.into(),
            heading: false,
            rich: None,
            style: None,
        },
    ))
    .height(22)
}

/// Formatted label with plain text fallback and a matching accessible name.
pub fn rich_label<A>(key: Key, text: TextSnapshot) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Label {
            text: text.text().into(),
            heading: false,
            rich: Some(text),
            style: None,
        },
    ))
    .height(22)
}

pub fn heading<A>(key: Key, text: impl Into<Caption>) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Label {
            text: text.into(),
            heading: true,
            rich: None,
            style: None,
        },
    ))
    .height(32)
}

pub fn button<A>(key: Key, title: impl Into<Caption>, action: A) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Button {
            title: title.into(),
            binding: None,
            selection: None,
            range: None,
            digit: None,
            access_key: None,
            focus_group: None,
            radio: None,
            icon: None,
            action,
            enabled: true,
            style: None,
        },
    ))
    .height(32)
}

/// A plain multiline editor. Changing the document ID starts a fresh native
/// editing session so Undo cannot import another conversation's draft.
pub fn editor<A>(
    key: Key,
    name: impl Into<String>,
    document_id: u64,
    value: impl Into<String>,
    change: fn(String) -> A,
) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Editor {
            style: None,
            name: name.into(),
            value: value.into(),
            document_id,
            change,
            command: None,
            change_at: None,
            caret_guard: None,
            arrows: None,
            submit: None,
        },
    ))
}

pub fn input<A>(
    key: Key,
    name: impl Into<String>,
    value: impl Into<String>,
    change: fn(String) -> A,
) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Field {
            name: name.into(),
            value: value.into(),
            change,
            target: None,
            plain: false,
            cancel: None,
            submit: None,
            shift_submit: None,
            blur: None,
            row_title: None,
            select_on_focus: false,
            style: None,
        },
    ))
    .height(30)
}

pub fn list_box<A>(
    key: Key,
    name: impl Into<String>,
    rows: Rows,
    activate: fn(u64) -> A,
) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::List {
            name: name.into(),
            rows,
            initial: None,
            auto_select: true,
            active: None,
            preview: None,
            retain_on_replace: false,
            activate,
            extend: None,
            check: None,
            transfer: None,
            context: None,
            edit_command: None,
            wrap: false,
        },
    ))
}

impl<A> View<A> {
    /// Attach actions to UTF-16 ranges of a document. Desktop clients use
    /// clickable text and UIKit positions controls over the text. Reuse the
    /// same actions until the ranges or behavior change.
    pub fn text_actions(mut self, value: Rc<[TextAction<A>]>) -> Self {
        let Kind::Leaf(_, Control::Document { actions, text, .. }) = &mut self.kind else {
            panic!("text_actions requires a document")
        };
        assert!(value
            .iter()
            .all(|a| !a.utf16.is_empty() && a.utf16.end <= text.utf16_len()));
        *actions = value;
        self
    }

    /// Show `header` in a band of `height` points above the first row. On
    /// AppKit the header scrolls with the rows: the list reserves the band
    /// above its first row and mounts the header's controls and fills in
    /// it. Other hosts keep the band fixed above the list, which takes the
    /// remaining height. Either way the header precedes the list in
    /// keyboard order.
    ///
    /// # Panics
    /// Unless this is a list with variable cells.
    pub fn scroll_header(self, header: View<A>, height: u16) -> Self {
        self.header_band(header, height, SCROLLING_HEADERS)
    }

    pub(crate) fn header_band(mut self, header: View<A>, height: u16, scrolls: bool) -> Self {
        let Kind::Leaf(_, Control::List { rows, .. }) = &mut self.kind else {
            panic!("scroll_header requires a list")
        };
        assert!(
            rows.has_variable_cells(),
            "scroll_header needs variable cells"
        );
        if scrolls {
            *rows = rows.clone().with_leading(height);
        }
        self.header = Some((Box::new(header.height(height)), scrolls));
        self
    }

    /// Deliver a command from an item's menu without selecting or opening it.
    pub fn on_context_menu(mut self, action: fn(u64, Key) -> A) -> Self {
        let Kind::Leaf(_, Control::List { context, .. }) = &mut self.kind else {
            panic!("on_context_menu requires a list")
        };
        *context = Some(action);
        self
    }

    /// Allow desktop row-title drags between lists in the same group.
    /// The source receives its stable row ID and the destination list key.
    pub fn on_row_drop(mut self, group: Key, action: fn(u64, Key) -> A) -> Self {
        let Kind::Leaf(_, Control::List { transfer, .. }) = &mut self.kind else {
            panic!("on_row_drop requires a list")
        };
        *transfer = Some(RowTransfer { group, action });
        self
    }

    /// Include this background (e.g. an empty column or its heading) in
    /// the named list's drop area. Uses window coordinates outside scroll areas.
    pub fn drop_zone(mut self, list: Key) -> Self {
        self.drop_list = Some(list);
        self
    }

    /// Deliver the desired checked state for a stable row, separately
    /// from activating its title. Space toggles the current row.
    pub fn on_check(mut self, action: fn(u64, bool) -> A) -> Self {
        let Kind::Leaf(_, Control::List { check, .. }) = &mut self.kind else {
            panic!("on_check requires a list")
        };
        *check = Some(action);
        self
    }

    /// Route Shift-Return or a shifted row activation to a different action.
    pub fn on_extend(mut self, action: fn(u64) -> A) -> Self {
        let Kind::Leaf(_, Control::List { extend, .. }) = &mut self.kind else {
            panic!("on_extend requires a list")
        };
        *extend = Some(action);
        self
    }

    /// Let navigation from a search field wrap at the ends of a menu.
    pub fn wrap_navigation(mut self) -> Self {
        let Kind::Leaf(_, Control::List { wrap, .. }) = &mut self.kind else {
            panic!("wrap_navigation requires a list")
        };
        *wrap = true;
        self
    }

    /// Leave the selection empty until a row is chosen. Useful when
    /// several lists share one selection, as on a board. Keyboard navigation
    /// still starts at the first row.
    pub fn without_default_selection(mut self) -> Self {
        let Kind::Leaf(_, Control::List { auto_select, .. }) = &mut self.kind else {
            panic!("without_default_selection requires a list")
        };
        *auto_select = false;
        self
    }

    /// Prefer this row when a list mounts without retained selection.
    /// Explicit selections and keyboard navigation take precedence.
    pub fn initial_selection(mut self, id: u64) -> Self {
        let Kind::Leaf(_, Control::List { initial, .. }) = &mut self.kind else {
            panic!("initial_selection requires a list")
        };
        *initial = Some(id);
        self
    }

    /// On mount or replacement of the rows, select only the active item.
    /// A filter that hides it leaves the list unselected. Navigation still
    /// works and Return can open the first match.
    pub fn active_row(mut self, id: u64) -> Self {
        let Kind::Leaf(_, Control::List { active, .. }) = &mut self.kind else {
            panic!("active_row requires a list")
        };
        *active = Some(id);
        self
    }

    /// Temporarily reveal a row, for example a file-name match. Removing
    /// the preview restores the user's selection. Direct row input wins.
    /// While previewing, preserve surviving row IDs across list updates.
    /// Pass None when the preview is inside the document instead.
    pub fn preview_row(mut self, id: Option<u64>) -> Self {
        let Kind::Leaf(
            _,
            Control::List {
                preview,
                retain_on_replace,
                ..
            },
        ) = &mut self.kind
        else {
            panic!("preview_row requires a list")
        };
        *preview = id;
        *retain_on_replace = true;
        self
    }

    /// Fill the entire box, including padding, behind native controls.
    pub fn background(mut self, color: crate::Rgb) -> Self {
        self.background = Some(color);
        self
    }

    /// Supply the visible rows of a document with its own scrollback.
    /// Positive line counts move towards older content.
    pub fn on_document_scroll(mut self, line_height: u16, action: fn(i32) -> A) -> Self {
        let Kind::Leaf(_, Control::Document { scroll_input, .. }) = &mut self.kind else {
            panic!("on_document_scroll requires a document")
        };
        *scroll_input = Some(DocumentScroll {
            line_height: line_height.max(1),
            action,
        });
        self
    }

    /// Route typing to the owner of a focused, selectable document. Other
    /// documents keep the host's read-only text navigation behavior.
    pub fn on_document_key(mut self, handler: fn(crate::DocumentKey) -> A) -> Self {
        let Kind::Leaf(_, Control::Document { key_input, .. }) = &mut self.kind else {
            panic!("on_document_key requires a document")
        };
        *key_input = Some(handler);
        self
    }

    /// Inset the fill on all sides without shrinking the control or its hit target.
    pub fn background_inset(mut self, points: u16) -> Self {
        self.background_inset = points;
        self
    }

    /// Round the background fill on UIKit and AppKit. Does not clip child controls.
    pub fn corner_radius(mut self, radius: u16) -> Self {
        self.radius = radius;
        self
    }

    /// Keep the top or bottom corners of the rounded fill square, so the
    /// rows of a grouped section join into one rounded card.
    pub fn square_corners(mut self, top: bool, bottom: bool) -> Self {
        self.square.top = top;
        self.square.bottom = bottom;
        self
    }

    /// Keep the left or right corners of the rounded fill square, so panes
    /// side by side join into one rounded frame.
    pub fn square_sides(mut self, left: bool, right: bool) -> Self {
        self.square.left = left;
        self.square.right = right;
        self
    }

    /// Customize a label, button, document surface, field or editor.
    pub fn control_style(mut self, value: ControlStyle) -> Self {
        match &mut self.kind {
            Kind::Leaf(
                _,
                Control::Label { style, .. }
                | Control::Button { style, .. }
                | Control::Document { style, .. },
            ) => *style = Some(Box::new(value)),
            Kind::Leaf(_, Control::Field { style, .. } | Control::Editor { style, .. }) => {
                *style = Some(Rc::new(value))
            }
            _ => panic!("control_style requires a label, button, document, field or editor"),
        }
        self
    }

    /// Name the control for assistive technology and keep the rest of its style.
    pub fn accessibility(mut self, label: impl Into<String>) -> Self {
        let label = Some(label.into());
        match &mut self.kind {
            Kind::Leaf(
                _,
                Control::Label { style, .. }
                | Control::Button { style, .. }
                | Control::Document { style, .. },
            ) => style.get_or_insert_default().accessibility_label = label,
            _ => panic!("accessibility requires a label, button or document"),
        }
        self
    }

    pub fn padding(self, points: u16) -> Self {
        self.padding_xy(points, points)
    }
    /// Inset children independently on each axis.
    pub fn padding_xy(mut self, horizontal: u16, vertical: u16) -> Self {
        self.padding = (horizontal.into(), vertical.into());
        self
    }
    /// Extend a flexible-width child to its parent column's right edge,
    /// using the column's right padding for controls such as scrollbars.
    pub fn flush_right(mut self) -> Self {
        self.flush_right = true;
        self
    }

    /// Center children on the cross axis after fitting them inside the padding.
    pub fn center_items(mut self) -> Self {
        self.center_items = true;
        self
    }
    pub fn gap(mut self, points: u16) -> Self {
        self.gap = points.into();
        self
    }
    pub fn width(mut self, points: u16) -> Self {
        self.width = Some(points.into());
        self
    }
    pub fn height(mut self, points: u16) -> Self {
        self.height = Some(points.into());
        self
    }

    /// Clear a fixed height, including a control's default. In a column
    /// this shares the remaining space with other flexible children. In a
    /// row it fills the row height. Wrapping still respects that frame.
    pub fn fill_height(mut self) -> Self {
        self.height = None;
        self
    }

    /// Reserve space along the parent stack's main axis before sharing
    /// leftover space. The basis shrinks with fixed siblings on overflow.
    /// An explicit size on that axis takes precedence and disables growth.
    pub fn flex_basis(mut self, points: u16) -> Self {
        self.flex_basis = points;
        self
    }

    /// Handle structural edits in UTF-8. Return None to keep native behavior.
    pub fn on_command(mut self, handler: crate::edit::CommandHandler) -> Self {
        let Kind::Leaf(_, Control::Editor { command, .. }) = &mut self.kind else {
            panic!("on_command requires an editor")
        };
        *command = Some(handler);
        self
    }

    /// Read the desktop selection only for edits matching the predicate. The
    /// handler receives UTF-8 byte offsets, or None during composition or if
    /// the native editor no longer matches this edit.
    pub fn on_edit_selection(
        mut self,
        when: fn(&str) -> bool,
        action: fn(String, Option<std::ops::Range<usize>>) -> A,
    ) -> Self {
        let Kind::Leaf(_, Control::Editor { change_at, .. }) = &mut self.kind else {
            panic!("on_edit_selection requires an editor")
        };
        *change_at = Some(EditorChange { when, action });
        self
    }

    /// Dismiss a desktop suggestion instead of accepting or navigating it
    /// when the native caret no longer matches the triggering byte offset.
    pub fn guard_suggestions(mut self, byte: usize, dismiss: A) -> Self {
        let Kind::Leaf(_, Control::Editor { caret_guard, .. }) = &mut self.kind else {
            panic!("guard_suggestions requires an editor")
        };
        *caret_guard = Some(Box::new((byte, dismiss)));
        self
    }

    /// Route unmodified desktop Up and Down to a visible suggestion menu.
    /// Omit the binding to keep native caret movement.
    pub fn on_arrows(mut self, up: A, down: A) -> Self {
        let Kind::Leaf(_, Control::Editor { arrows, .. }) = &mut self.kind else {
            panic!("on_arrows requires an editor")
        };
        *arrows = Some(Box::new([up, down]));
        self
    }

    /// On desktop, submit with Return when a structural command did not
    /// consume it. Shift-Return and active composition remain native edits.
    pub fn on_submit(mut self, action: A) -> Self {
        if let Kind::Leaf(_, Control::Field { submit, .. }) = &mut self.kind {
            *submit = Some(Box::new(action));
            return self;
        }
        let Kind::Leaf(
            _,
            Control::Editor {
                command, submit, ..
            },
        ) = &mut self.kind
        else {
            panic!("on_submit requires an editor or input")
        };
        command.get_or_insert(|_, _, _| None);
        *submit = Some(action);
        self
    }

    /// Handle Shift-Return in a single-line field, for example to search backwards.
    pub fn on_shift_submit(mut self, action: A) -> Self {
        let Kind::Leaf(_, Control::Field { shift_submit, .. }) = &mut self.kind else {
            panic!("on_shift_submit requires an input")
        };
        *shift_submit = Some(Box::new(action));
        self
    }

    /// Report focus loss separately from Return so a commit need not
    /// steal focus back from the control the user clicked.
    pub fn on_blur(mut self, action: A) -> Self {
        let Kind::Leaf(_, Control::Field { blur, .. }) = &mut self.kind else {
            panic!("on_blur requires an input")
        };
        *blur = Some(Box::new(action));
        self
    }

    /// Bind F2 on the selected row and double-click on the active row
    /// to an existing context command.
    pub fn edit_command(mut self, key: Key) -> Self {
        let Kind::Leaf(_, Control::List { edit_command, .. }) = &mut self.kind else {
            panic!("edit_command requires a list")
        };
        *edit_command = Some(key);
        self
    }

    /// Place this input over a row title on AppKit. Other hosts use the
    /// field's usual layout slot. Mount the list before the field.
    pub fn row_title(mut self, list: Key, id: u64) -> Self {
        let Kind::Leaf(_, Control::Field { row_title, .. }) = &mut self.kind else {
            panic!("row_title requires an input")
        };
        *row_title = Some((list, id));
        self.select_on_focus()
    }

    /// Select the full value when desktop code requests focus for this input.
    /// Ordinary edits and view updates leave the user's selection alone.
    pub fn select_on_focus(mut self) -> Self {
        let Kind::Leaf(
            _,
            Control::Field {
                select_on_focus, ..
            },
        ) = &mut self.kind
        else {
            panic!("select_on_focus requires an input")
        };
        *select_on_focus = true;
        self
    }

    /// Use a borderless field when its parent supplies the surface.
    pub fn plain_field(mut self) -> Self {
        let Kind::Leaf(_, Control::Field { plain, .. }) = &mut self.kind else {
            panic!("plain_field requires an input")
        };
        *plain = true;
        self
    }

    /// Forward Up, Down and Return from a text field to a list.
    pub fn navigates(mut self, list: Key) -> Self {
        let Kind::Leaf(_, Control::Field { target, .. }) = &mut self.kind else {
            panic!("navigates requires an input")
        };
        *target = Some(list);
        self
    }

    pub fn on_cancel(mut self, action: A) -> Self {
        let Kind::Leaf(_, Control::Field { cancel, .. }) = &mut self.kind else {
            panic!("on_cancel requires an input")
        };
        *cancel = Some(action);
        self
    }

    /// Read the UTF-8 selection on desktop when the button is pressed.
    /// The ordinary button action remains the fallback for headless input.
    #[must_use]
    pub fn on_editor_selection(
        mut self,
        editor: Key,
        action: fn(std::ops::Range<usize>) -> A,
    ) -> Self {
        let Kind::Leaf(_, Control::Button { selection, .. }) = &mut self.kind else {
            panic!("on_editor_selection requires a button")
        };
        *selection = Some(Box::new(EditorSelection { editor, action }));
        self
    }

    /// Use a compact template image on AppKit. Keep the full button name for
    /// assistive technology, the tooltip and platforms using text buttons.
    /// Set the fallback width before applying this modifier.
    pub fn icon(mut self, svg: &'static [u8]) -> Self {
        let Kind::Leaf(_, Control::Button { icon, .. }) = &mut self.kind else {
            panic!("icon requires a button")
        };
        *icon = Some(svg);
        if cfg!(all(target_os = "macos", feature = "native")) {
            self.width = self.height;
        }
        self
    }

    /// Draw a snapped vertical interval by dragging a bound button in a
    /// vertical viewport. Step zero starts at the content origin. A click
    /// or keyboard activation continues to send the original button action.
    pub fn select_vertical(
        mut self,
        step: f64,
        steps: u16,
        color: crate::Rgb,
        action: impl Fn(std::ops::Range<u16>) -> A + 'static,
    ) -> Self {
        assert!(step.is_finite() && step > 0. && steps != 0);
        let Kind::Leaf(
            _,
            Control::Button {
                range,
                binding: Some(_),
                ..
            },
        ) = &mut self.kind
        else {
            panic!("select_vertical requires a button with a stable binding")
        };
        *range = Some(Box::new(ButtonGesture::Selection(VerticalSelection {
            step,
            steps,
            color,
            action: Box::new(action),
        })));
        self
    }

    /// A press retains the source identity. A click without dragging
    /// continues to activate the button normally.
    pub fn drag_to_viewport(mut self, group: Key, id: u64) -> Self {
        let Kind::Leaf(
            _,
            Control::Button {
                range,
                binding: Some(_),
                ..
            },
        ) = &mut self.kind
        else {
            panic!("drag_to_viewport requires a button with a stable binding")
        };
        *range = Some(Box::new(ButtonGesture::Drag { group, id }));
        self
    }

    /// Resolve a preview in content coordinates, then recompute on release.
    /// Register one resolver per source group. The callback must be pure.
    /// Only the final action is dispatched.
    pub fn accept_drop(
        mut self,
        group: Key,
        resolve: impl Fn(ViewportDrop) -> Option<DropPreview<A>> + 'static,
    ) -> Self {
        let Kind::Viewport(viewport) = &mut self.kind else {
            panic!("accept_drop requires a viewport")
        };
        assert!(
            !viewport.drop_targets.iter().any(|d| d.group == group),
            "duplicate drop group"
        );
        viewport.drop_targets.push(DropTarget {
            group,
            resolve: Box::new(resolve),
        });
        self
    }

    /// Keep a content interval in view as available height changes. An
    /// interval taller than the viewport is aligned at its start. Clear
    /// this request when the user scrolls.
    pub fn reveal_vertical(mut self, range: std::ops::Range<f64>) -> Self {
        assert!(range.start.is_finite() && range.end.is_finite() && range.start <= range.end);
        let Kind::Viewport(viewport) = &mut self.kind else {
            panic!("reveal_vertical requires a vertical viewport")
        };
        viewport.reveal = Some(range);
        self
    }

    /// Changing this identity replaces the native button so a touch that
    /// began on an old request cannot end on the new one at the same key.
    pub fn button_binding(mut self, value: &ButtonBinding) -> Self {
        let Kind::Leaf(_, Control::Button { binding, .. }) = &mut self.kind else {
            panic!("button_binding requires a button")
        };
        *binding = Some(value.clone());
        self
    }

    /// Activate a button with a plain letter while focus is inside the
    /// named button group. This never intercepts text typed in another control.
    pub fn access_key(mut self, group: Key, letter: char) -> Self {
        assert!(letter.is_ascii_alphabetic(), "expected one ASCII letter");
        let Kind::Leaf(_, Control::Button { access_key, .. }) = &mut self.kind else {
            panic!("access_key requires a button")
        };
        *access_key = Some((group, letter.to_ascii_lowercase()));
        self
    }

    /// A mutually exclusive choice. Left and Right wrap through the enabled
    /// buttons in view order. Home and End select the first and last choices.
    pub fn radio_group(mut self, group: Key, selected: bool) -> Self {
        let Kind::Leaf(_, Control::Button { radio, .. }) = &mut self.kind else {
            panic!("radio_group requires a button")
        };
        *radio = Some((group, selected));
        self
    }

    /// Group buttons for vertical keyboard navigation in view order.
    /// Up, Down, Home and End move focus without activating a button.
    /// Disabled and collapsed buttons are skipped. The ends do not wrap.
    pub fn focus_group(mut self, group: Key) -> Self {
        let Kind::Leaf(_, Control::Button { focus_group, .. }) = &mut self.kind else {
            panic!("focus_group requires a button")
        };
        *focus_group = Some(group);
        self
    }

    /// Activate this button with an unmodified digit outside text entry.
    /// Duplicate bindings on the same visible page are ignored.
    pub fn digit(mut self, value: char) -> Self {
        assert!(value.is_ascii_digit(), "expected one digit");
        let Kind::Leaf(_, Control::Button { digit, .. }) = &mut self.kind else {
            panic!("digit requires a button")
        };
        *digit = Some(value);
        self
    }

    pub fn enabled(mut self, value: bool) -> Self {
        let Kind::Leaf(_, Control::Button { enabled, .. }) = &mut self.kind else {
            panic!("enabled requires a button")
        };
        *enabled = value;
        self
    }

    /// Keep at least this much vertical content inside a shorter viewport.
    /// AppKit, UIKit and headless sessions with scroll areas retain the
    /// viewport by key. Flat backends and nested areas use normal stack
    /// sizing.
    pub fn scroll_y(mut self, key: Key, content_height: u16) -> Self {
        self.scroll = Some((key, content_height.into(), ""));
        self
    }

    /// Scroll vertically like `scroll_y`, keeping this view's natural
    /// height as the content height.
    pub fn scroll_y_fit(mut self, key: Key) -> Self {
        self.scroll = Some((key, self.natural_height(), ""));
        self
    }

    /// Name a scroll area for assistive technologies. Has no effect on a
    /// view that does not scroll.
    pub fn scroll_label(mut self, label: &'static str) -> Self {
        if let Some((_, _, name)) = &mut self.scroll {
            *name = label;
        }
        self
    }

    /// Height that lays out a column without scaling its children: vertical
    /// padding, gaps and each child's fixed height, or for a flexible child
    /// the larger of its flex basis and its own natural height. Rows and
    /// leaves report their fixed height, or their vertical padding when it
    /// is unset.
    pub fn natural_height(&self) -> f64 {
        if let Some(height) = self.height {
            return height;
        }
        let padding = self.padding.1 * 2.;
        let Kind::Stack {
            horizontal: false,
            children,
        } = &self.kind
        else {
            return padding;
        };
        let gaps = u32::try_from(children.len().saturating_sub(1)).unwrap_or(u32::MAX);
        children
            .iter()
            .map(|child| {
                child
                    .height
                    .unwrap_or_else(|| child.natural_height().max(f64::from(child.flex_basis)))
            })
            .sum::<f64>()
            + self.gap * f64::from(gaps)
            + padding
    }

    pub(crate) fn place(
        self,
        bounds: Rect,
        backgrounds: &mut Vec<Background>,
        mut areas: Option<&mut Vec<ScrollArea>>,
        mut parent: Placement,
        targets: &mut Vec<WheelTarget<A>>,
        emit: &mut impl FnMut(Key, Control<A>, Rect, Placement),
    ) {
        let mut bounds = bounds;
        let mut scroll = parent.scroll;
        if let (Some((key, height, label)), Some(areas), None) =
            (self.scroll, areas.as_deref_mut(), scroll)
        {
            assert!(
                !areas.iter().any(|a| a.key == key),
                "duplicate scroll area: {key}"
            );
            let content_height = bounds.height.max(height);
            areas.push(ScrollArea {
                key,
                viewport: bounds,
                content_height,
                label,
            });
            scroll = Some(key);
            bounds = Rect {
                width: bounds.width,
                height: content_height,
                ..Default::default()
            };
        }
        parent.scroll = scroll;
        if let Some(color) = self.background {
            parent.background = Some(color);
            backgrounds.push(Background {
                scroll,
                bounds: bounds.inset(self.background_inset.into()),
                color,
                radius: self.radius,
                drop_list: self.drop_list,
                ring: None,
                square: self.square,
                header_of: parent.header_of,
            });
        }
        let (x, y) = self.padding;
        let area = if x == y {
            bounds.inset(x)
        } else {
            let dx = x.min(bounds.width / 2.);
            let dy = y.min(bounds.height / 2.);
            Rect {
                x: bounds.x + dx,
                y: bounds.y + dy,
                width: bounds.width - dx * 2.,
                height: bounds.height - dy * 2.,
            }
        };
        if let Kind::Viewport(viewport) = self.kind {
            let limit = (viewport.height - area.height).max(0.);
            let mut offset = viewport.offset.clamp(0., limit);
            if let Some(range) = viewport.reveal {
                offset = offset
                    .max(range.end - area.height)
                    .min(range.start)
                    .clamp(0., limit);
            }
            let mut clip_width = area.width;
            if scroll.is_none() {
                let mut target = WheelTarget {
                    bar: None,
                    bounds: area,
                    limit,
                    offset,
                    change: viewport.change,
                    drop_targets: viewport.drop_targets,
                };
                if let Some(style) = viewport.scrollbar {
                    target.bar = scrollbar::Bar::layout(style, &target, backgrounds, emit);
                    clip_width = target.content_bounds().width;
                }
                targets.push(target);
            }
            let visible = Rect {
                x: 0.,
                y: offset,
                width: area.width,
                height: area.height.min(viewport.height),
            };
            for (rect, child) in (viewport.content)(visible) {
                let x = rect.x.max(0.);
                let y = rect.y.max(offset);
                let width = (rect.x + rect.width).min(clip_width) - x;
                let height = (rect.y + rect.height).min(offset + visible.height) - y;
                if width > 0. && height > 0. {
                    let frame = Rect {
                        x: area.x + x,
                        y: area.y + y - offset,
                        width,
                        height,
                    };
                    child.place(
                        frame,
                        backgrounds,
                        areas.as_deref_mut(),
                        parent,
                        targets,
                        emit,
                    );
                }
            }
            return;
        }
        let Kind::Stack {
            horizontal,
            children,
        } = self.kind
        else {
            if let Kind::Leaf(key, control) = self.kind {
                let mut area = area;
                if let Some((header, scrolls)) = self.header {
                    let height = header.height.unwrap_or_default().min(area.height);
                    header.place(
                        Rect { height, ..area },
                        backgrounds,
                        areas.as_deref_mut(),
                        Placement {
                            header_of: scrolls.then_some(key),
                            ..parent
                        },
                        targets,
                        emit,
                    );
                    if !scrolls {
                        area = Rect {
                            y: area.y + height,
                            height: area.height - height,
                            ..area
                        };
                    }
                }
                let hit = if matches!(control, Control::Divider { .. }) {
                    Rect {
                        x: area.x - 4.,
                        width: area.width + 8.,
                        ..area
                    }
                } else {
                    area
                };
                emit(key, control, hit, parent);
            }
            return;
        };
        let extent = if horizontal { area.width } else { area.height };
        let main = |child: &View<A>| {
            if horizontal {
                child.width
            } else {
                child.height
            }
        };
        let gaps = children.len().saturating_sub(1);
        let gap_count = f64::from(u32::try_from(gaps).expect("control count exceeds u32"));
        let gap = self.gap.min(extent / gap_count.max(1.0_f64));
        let available = (extent - gap * gap_count).max(0.);
        let mut reserved = 0.;
        let mut flexible = 0.0_f64;
        for child in &children {
            if let Some(size) = main(child) {
                reserved += size;
            } else {
                reserved += f64::from(child.flex_basis);
                flexible += 1.;
            }
        }
        let scale = if reserved > available {
            available / reserved
        } else {
            1.
        };
        let share = (available - reserved).max(0.) / flexible.max(1.);
        let mut cursor = 0.;
        for child in children {
            let size = main(&child).map_or_else(
                || f64::from(child.flex_basis) * scale + share,
                |n| n * scale,
            );
            let mut frame = if horizontal {
                Rect {
                    x: area.x + cursor,
                    width: size,
                    height: child.height.unwrap_or(area.height).min(area.height),
                    ..area
                }
            } else {
                Rect {
                    y: area.y + cursor,
                    height: size,
                    width: child.width.unwrap_or(area.width).min(area.width),
                    ..area
                }
            };
            if !horizontal && child.flush_right && child.width.is_none() {
                frame.width = (bounds.x + bounds.width - frame.x).max(0.);
            } else if self.center_items {
                if horizontal {
                    frame.y += (area.height - frame.height) * 0.5;
                } else {
                    frame.x += (area.width - frame.width) * 0.5;
                }
            }
            child.place(
                frame,
                backgrounds,
                areas.as_deref_mut(),
                parent,
                targets,
                emit,
            );
            cursor += size + gap;
        }
    }
}

#[cfg(test)]
mod header_band_tests {
    use super::*;

    type Placed = Vec<(Key, Rect, Option<Key>)>;

    fn placed(scrolls: bool) -> (Placed, Vec<Background>, Rows) {
        let rows = Rows::new([crate::Item::new(1, "Row")])
            .expect("one row")
            .with_variable_cells(20, |_| 20, |item, _| label("cell", item.label.as_ref()));
        let header = row([label("search", "Search").height(30)]).background(crate::Rgb(1, 2, 3));
        let view: View<()> =
            list_box("list", "List", rows, |_| ()).header_band(header, 30, scrolls);
        let mut placed = Vec::new();
        let mut backgrounds = Vec::new();
        let mut list = None;
        view.place(
            Rect {
                x: 10.,
                y: 20.,
                width: 200.,
                height: 100.,
            },
            &mut backgrounds,
            None,
            Placement::default(),
            &mut Vec::new(),
            &mut |key, control, bounds, parent| {
                if let Control::List { rows, .. } = control {
                    list = Some(rows);
                }
                placed.push((key, bounds, parent.header_of));
            },
        );
        (placed, backgrounds, list.expect("list placed"))
    }

    #[test]
    fn a_fixed_header_band_sits_above_the_rows_and_a_scrolling_one_inside_them() {
        let band = Rect {
            x: 10.,
            y: 20.,
            width: 200.,
            height: 30.,
        };
        let (fixed, fills, rows) = placed(false);
        assert_eq!(
            fixed.iter().map(|(key, _, _)| *key).collect::<Vec<_>>(),
            ["search", "list"],
            "the header precedes the list"
        );
        assert_eq!(fixed[0], ("search", band, None));
        assert_eq!(
            fixed[1],
            (
                "list",
                Rect {
                    y: 50.,
                    height: 70.,
                    ..band
                },
                None
            ),
            "rows start below the band"
        );
        assert_eq!(rows.header_height_at(0), 0);
        assert_eq!((fills[0].bounds, fills[0].header_of), (band, None));
        let (scrolling, fills, rows) = placed(true);
        assert_eq!(scrolling[0], ("search", band, Some("list")));
        assert_eq!(
            scrolling[1],
            (
                "list",
                Rect {
                    height: 100.,
                    ..band
                },
                None
            )
        );
        assert_eq!(
            rows.header_height_at(0),
            30,
            "the first row reserves the band"
        );
        assert_eq!(fills[0].header_of, Some("list"), "the list paints the fill");
    }
}
