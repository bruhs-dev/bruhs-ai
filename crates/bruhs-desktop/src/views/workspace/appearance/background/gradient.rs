//! CSS gradient color stops, interpolation and native texture generation.
mod geometry;
use super::style::{comma_list, words, Length};
use bruhs_models::num::{ToFloatLossy, ToIntSaturating};
use geometry::{angle, Projection, Shape};
use image::{Rgba, RgbaImage};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StopPosition {
    Length(Length),
    Angle(i64),
}

impl StopPosition {
    fn parse(token: &str, conic: bool) -> Option<Self> {
        if conic && !token.ends_with('%') {
            return angle(token).map(Self::Angle);
        }
        let length = Length::parse(token)?;
        (length != Length::Auto).then_some(Self::Length(length))
    }

    fn value(self, span: f32, zoom: f32) -> Option<f32> {
        match self {
            Self::Length(length) => length.value(span, zoom),
            Self::Angle(millidegrees) => Some(millidegrees.to_f32_lossy() / 1000.),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Gradient {
    shape: Shape,
    stops: Vec<([u8; 4], Option<StopPosition>)>,
    repeating: bool,
}

impl Gradient {
    pub fn parse(input: &str) -> Option<Self> {
        let (name, body) = input.strip_suffix(')')?.split_once('(')?;
        let family = name.strip_prefix("repeating-").unwrap_or(name);
        let repeating = family != name;
        let mut parts = comma_list(body)?.into_iter().peekable();
        let mut shape = Shape::initial(family)?;
        if let Some(explicit) = shape.with_prelude(parts.peek()?) {
            shape = explicit;
            parts.next();
        }
        let mut stops = Vec::new();
        let mut colors = 0;
        for part in parts {
            let tokens = words(part)?;
            let (color, positions) = tokens.split_first()?;
            let color = bruhs_models::css_color::parse(color).ok()?.to_rgba8();
            colors += 1;
            if positions.len() > 2 {
                return None;
            }
            if positions.is_empty() {
                stops.push((color, None));
            }
            for position in positions {
                let value = StopPosition::parse(position, shape.is_conic())?;
                stops.push((color, Some(value)));
            }
        }
        (colors >= 2).then_some(Self {
            shape,
            stops,
            repeating,
        })
    }

    fn resolved(&self, span: f32, zoom: f32) -> Vec<(f32, [u8; 4])> {
        let mut result = Vec::with_capacity(self.stops.len());
        let mut last = 0;
        for (i, (color, position)) in self.stops.iter().enumerate() {
            let pos = position
                .and_then(|p| p.value(span, zoom))
                .or_else(|| (i == 0).then_some(0.))
                .or_else(|| (i + 1 == self.stops.len()).then_some(span));
            result.push((pos.unwrap_or(0.), *color));
            if let Some(mut end) = pos {
                if i > last {
                    let start = result[last].0;
                    end = end.max(start);
                    let denom = (i - last).to_f32_lossy();
                    for (step, item) in result[last + 1..i].iter_mut().enumerate() {
                        item.0 = start + (end - start) * (step + 1).to_f32_lossy() / denom;
                    }
                }
                result[i].0 = end;
                last = i;
            }
        }
        result
    }

    // Chromium paints a zero-radius radial gradient as a solid. For a repeat,
    // percentage stops can still describe the relative coverage of its colors,
    // even though absolute distances have collapsed.
    fn collapsed_radial(&self) -> RgbaImage {
        let stops = self.resolved(1., 0.);
        let Some(&(last_pos, mut color)) = stops.last() else {
            return RgbaImage::from_pixel(1, 1, Rgba([0, 0, 0, 0]));
        };
        let period = last_pos - stops[0].0;
        if self.repeating && period > 0. {
            let mut mean = [0.; 4];
            for pair in stops.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let weight = (b.0 - a.0) / (2. * period);
                for (i, channel) in mean.iter_mut().enumerate() {
                    *channel += weight * (f32::from(a.1[i]) + f32::from(b.1[i]));
                }
            }
            color = mean.map(|v| v.round().to_u8_saturating());
        }
        let [r, g, b, a] = color;
        RgbaImage::from_pixel(1, 1, Rgba([b, g, r, a]))
    }

    pub fn raster(&self, w: f32, h: f32, zoom: f32, scale: f32) -> RgbaImage {
        let projection = self.shape.resolve(w, h, zoom);
        if matches!(projection, Projection::Collapsed) {
            return self.collapsed_radial();
        }
        let span = projection.span();
        let stops = self.resolved(span, zoom);
        let (first, last) = (stops[0], stops[stops.len() - 1]);
        let width = if matches!(projection, Projection::Linear { dx: 0., .. }) {
            1
        } else {
            (w * scale).ceil().clamp(1., 2048.).to_u32_saturating()
        };
        let height = if matches!(projection, Projection::Linear { dy: 0., .. }) {
            1
        } else {
            (h * scale).ceil().clamp(1., 2048.).to_u32_saturating()
        };
        // Cache the ramp, including premultiplied alpha. Resolve the containing
        // segment first so adjacent stops at the same position keep a sharp edge.
        let ramps: Vec<_> = stops
            .windows(2)
            .map(|pair| {
                (0u8..=255)
                    .map(|i| {
                        let t = f32::from(i) / 255.;
                        let (a, b) = (pair[0].1, pair[1].1);
                        let left = f32::from(a[3]) * (1. - t);
                        let right = f32::from(b[3]) * t;
                        let alpha = left + right;
                        let channel = |j: usize| {
                            ((left * f32::from(a[j]) + right * f32::from(b[j])) / alpha)
                                .round()
                                .to_u8_saturating()
                        };
                        Rgba([
                            channel(2),
                            channel(1),
                            channel(0),
                            alpha.round().to_u8_saturating(),
                        ])
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let bgra = |[r, g, b, a]: [u8; 4]| Rgba([b, g, r, a]);
        RgbaImage::from_fn(width, height, |x, y| {
            let px = (x.to_f32_lossy() + 0.5) * (w / width.to_f32_lossy());
            let py = (y.to_f32_lossy() + 0.5) * (h / height.to_f32_lossy());
            let mut at = projection.at(px, py);
            if self.repeating {
                if last.0 == first.0 {
                    return bgra(last.1);
                }
                at = (at - first.0).rem_euclid(last.0 - first.0) + first.0;
            }
            if at < first.0 {
                return bgra(first.1);
            }
            if at >= last.0 {
                return bgra(last.1);
            }
            let next = stops.partition_point(|(pos, _)| *pos <= at);
            let prev = next - 1;
            let fraction = (at - stops[prev].0) / (stops[next].0 - stops[prev].0);
            ramps[prev][(fraction * 255.).round().to_usize_saturating()]
        })
    }
}

#[cfg(test)]
mod tests;
