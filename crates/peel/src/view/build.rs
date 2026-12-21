use super::{
    Caption, Control, DividerEvent, Key, Kind, Rect, SquareEdges, StateColors, View, Viewport,
};
use crate::{Rows, Scene, TextSnapshot};
use std::rc::Rc;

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
        rigid: false,
        center_items: false,
        flush_right: false,
        gap: 8.,
        padding: (0., 0.),
        background: None,
        background_inset: 0,
        meter: None,
        state_fill: StateColors::default(),
        drop_list: None,
        radius: 0,
        square: SquareEdges::default(),
        header: None,
        footer: None,
        group: None,
    }
}

/// Occupy a share of a stack's free space without allocating a native view.
pub fn spacer<A>() -> View<A> {
    column([])
}

pub fn overlay<A>(content: View<A>, foreground: View<A>) -> View<A> {
    view(Kind::Overlay(Box::new([content, foreground])))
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
            header_height: 0,
            footer_height: 0,
            style: None,
            name: name.into(),
            text,
            actions: Rc::default(),
            reveals: Rc::default(),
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
            horizontal: false,
            name: name.into(),
            change,
        },
    ))
    .width(1)
}

#[cfg(target_os = "macos")]
pub fn horizontal_divider<A>(
    key: Key,
    name: impl Into<String>,
    change: fn(DividerEvent) -> A,
) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Divider {
            horizontal: true,
            name: name.into(),
            change,
        },
    ))
    .height(1)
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
    pub font: crate::Font,
    pub drawing: crate::Drawing,
    pub adjustable_value: Option<String>,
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
            drawing: Some(Box::new(DrawingLayer {
                font: crate::Font::default(),
                drawing,
                change,
                adjustable_value: None,
            })),
        },
    ))
}

impl<A> View<A> {
    /// Use this face for the drawing’s text on AppKit. Each item retains its own point size.
    pub fn drawing_font(mut self, font: crate::Font) -> Self {
        let Kind::Leaf(
            _,
            Control::Canvas {
                drawing: Some(layer),
                ..
            },
        ) = &mut self.kind
        else {
            panic!("drawing_font requires an interactive drawing")
        };
        layer.font = font;
        self
    }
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
            expanded: None,
            toggled: None,
            checkbox: false,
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
            presentation: None,
            command: None,
            change_at: None,
            header: None,
            caret_guard: None,
            cursor: None,
            arrows: None,
            submit: None,
            blur: None,
        },
    ))
}

pub fn input<A>(
    key: Key,
    name: impl Into<String>,
    value: impl Into<String>,
    change: fn(String) -> A,
) -> View<A> {
    field(
        key,
        name.into(),
        value.into(),
        crate::FieldChange::Text(change),
    )
}

pub(crate) fn secure_field<A>(key: Key, name: String, change: crate::FieldChange<A>) -> View<A> {
    field(key, name, String::new(), change)
}

fn field<A>(key: Key, name: String, value: String, change: crate::FieldChange<A>) -> View<A> {
    view(Kind::Leaf(
        key,
        Control::Field {
            enabled: true,
            name,
            value,
            change,
            target: None,
            plain: false,
            cancel: None,
            submit: None,
            shift_submit: None,
            field_keys: Vec::new(),
            arrows: None,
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
            viewport: None,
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
