use crate::{ControlStyle, Rows, Scene, TextAction, TextSnapshot};
use std::rc::Rc;

mod access;
pub use access::AccessGroup;
mod build;
mod editing;
mod focus;
pub(crate) use focus::{StateColors, StateFill};
#[cfg(test)]
mod header_band_tests;
mod layout;
#[cfg(test)]
mod reveal_tests;
mod rows;
#[path = "viewport_scrollbar.rs"]
pub(crate) mod scrollbar;
#[cfg(test)]
mod shrink_tests;

pub use build::*;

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
        footer_height: u16,
        style: Option<Box<ControlStyle>>,
        name: String,
        text: TextSnapshot,
        actions: Rc<[TextAction<A>]>,
        reveals: Rc<[crate::HoverReveal]>,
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
        expanded: Option<bool>,
        toggled: Option<bool>,
        checkbox: bool,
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
        presentation: Option<crate::edit::Presentation>,
        command: Option<crate::edit::CommandHandler>,
        change_at: Option<EditorChange<A>>,
        header: Option<crate::edit::HeaderAction<A>>,
        caret_guard: Option<Box<(usize, A)>>,
        arrows: Option<Box<[A; 2]>>,
        submit: Option<A>,
    },
    Field {
        enabled: bool,
        name: String,
        value: String,
        change: crate::FieldChange<A>,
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
        transfer: Option<Box<RowTransfer<A>>>,
        context: Option<fn(u64, Key) -> A>,
        edit_command: Option<Key>,
        wrap: bool,
    },
    Group(Box<access::AccessGroup>),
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
    Group,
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
                    expanded,
                    toggled,
                    checkbox,
                    style,
                    icon,
                    ..
                },
                Self::Button {
                    title: t,
                    enabled: e,
                    radio: r,
                    expanded: x,
                    toggled: p,
                    checkbox: c,
                    style: s,
                    icon: i,
                    ..
                },
            ) => {
                enabled == e
                    && radio == r
                    && expanded == x
                    && toggled == p
                    && checkbox == c
                    && title == t
                    && style == s
                    && icon == i
            }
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
            Self::Group(group) => &group.name,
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
            Self::Group(_) => Role::Group,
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
    pub(crate) state: Option<StateFill>,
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
    pub(crate) action: Option<fn(u64, Key) -> A>,
    pub(crate) within: bool,
}

/// A layout tree. Rows and columns share remaining space between flexible children.
pub struct View<A> {
    kind: Kind<A>,
    scroll: Option<(Key, f64, &'static str)>,
    width: Option<f64>,
    height: Option<f64>,
    flex_basis: u16,
    rigid: bool,
    center_items: bool,
    flush_right: bool,
    gap: f64,
    padding: (f64, f64),
    background: Option<crate::Rgb>,
    background_inset: u16,
    state_fill: StateColors,
    drop_list: Option<Key>,
    radius: u16,
    square: SquareEdges,
    band: Option<(Box<View<A>>, bool)>,
    group: Option<Box<(Key, access::AccessGroup)>>,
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
    pub focus: Option<u32>,
    pub zone: Option<u32>,
    pub group: Option<Key>,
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

    /// Hide ranges of a document until the pointer is over their hover
    /// ranges. See [`crate::HoverReveal`].
    pub fn hover_reveals(mut self, value: Rc<[crate::HoverReveal]>) -> Self {
        let Kind::Leaf(_, Control::Document { reveals, text, .. }) = &mut self.kind else {
            panic!("hover_reveals requires a document")
        };
        let len = text.utf16_len();
        debug_assert!(value.iter().all(|r| r.hover.start <= r.hover.end
            && r.hover.end <= len
            && r.shown.start <= r.shown.end
            && r.shown.end <= len));
        *reveals = value;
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
        self.band = Some((Box::new(header.height(height)), scrolls));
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

    /// Keep a fixed size on the parent stack's main axis when the stack
    /// overflows. Its other children shrink first; when the kept children
    /// alone overflow, every child shrinks.
    pub fn no_shrink(mut self) -> Self {
        self.rigid = true;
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

    /// Enable or disable a button or single-line input, including a secure field.
    pub fn enabled(mut self, value: bool) -> Self {
        match self.control_mut() {
            Some(Control::Field { enabled, .. } | Control::Button { enabled, .. }) => {
                *enabled = value
            }
            _ => panic!("enabled requires a field or button"),
        }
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
}
