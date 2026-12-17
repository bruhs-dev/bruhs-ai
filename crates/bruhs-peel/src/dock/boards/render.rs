use bruhs_models::{
    num::{ToFloatLossy, ToIntSaturating},
    whiteboard::{self as board, BoardInput, Point, Rect, Shape, ShapeKind},
};
use peel::{DrawItem, Drawing};
use std::{collections::BTreeMap, sync::Arc};

#[cfg(test)]
mod tests;

type Color = [u8; 4];
type Stroke = (Color, f64);

fn rgba(color: board::Color) -> Color {
    [color.r, color.g, color.b, color.a]
}

fn corners(rect: Rect) -> [Point; 4] {
    [
        Point::new(rect.x, rect.y),
        Point::new(rect.right(), rect.y),
        Point::new(rect.right(), rect.bottom()),
        Point::new(rect.x, rect.bottom()),
    ]
}

fn xy(point: Point) -> (f64, f64) {
    (point.x, point.y)
}

#[derive(Default)]
pub(super) struct Projection {
    revision: Option<u64>,
    ordered: Vec<(Rect, String)>,
    moving: Vec<String>,
    selected: Option<Rect>,
}

impl Projection {
    fn sync(&mut self, editor: &board::BoardEditor) {
        let doc = editor.document();
        if self.revision == Some(doc.revision) {
            return;
        }
        self.ordered.clear();
        self.ordered.extend(
            editor
                .ordered()
                .take(doc.shapes.len())
                .filter(|s| !matches!(s.kind, ShapeKind::Group))
                .map(|s| {
                    let rect = board::bounds(doc, s);
                    let bounds = if matches!(s.kind, ShapeKind::Arrow { .. }) {
                        rect.expanded(1.5 * s.style.stroke_width)
                    } else {
                        rect
                    };
                    (bounds, s.id.clone())
                }),
        );
        self.moving.clear();
        self.selected = None;
        self.revision = Some(doc.revision);
    }
    fn visible<'a>(
        &'a self,
        editor: &'a board::BoardEditor,
        viewport: Rect,
    ) -> impl Iterator<Item = &'a Shape> {
        let swept = editor
            .movement
            .as_ref()
            .map_or(viewport, |drag| {
                viewport.union(viewport.translated(Point::new(-drag.delta.x, -drag.delta.y)))
            })
            .expanded(0.001);
        self.ordered
            .iter()
            .filter(move |(bounds, _)| bounds.intersects(swept))
            .filter_map(|(_, id)| editor.document().shapes.get(id))
            .chain(editor.draft.iter())
            .filter(move |shape| {
                !matches!(shape.kind, ShapeKind::Group)
                    && board::display_bounds(editor, shape).intersects(viewport)
            })
    }
    fn selection(&mut self, editor: &board::BoardEditor) -> Option<Rect> {
        let Some(drag) = &editor.movement else {
            return editor.selected_bounds();
        };
        if self.moving.len() != drag.ids.len() || !self.moving.iter().eq(&drag.ids) {
            self.moving.clear();
            self.moving.extend(drag.ids.iter().cloned());
            self.selected = editor.selected_bounds();
        }
        self.selected.map(|r| r.translated(drag.delta))
    }
    pub(super) fn drawing(
        &mut self,
        input: &BoardInput,
        images: &BTreeMap<String, Arc<[u8]>>,
        width: f64,
        height: f64,
    ) -> Drawing {
        let editor = &input.editor;
        let camera = editor.camera;
        let viewport = camera.viewport(width, height);
        let mut items = Vec::new();
        if width > 0. && height > 0. && camera.zoom.is_finite() && viewport.validate().is_ok() {
            self.sync(editor);
            for shape in self.visible(editor, viewport) {
                let delta = editor
                    .movement
                    .as_ref()
                    .filter(|drag| drag.ids.contains(&shape.id))
                    .map_or(Point::default(), |drag| drag.delta);
                let rect = shape.rect;
                let map = |p: Point| {
                    xy(camera.screen(p.rotate(rect.center(), shape.rotation).offset(delta)))
                };
                let stroke = (
                    rgba(shape.style.stroke),
                    shape.style.stroke_width * camera.zoom,
                );
                if !stroke.1.is_finite() {
                    continue;
                }
                let fill = shape.style.fill.map(rgba);
                let path = |points, closed, fill| DrawItem::Path {
                    points,
                    closed,
                    fill,
                    stroke: (stroke.1 > 0.).then_some(stroke),
                };
                match &shape.kind {
                    ShapeKind::Group | ShapeKind::Text => {}
                    ShapeKind::Image { asset_id } => {
                        if let Some(bytes) = images.get(asset_id) {
                            let origin = camera.screen(Point::new(rect.x, rect.y).offset(delta));
                            items.push(DrawItem::Image {
                                bounds: peel::Rect {
                                    x: origin.x,
                                    y: origin.y,
                                    width: rect.w * camera.zoom,
                                    height: rect.h * camera.zoom,
                                },
                                rotation: shape.rotation,
                                bytes: Arc::clone(bytes),
                            });
                        }
                    }
                    ShapeKind::Arrow { start, end } => {
                        let endpoint =
                            |end| camera.screen(board::display_endpoint(editor, shape, end));
                        arrow(
                            &mut items,
                            endpoint(start),
                            endpoint(end),
                            stroke,
                            shape.style.dashed,
                            camera.zoom,
                            Rect::new(0., 0., width, height),
                        );
                    }
                    ShapeKind::Rectangle | ShapeKind::Note => {
                        items.push(path(corners(rect).map(map).to_vec(), true, fill))
                    }
                    ShapeKind::Frame => {
                        items.push(path(corners(rect).map(map).to_vec(), true, None))
                    }
                    ShapeKind::Freehand { points } => {
                        items.push(path(points.iter().copied().map(map).collect(), false, None))
                    }
                    ShapeKind::Ellipse => {
                        items.push(path(ellipse(rect, camera.zoom, map), true, fill))
                    }
                }
                if !shape.text.is_empty() {
                    text(&mut items, editor, shape);
                }
            }
            let selection = self.selection(editor);
            for (bounds, fill) in [
                (selection, None),
                (editor.selection_box, Some([65, 105, 225, 32])),
            ] {
                if let Some(area) = bounds.filter(|r| r.intersects(viewport)) {
                    items.push(DrawItem::Path {
                        points: corners(area).map(|p| xy(camera.screen(p))).to_vec(),
                        closed: true,
                        fill,
                        stroke: Some(([65, 105, 225, 255], 1.)),
                    });
                }
            }
        }
        Drawing {
            background: rgba(editor.document().background),
            items: items.into(),
        }
    }
}
fn ellipse(r: Rect, zoom: f64, map: impl Fn(Point) -> (f64, f64)) -> Vec<(f64, f64)> {
    let radius = r.w.max(r.h) * zoom / 2.;
    let count = (std::f64::consts::TAU * radius.sqrt())
        .ceil()
        .to_usize_saturating()
        .clamp(12, 1024)
        .next_multiple_of(4);
    let center = r.center();
    (0..count)
        .map(|index| {
            let angle = std::f64::consts::TAU * index.to_f64_lossy() / count.to_f64_lossy();
            let (sin, cos) = angle.sin_cos();
            map(Point::new(
                center.x + r.w * cos / 2.,
                center.y + r.h * sin / 2.,
            ))
        })
        .collect()
}

fn text(items: &mut Vec<DrawItem>, editor: &board::BoardEditor, shape: &Shape) {
    let camera = editor.camera;
    let anchor = camera.screen(board::display_text_anchor(editor, shape));
    let size = shape.style.font_size * camera.zoom;
    let height = size * 1.35;
    if !anchor.finite() || !height.is_finite() {
        return;
    }
    let centered = !matches!(shape.kind, ShapeKind::Text | ShapeKind::Frame);
    for (index, line) in shape.text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let width = (shape.rect.w * camera.zoom).max(size * line.chars().count().to_f64_lossy());
        if !width.is_finite() {
            continue;
        }
        let offset = Point::new(
            if centered { 0. } else { width / 2. },
            index.to_f64_lossy() * height,
        );
        let center = anchor.offset(offset.rotate(Point::default(), shape.rotation));
        items.push(DrawItem::Text {
            bounds: peel::Rect {
                x: center.x - width / 2.,
                y: center.y - height / 2.,
                width,
                height,
            },
            rotation: shape.rotation,
            centered,
            text: line.into(),
            color: rgba(shape.style.stroke),
            size,
        });
    }
}

fn arrow(
    items: &mut Vec<DrawItem>,
    start: Point,
    end: Point,
    stroke: Stroke,
    dashed: bool,
    zoom: f64,
    viewport: Rect,
) {
    let length = start.distance(end);
    if length == 0. || !length.is_finite() || stroke.1 <= 0. {
        return;
    }
    let dx = (end.x - start.x) / length;
    let dy = (end.y - start.y) / length;
    let head = stroke.1 * 5.;
    let mut line = |a: Point, b: Point| {
        items.push(DrawItem::Path {
            points: vec![xy(a), xy(b)],
            closed: false,
            fill: None,
            stroke: Some(stroke),
        })
    };
    if dashed {
        let visible = viewport.expanded(stroke.1);
        let (mut from, mut to) = (0.0_f64, length);
        for (origin, direction, low, high) in [
            (start.x, dx, visible.x, visible.right()),
            (start.y, dy, visible.y, visible.bottom()),
        ] {
            if direction == 0. {
                if !(low..=high).contains(&origin) {
                    to = 0.;
                }
                continue;
            }
            let a = (low - origin) / direction;
            let b = (high - origin) / direction;
            from = from.max(a.min(b));
            to = to.min(a.max(b));
        }
        if from < to {
            let period = 10. * zoom;
            let first = (from / period).floor() * period;
            let count = ((to - first) / period).ceil().to_usize_saturating();
            let at = |distance: f64| start.offset(Point::new(dx * distance, dy * distance));
            if count > 32768 {
                line(at(from), at(to));
            } else {
                for index in 0..count {
                    let a = first + index.to_f64_lossy() * period;
                    let b = (a + 6. * zoom).min(length);
                    if b > from && a < to {
                        line(at(a), at(b));
                    }
                }
            }
        }
    } else {
        line(start, end);
    }
    if viewport.expanded(head * 1.2).contains(end) {
        let base = end.offset(Point::new(-dx * head, -dy * head));
        items.push(DrawItem::Path {
            points: vec![
                xy(end),
                xy(base.offset(Point::new(-dy * head / 2., dx * head / 2.))),
                xy(base.offset(Point::new(dy * head / 2., -dx * head / 2.))),
            ],
            closed: true,
            fill: Some(stroke.0),
            stroke: None,
        });
    }
}

#[cfg(test)]
mod trace;
