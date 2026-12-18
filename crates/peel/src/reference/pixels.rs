use super::{Error, Rect, Rgb, Scene};

/// Top-down, tightly packed, opaque sRGB pixels. The renderer reuses the
/// allocation when the next frame fits in the same capacity.
#[derive(Default)]
pub struct Frame {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pixels: Vec<[u8; 4]>,
}

#[derive(Clone, Copy)]
pub(super) struct BoxPx {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Rounded physical edges saturate at the signed coordinate limits before clipping"
)]
pub(super) fn edge(value: f64) -> i32 {
    value.round() as i32
}

impl BoxPx {
    pub fn from_rect(rect: Rect, scale: f64) -> Self {
        Self {
            x0: edge(rect.x * scale),
            y0: edge(rect.y * scale),
            x1: edge((rect.x + rect.width) * scale),
            y1: edge((rect.y + rect.height) * scale),
        }
    }

    pub fn intersect(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    fn coverage(self, x: i32, y: i32, radius: f64, inset: f64) -> f64 {
        let dx = (f64::from(x) - f64::from(self.x0)).min(f64::from(self.x1) - f64::from(x) - 1.)
            + 0.5
            - inset;
        let dy = (f64::from(y) - f64::from(self.y0)).min(f64::from(self.y1) - f64::from(y) - 1.)
            + 0.5
            - inset;
        let r = (radius - inset).max(0.);
        let d = if dx >= r || dy >= r {
            dx.min(dy)
        } else {
            r - ((r - dx).powi(2) + (r - dy).powi(2)).sqrt()
        };
        (d + 0.5).clamp(0., 1.)
    }
}

impl Frame {
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn rgba(&self) -> &[u8] {
        self.pixels.as_flattened()
    }

    pub(super) fn reset(&mut self, bounds: Rect, scale: f64, color: Rgb) -> Result<(), Error> {
        self.clear(bounds, scale, [color.0, color.1, color.2, 255])
    }

    pub(super) fn clear(&mut self, bounds: Rect, scale: f64, clear: [u8; 4]) -> Result<(), Error> {
        if !scale.is_finite() || scale <= 0. {
            return Err(Error::InvalidSize);
        }
        let width = u32::try_from(edge(bounds.width * scale)).map_err(|_| Error::InvalidSize)?;
        let height = u32::try_from(edge(bounds.height * scale)).map_err(|_| Error::InvalidSize)?;
        let count = width
            .checked_mul(height)
            .filter(|n| (1..=64 * 1024 * 1024).contains(n))
            .ok_or(Error::InvalidSize)?;
        let len = usize::try_from(count).map_err(|_| Error::InvalidSize)?;
        self.pixels
            .try_reserve(len.saturating_sub(self.pixels.len()))
            .map_err(|_| Error::InvalidSize)?;
        self.pixels.truncate(len);
        self.pixels.fill(clear);
        self.pixels.resize(len, clear);
        self.width = width;
        self.height = height;
        Ok(())
    }

    pub(super) fn clip(&self, b: BoxPx) -> BoxPx {
        b.intersect(BoxPx {
            x0: 0,
            y0: 0,
            x1: i32::try_from(self.width).expect("bounded width"),
            y1: i32::try_from(self.height).expect("bounded height"),
        })
    }

    fn index(&self, x: i32, y: i32) -> usize {
        usize::try_from(i64::from(y) * i64::from(self.width) + i64::from(x))
            .expect("clipped coordinates")
    }

    pub(super) fn blend(&mut self, x: i32, y: i32, color: Rgb, alpha: u8) {
        let idx = self.index(x, y);
        let dest = &mut self.pixels[idx];
        let a = u32::from(alpha);
        for (channel, src) in dest.iter_mut().zip([color.0, color.1, color.2, 255]) {
            *channel =
                u8::try_from((u32::from(src) * a + u32::from(*channel) * (255 - a) + 127) / 255)
                    .expect("weighted average");
        }
    }

    pub(super) fn fill(&mut self, b: BoxPx, radius: f64, color: Rgb) {
        self.rounded(b, radius, color, None);
    }

    pub(super) fn outline(&mut self, b: BoxPx, radius: f64, width: f64, color: Rgb) {
        self.rounded(b, radius, color, Some(width));
    }

    fn rounded(&mut self, b: BoxPx, radius: f64, color: Rgb, stroke: Option<f64>) {
        let clip = self.clip(b);
        if clip.x0 >= clip.x1 || clip.y0 >= clip.y1 {
            return;
        }
        let r =
            radius.min(0.5 * f64::from(b.x1.saturating_sub(b.x0).min(b.y1.saturating_sub(b.y0))));
        let band = edge(r.max(stroke.unwrap_or_default()).ceil());
        for y in clip.y0..clip.y1 {
            let middle = y >= b.y0.saturating_add(band) && y < b.y1.saturating_sub(band);
            let left = if middle || stroke.is_none() {
                b.x0.saturating_add(band).clamp(clip.x0, clip.x1)
            } else {
                clip.x1
            };
            let right = b.x1.saturating_sub(band).clamp(left, clip.x1);
            if stroke.is_none() && left < right {
                let start = self.index(left, y);
                let end = self.index(right, y);
                self.pixels[start..end].fill([color.0, color.1, color.2, 255]);
            }
            for x in (clip.x0..left).chain(right..clip.x1) {
                let outer = b.coverage(x, y, r, 0.);
                let inner = stroke.map_or(0., |w| b.coverage(x, y, r, w));
                let alpha = u8::try_from(edge(255. * (outer - inner).clamp(0., 1.)))
                    .expect("bounded coverage");
                self.blend(x, y, color, alpha);
            }
        }
    }

    pub(super) fn scene(&mut self, rect: Rect, scale: f64, scene: &Scene) {
        let bounds = BoxPx::from_rect(rect, scale);
        self.fill(bounds, 0., scene.background);
        for &[x, y, w, h, r, g, b, _] in scene.instances() {
            let quad = Rect {
                x: rect.x + f64::from(x) * rect.width,
                y: rect.y + f64::from(y) * rect.height,
                width: f64::from(w) * rect.width,
                height: f64::from(h) * rect.height,
            };
            let channel = |v| u8::try_from(edge(f64::from(v) * 255.)).expect("scene channel");
            self.fill(
                BoxPx::from_rect(quad, scale).intersect(bounds),
                0.,
                Rgb(channel(r), channel(g), channel(b)),
            );
        }
    }
}
