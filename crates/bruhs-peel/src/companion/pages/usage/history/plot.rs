use super::*;
#[cfg(test)]
mod tests;

pub(super) fn exact(n: u64) -> String {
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

fn change(event: DrawEvent) -> Option<Action> {
    let edit = match event {
        DrawEvent::Press { x, pan: false, .. } if x.is_finite() => Edit::Point(x),
        DrawEvent::Key {
            key,
            primary: false,
            shift: false,
        } if matches!(key.as_str(), "left" | "right") => Edit::Step(key == "right"),
        _ => return None,
    };
    Some(Action::Page(Event::Usage(edit)))
}

fn value(point: &(u64, Option<f64>), cost: bool) -> Option<f64> {
    if cost {
        point.1.filter(|v| v.is_finite() && *v >= 0.)
    } else {
        Some(point.0.to_f64_lossy())
    }
}

fn point_text(data: &MobileUsageHistory, i: usize, cost: bool) -> String {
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

impl Report {
    pub(in crate::companion::pages::usage) fn select_interval(&mut self, edit: Edit) {
        let Some(Data::History(data)) = &self.data else {
            return;
        };
        let count = data.labels.len();
        if count == 0 {
            return;
        }
        let width = f64::from(self.plot_width.get().max(1));
        self.interval = match edit {
            Edit::Point(x) if x.is_finite() && (0. ..=width).contains(&x) => {
                let slot = (x / width * count.to_f64_lossy())
                    .floor()
                    .to_usize_saturating()
                    .min(count - 1);
                (self.interval != Some(slot)).then_some(slot)
            }
            Edit::Step(true) => Some(
                self.interval
                    .map_or(0, |i| i.saturating_add(1).min(count - 1)),
            ),
            Edit::Step(false) => Some(self.interval.map_or(count - 1, |i| i.saturating_sub(1))),
            _ => return,
        };
    }

    pub(super) fn chart(
        &self,
        views: &mut Vec<View<Action>>,
        s: &Style,
        data: &MobileUsageHistory,
    ) {
        let hourly = self.applied.query.days == 0;
        let cost = self.metric == Metric::Cost;
        let heading = match (hourly, cost) {
            (false, true) => "Daily estimated cost",
            (false, false) => "Daily processed tokens",
            (true, true) => "Hourly estimated cost",
            (true, false) => "Hourly processed tokens",
        };
        if !data.labels.is_empty() {
            views.push(s.section("interval", heading));
            let maximum = data
                .series
                .iter()
                .flat_map(|entry| entry.points.iter().take(data.labels.len()))
                .filter_map(|p| value(p, cost))
                .fold(0., f64::max);
            let labels = [maximum, maximum / 2., 0.].map(|n| {
                if cost {
                    dollars(n)
                } else {
                    format_tokens(n.to_u64_saturating())
                }
            });
            let mut font = display(12);
            while font > 11
                && labels
                    .iter()
                    .any(|label| small_action_width(label, font) > s.width / 3)
            {
                font -= 1;
            }
            let left = labels
                .iter()
                .map(|label| small_action_width(label, font))
                .max()
                .unwrap_or(0)
                .min(s.width / 3);
            let tick_height = display(16);
            let plot_width = s.width.saturating_sub(left + 8).max(1);
            self.plot_width.set(plot_width);
            let tick = |key, title: &str| {
                label(key, title)
                    .height(tick_height)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: font,
                            ..s.muted
                        },
                        ..Default::default()
                    })
            };
            let y = column([
                tick("chart-max", if maximum > 0. { &labels[0] } else { "" }),
                spacer(),
                tick("chart-half", if maximum > 0. { &labels[1] } else { "" }),
                spacer(),
                tick("chart-base", &labels[2]),
            ])
            .gap(0)
            .width(left);
            let selected = self.interval.filter(|i| *i < data.labels.len());
            let value = selected.map(|i| point_text(data, i, cost));
            let state = value.clone().unwrap_or_else(|| {
                format!("{} intervals. Adjust to inspect values.", data.labels.len())
            });
            let height = display(144);
            let plot = series_paths(s, data, cost, maximum, (plot_width, height), selected);
            let chart = drawing(
                "usage-chart",
                format!("{heading} by provider"),
                plot,
                change,
            )
            .adjustable_drawing(state);
            views.push(row([y, chart]).gap(8).height(height));
            let last = data.labels.len() - 1;
            let mut axis = vec![spacer().width(left + 8)];
            for (key, i) in [
                ("axis-start", 0),
                ("axis-middle", data.labels.len() / 2),
                ("axis-end", last),
            ] {
                if key == "axis-middle"
                    && (last < 2
                        || plot_width < small_action_width("Sep 30", font).saturating_mul(3) + 8)
                    || key == "axis-end" && last == 0
                {
                    continue;
                }
                if i != 0 {
                    axis.push(spacer());
                }
                let text = &data.labels[i];
                let title = if hourly {
                    text.split_whitespace().next_back().unwrap_or(text)
                } else {
                    text
                };
                axis.push(tick(key, title).width(small_action_width(title, font)));
            }
            views.push(row(axis).gap(0).height(tick_height));
            if let Some(text) = value {
                views.push(line("chart-detail", &text, s.muted, s.width));
            }
        }
        let keys = [
            ("series-0", "provider-0", "amount-0"),
            ("series-1", "provider-1", "amount-1"),
            ("series-2", "provider-2", "amount-2"),
            ("series-3", "provider-3", "amount-3"),
            ("series-4", "provider-4", "amount-4"),
            ("series-5", "provider-5", "amount-5"),
            ("series-6", "provider-6", "amount-6"),
        ];
        for ((icon, key, price), entry) in keys.into_iter().zip(&data.series) {
            let value = if cost {
                row_cost(&entry.total)
            } else {
                format_tokens(processed(&entry.total))
            };
            let mut parts = vec![s.swatch(s.tint(entry.provider))];
            if let Some(image) = rows::logo(entry.provider) {
                parts.push(
                    label(icon, "")
                        .width(17)
                        .height(17)
                        .control_style(ControlStyle {
                            text: s.muted,
                            image: Some(image),
                            ..Default::default()
                        }),
                );
            }
            let entry = s.entry(
                (key, price),
                entry.provider.label(),
                &value,
                s.width.saturating_sub(43),
            );
            let h = entry.natural_height().to_u16_saturating();
            parts.push(entry);
            views.push(row(parts).gap(8).height(h).center_items());
        }
    }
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
        // The reference uses a cubic with both control points at the midpoint x.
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

fn series_paths(
    s: &Style,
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
