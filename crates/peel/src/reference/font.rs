use super::{pixels::edge, BoxPx, ControlStyle, Frame, Rgb};
use crate::Font;
use skrifa::{
    instance::{LocationRef, Size},
    outline::OutlinePen,
    FontRef, MetadataProvider,
};
use std::collections::HashMap;

pub(super) struct Line<'a> {
    pub text: &'a str,
    pub style: &'a ControlStyle,
    pub bounds: BoxPx,
    pub button: bool,
    pub scale: f64,
    pub enabled: bool,
    pub ink: Rgb,
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
struct Face {
    address: usize,
    len: usize,
    size: u32,
}

struct Glyph {
    left: i32,
    top: i32,
    width: i32,
    advance: f64,
    ascent: f64,
    cap_height: f64,
    mask: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Cache {
    glyphs: HashMap<(Face, u8), Glyph>,
    bytes: usize,
}

impl Cache {
    pub(super) fn paint(&mut self, frame: &mut Frame, line: Line<'_>) -> bool {
        let Font::Embedded(bytes) = line.style.text.font else {
            return false;
        };
        if !line.text.bytes().all(|c| (32..=126).contains(&c)) {
            return false;
        }
        let size = edge(f64::from(line.style.text.size) * line.scale * 64.);
        if !(64..=64 * 256).contains(&size) {
            return false;
        }
        let px = f32::from(u16::try_from(size).expect("bounded type size")) / 64.;
        let face = Face {
            address: bytes.as_ptr().addr(),
            len: bytes.len(),
            size: px.to_bits(),
        };
        if self.bytes >= 4 * 1024 * 1024 || self.glyphs.len() >= 4096 {
            self.glyphs.clear();
            self.bytes = 0;
        }
        let mut width = 0.;
        for c in line.text.bytes() {
            let glyph = match self.glyphs.entry((face, c)) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let Some(g) = Glyph::load(bytes, px, c) else {
                        return false;
                    };
                    self.bytes += g.mask.len();
                    e.insert(g)
                }
            };
            width += glyph.advance;
        }
        let b = line.bounds;
        let left = f64::from(b.x0);
        let right = f64::from(b.x1);
        let default_inset = if line.button { 0 } else { 2 };
        let pad = f64::from(line.style.text_padding.map_or(default_inset, |p| p.0)) * line.scale;
        if line.button && right - left - pad * 2. < width {
            return false;
        }
        let mut x = if line.style.trailing {
            right - width - pad
        } else if line.style.centered || line.button && !line.style.leading {
            (left + right - width) * 0.5
        } else {
            left + pad
        };
        let middle = (f64::from(b.y0) + f64::from(b.y1)) * 0.5;
        let clip = frame.clip(b);
        for c in line.text.bytes() {
            let g = &self.glyphs[&(face, c)];
            let gx = edge(x).saturating_add(g.left);
            let baseline = if line.button {
                middle + g.cap_height * 0.5
            } else {
                f64::from(b.y0) + g.ascent.floor()
            };
            let gy = edge(baseline).saturating_add(g.top);
            if g.width > 0 {
                let w = usize::try_from(g.width).expect("positive glyph width");
                let h = i32::try_from(g.mask.len() / w).expect("glyph height");
                let right = gx.saturating_add(g.width).min(clip.x1);
                for y in gy.max(clip.y0)..gy.saturating_add(h).min(clip.y1) {
                    let row = usize::try_from(y - gy).expect("local y") * w;
                    for x in gx.max(clip.x0)..right {
                        let alpha = g.mask[row + usize::try_from(x - gx).expect("local x")];
                        frame.blend(x, y, line.ink, if line.enabled { alpha } else { alpha / 2 });
                    }
                }
            }
            x += g.advance;
        }
        true
    }
}

impl Glyph {
    fn load(bytes: &[u8], px: f32, c: u8) -> Option<Self> {
        let font = FontRef::new(bytes).ok()?;
        let id = font.charmap().map(char::from(c))?;
        let size = Size::new(px);
        let location = LocationRef::default();
        let metrics = font.metrics(size, location);
        let advance = font.glyph_metrics(size, location).advance_width(id)?;
        let mut path = Path::default();
        font.outline_glyphs().get(id)?.draw(size, &mut path).ok()?;
        path.close();
        let mut glyph = Self {
            left: 0,
            top: 0,
            width: 0,
            advance: f64::from(advance),
            ascent: f64::from(metrics.ascent),
            cap_height: f64::from(
                metrics
                    .cap_height
                    .unwrap_or(metrics.ascent + metrics.descent),
            ),
            mask: Vec::new(),
        };
        if !path.edges.is_empty() {
            path.rasterize(&mut glyph)?;
        }
        Some(glyph)
    }
}

#[derive(Default, Clone, Copy)]
struct Point(f64, f64);

impl Point {
    fn new(x: f32, y: f32) -> Self {
        Self(f64::from(x), -f64::from(y))
    }
    fn mid(self, b: Self) -> Self {
        Self((self.0 + b.0) * 0.5, (self.1 + b.1) * 0.5)
    }
    fn distance_sq(self, b: Self) -> f64 {
        (self.0 - b.0).powi(2) + (self.1 - b.1).powi(2)
    }
}

#[derive(Default)]
struct Path {
    start: Point,
    current: Point,
    edges: Vec<(Point, Point)>,
}

impl OutlinePen for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.start = Point::new(x, y);
        self.current = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.line(Point::new(x, y));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.quad(Point::new(cx, cy), Point::new(x, y), 0);
    }
    fn curve_to(&mut self, bx: f32, by: f32, cx: f32, cy: f32, x: f32, y: f32) {
        self.cubic(Point::new(bx, by), Point::new(cx, cy), Point::new(x, y), 0);
    }
    fn close(&mut self) {
        self.line(self.start);
    }
}

impl Path {
    fn line(&mut self, end: Point) {
        if self.current.1 != end.1 {
            self.edges.push((self.current, end));
        }
        self.current = end;
    }
    fn quad(&mut self, b: Point, c: Point, depth: u8) {
        let a = self.current;
        if depth == 10 || b.distance_sq(a.mid(c)) <= 0.01 {
            self.line(c);
            return;
        }
        let (ab, bc) = (a.mid(b), b.mid(c));
        self.quad(ab, ab.mid(bc), depth + 1);
        self.quad(bc, c, depth + 1);
    }
    fn cubic(&mut self, b: Point, c: Point, d: Point, depth: u8) {
        let a = self.current;
        if depth == 10 || b.distance_sq(a.mid(c)).max(c.distance_sq(b.mid(d))) <= 0.01 {
            self.line(d);
            return;
        }
        let (ab, bc, cd) = (a.mid(b), b.mid(c), c.mid(d));
        let (abc, bcd) = (ab.mid(bc), bc.mid(cd));
        self.cubic(ab, abc, abc.mid(bcd), depth + 1);
        self.cubic(bcd, cd, d, depth + 1);
    }

    fn spans(
        &self,
        line: f64,
        left: i32,
        grow: f64,
        crossings: &mut Vec<(f64, i32)>,
        spans: &mut Vec<(f64, f64)>,
    ) {
        crossings.clear();
        for &(a, b) in &self.edges {
            if (a.1 > line) != (b.1 > line) {
                let x = a.0 + (line - a.1) * (b.0 - a.0) / (b.1 - a.1) - f64::from(left);
                crossings.push((x, if a.1 < b.1 { 1 } else { -1 }));
            }
        }
        crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0;
        let mut start = 0.;
        for &(x, delta) in crossings.iter() {
            if winding == 0 {
                start = x;
            }
            winding += delta;
            if winding == 0 && start < x {
                spans.push((start - grow, x + grow));
            }
        }
    }

    fn rasterize(self, glyph: &mut Glyph) -> Option<()> {
        let (mut left, mut top, mut right, mut bottom) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for &(a, b) in &self.edges {
            for Point(x, y) in [a, b] {
                left = left.min(edge(x.floor()));
                top = top.min(edge(y.floor()));
                right = right.max(edge(x.ceil()));
                bottom = bottom.max(edge(y.ceil()));
            }
        }
        left = left.checked_sub(1)?;
        top = top.checked_sub(1)?;
        right = right.checked_add(1)?;
        bottom = bottom.checked_add(1)?;
        let width = right.checked_sub(left)?;
        let height = bottom.checked_sub(top)?;
        if !(1..=512).contains(&width) || !(1..=512).contains(&height) {
            return None;
        }
        glyph.left = left;
        glyph.top = top;
        glyph.width = width;
        glyph.mask.reserve(usize::try_from(width * height).ok()?);
        let mut crossings = Vec::with_capacity(self.edges.len());
        let mut spans = Vec::new();
        let mut coverage = vec![0.; usize::try_from(width).ok()?];
        for y in top..bottom {
            coverage.fill(0.);
            for sample in 0..8 {
                let line = f64::from(y) + (f64::from(sample) + 0.5) / 8.;
                spans.clear();
                self.spans(line, left, 0.25, &mut crossings, &mut spans);
                self.spans(line - 0.25, left, 0., &mut crossings, &mut spans);
                self.spans(line + 0.25, left, 0., &mut crossings, &mut spans);
                spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let mut covered = 0.;
                for &(start, end) in &spans {
                    let start = start.max(covered);
                    if start >= end {
                        continue;
                    }
                    for x in edge(start.floor()).max(0)..edge(end.ceil()).min(width) {
                        let overlap = end.min(f64::from(x) + 1.) - start.max(f64::from(x));
                        coverage[usize::try_from(x).ok()?] += overlap;
                    }
                    covered = end;
                }
            }
            for &value in &coverage {
                glyph
                    .mask
                    .push(u8::try_from(edge(value.clamp(0., 8.) * 255. / 8.)).ok()?);
            }
        }
        Some(())
    }
}
