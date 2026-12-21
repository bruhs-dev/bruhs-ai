use bruhs_models::{
    agent::AgentProvider, logic::usage_dashboard::dollars, mobile::MobileUsageHistory,
    num::ToFloatLossy,
};
use bruhs_ui::tokens::{DURIAN_400_DARK, PANDAN_400_DARK};
use peel::{DrawItem, Drawing, Rgb, TextStyle, Theme};
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Colors {
    pub(crate) theme: Theme,
    pub(crate) muted: TextStyle,
    pub(crate) accent: Rgb,
}
impl Colors {
    pub(crate) fn tint(&self, provider: AgentProvider) -> Rgb {
        let pair = |dark, light| Rgb::from_hex(if self.theme.dark { dark } else { light });
        match provider {
            AgentProvider::Claude => self.accent,
            AgentProvider::Codex => pair(0x5b9adf, 0x225b96),
            AgentProvider::Cursor => self.muted.foreground.unwrap_or(self.accent),
            AgentProvider::Antigravity => pair(0xa87fcc, 0x724c92),
            AgentProvider::Grok => pair(PANDAN_400_DARK, 0x286924),
            AgentProvider::OpenCode => pair(DURIAN_400_DARK, 0x7f5707),
            AgentProvider::Acp => pair(0xe864a3, 0x993567),
        }
    }
}
pub(crate) fn exact(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(crate) fn value(point: &(u64, Option<f64>), cost: bool) -> Option<f64> {
    if cost {
        point.1.filter(|v| v.is_finite() && *v >= 0.)
    } else {
        Some(point.0.to_f64_lossy())
    }
}

pub(crate) fn point_text(data: &MobileUsageHistory, i: usize, cost: bool) -> String {
    let mut fields = vec![format!("{} (UTC)", data.labels[i])];
    for series in &data.series {
        let amount = match series.points.get(i) {
            None => "Unavailable".into(),
            Some(point) if cost => value(point, true).map_or_else(|| "Unpriced".into(), dollars),
            Some(point) => format!("{} tokens", exact(point.0)),
        };
        fields.push(format!("{} {amount}", series.provider.label()));
    }
    fields.join(", ")
}

type Point = (f64, f64);

fn rgba(Rgb(r, g, b): Rgb, alpha: u8) -> [u8; 4] {
    [r, g, b, alpha]
}

fn stroke(points: Vec<Point>, ink: Rgb, width: f64) -> DrawItem {
    DrawItem::Path {
        points,
        closed: false,
        stroke: Some((rgba(ink, 255), width)),
        fill: None,
    }
}

fn fill(points: Vec<Point>, ink: Rgb, alpha: u8) -> DrawItem {
    DrawItem::Path {
        points,
        closed: true,
        stroke: None,
        fill: Some(rgba(ink, alpha)),
    }
}

fn ribbon(path: &mut Vec<Point>, point: Point) {
    if let Some(&(x, y)) = path.last() {
        for i in 1..12 {
            let t = f64::from(i) / 12.;
            let u = 1. - t;
            path.push((
                x + (point.0 - x) * (1.5 * t * u + t * t * t),
                y + (point.1 - y) * t * t * (3. - 2. * t),
            ));
        }
    }
    path.push(point);
}

pub(crate) fn series_paths(
    s: &Colors,
    data: &MobileUsageHistory,
    cost: bool,
    max: f64,
    size: (u16, u16),
    selected: Option<usize>,
) -> Drawing {
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    let step = width / data.labels.len().max(1).to_f64_lossy();
    let mut items = Vec::new();
    let mut lines = Vec::new();
    let grid =
        crate::appearance::overlay(s.theme.window, s.muted.foreground.unwrap_or(s.accent), 22);
    for y in [4., (height + 4.) / 2., height - 0.5] {
        items.push(stroke(vec![(0., y), (width, y)], grid, 1.));
    }
    if let Some(i) = selected {
        let x = i.to_f64_lossy() * step;
        items.push(fill(
            vec![(x, 0.), (x + step, 0.), (x + step, height), (x, height)],
            s.accent,
            36,
        ));
    }
    if max > 0. {
        for entry in &data.series {
            let tint = s.tint(entry.provider);
            let mut path = Vec::new();
            for (i, v) in entry
                .points
                .iter()
                .take(data.labels.len())
                .map(|point| value(point, cost))
                .chain([None])
                .enumerate()
            {
                if let Some(n) = v {
                    ribbon(
                        &mut path,
                        (
                            (i.to_f64_lossy() + 0.5) * step,
                            height - (height - 4.) * n / max,
                        ),
                    );
                } else if let Some(&(x, y)) = path.last() {
                    if path.len() == 1 {
                        if y < height {
                            lines.push(stroke(vec![(x - 1.5, y), (x + 1.5, y)], tint, 3.));
                        }
                    } else {
                        let mut area = path.clone();
                        area.extend([(x, height), (path[0].0, height)]);
                        items.push(fill(area, tint, 28));
                        lines.push(stroke(std::mem::take(&mut path), tint, 1.5));
                    }
                    path.clear();
                }
            }
        }
    }
    items.extend(lines);
    Drawing {
        background: rgba(s.theme.window, 255),
        items: items.into(),
    }
}
