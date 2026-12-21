use super::*;
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::{calendar, clock_format};
use peel::{MarkDot, Rgb, RowMark, TextStyle};
use std::sync::OnceLock;

struct Entry {
    face: FaceView,
    mark: OnceLock<Arc<RowMark>>,
    status: BruhStatus,
    short: String,
    count: usize,
}

fn wake(at: bruhs_models::EpochMs, today: calendar::Date) -> (String, String) {
    let Some(date) =
        calendar::wall_clock_from_instant(at.as_millis(), calendar::local_offset_minutes_east)
    else {
        return (at.to_string(), at.to_string());
    };
    let time = date.format(clock_format::pattern());
    let full = format!("{}, {time}", date.format("%b %-d, %Y"));
    let short = if date.date() == today {
        time.to_string()
    } else {
        format!("{}, {time}", date.format("%b %-d"))
    };
    (full, short)
}

pub(super) fn portrait(face: FaceView, side: f32) -> Arc<RowMark> {
    let units = |x: f32| (x * 64.).round().to_u16_saturating();
    let mut dots: Vec<_> = bruhs_models::logic::dither::bruh_dots_styled(side, &face.style)
        .into_iter()
        .map(|d| MarkDot {
            x: units(d.x),
            y: units(d.y),
            radius: units(d.radius),
            stroke: 0,
            color: Rgb::from_hex(d.rgb_in(&face.style)),
        })
        .collect();
    if let Some(ring) = face.ring_rgb {
        let center = units(side / 2.);
        dots.push(MarkDot {
            x: center,
            y: center,
            radius: units(side * RING_RADIUS),
            stroke: units(RING_STROKE_PX),
            color: Rgb::from_hex(ring),
        });
    }
    Arc::new(
        RowMark::new(String::new(), TextStyle::default(), 0)
            .with_dots(side.to_u16_saturating(), dots.into()),
    )
}

fn caption(key: Key, text: &str, style: TextStyle) -> View<()> {
    label(key, text)
        .control_style(ControlStyle {
            text: style,
            centered: true,
            ..Default::default()
        })
        .height(18)
}

fn badge(count: usize, dark: bool) -> View<()> {
    let title = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let ink = if dark { 0x100e0c } else { 0xffffff };
    let fill = if dark { 0x7fb1ff } else { 0x1855b2 };
    caption(
        "crew-row-count",
        &title,
        TextStyle {
            size: 12,
            foreground: Some(Rgb::from_hex(ink)),
            ..appearance::small_label()
        },
    )
    .width(appearance::small_action_width(&title, 12) + 10)
    .background(Rgb::from_hex(fill))
    .corner_radius(9)
}

fn chip(entry: &Entry, t: peel::Theme) -> View<()> {
    let (fill, foreground) = match (entry.status, t.dark) {
        (BruhStatus::Working, true) => (Some(0x173027), Some(0x96e4b9)),
        (BruhStatus::Working, false) => (Some(0xe0f6e9), Some(0x125731)),
        (BruhStatus::NeedsYou, true) => (Some(0x452920), Some(0xffb699)),
        (BruhStatus::NeedsYou, false) => (Some(0xffe9dd), Some(0x8c3514)),
        (BruhStatus::Paused, _) => (None, None),
        _ => {
            return caption(
                "crew-row-status",
                &entry.short,
                TextStyle {
                    size: 11,
                    ..t.secondary
                },
            )
            .width(
                appearance::small_action_width(&entry.short, 11)
                    .saturating_add(6)
                    .min(114),
            )
        }
    };
    let mut style = TextStyle {
        size: 11,
        ..t.secondary
    };
    let mut parts = Vec::new();
    if let Some(color) = foreground.map(Rgb::from_hex) {
        style.foreground = Some(color);
        parts.push(
            peel::spacer()
                .width(6)
                .height(6)
                .background(color)
                .corner_radius(3),
        );
    }
    let width = appearance::small_action_width(&entry.short, 11)
        + 6
        + if parts.is_empty() { 12 } else { 22 };
    parts.push(caption("crew-row-status", &entry.short, style));
    row(parts)
        .width(width)
        .height(20)
        .center_items()
        .gap(4)
        .padding_xy(6, 0)
        .background(fill.map_or(t.surface, Rgb::from_hex))
        .corner_radius(10)
}

fn cell(i: &Item, t: peel::Theme, entry: Option<&Entry>) -> View<()> {
    let icon = match entry {
        Some(e) => ControlStyle {
            row_mark: Some(
                e.mark
                    .get_or_init(|| portrait(e.face, RAIL_FACE_PX))
                    .clone(),
            ),
            svg_size: Some(20),
            ..Default::default()
        },
        None => ControlStyle {
            text: t.secondary,
            svg: Some(appearance::icon(icons::USERS, "").bytes),
            ..Default::default()
        },
    };
    let mut parts = vec![
        label("crew-row-icon", "")
            .control_style(icon)
            .width(20)
            .height(20),
        label("crew-row-name", i.label.to_string())
            .control_style(ControlStyle {
                text: TextStyle {
                    font: appearance::medium(),
                    ..t.body
                },
                ..Default::default()
            })
            .flex_basis(28)
            .height(20),
    ];
    if let Some(e) = entry {
        parts.push(chip(e, t));
        if e.count > 0 {
            parts.push(badge(e.count, t.dark));
        }
    } else if let Some(line) = i.detail.as_deref() {
        parts.push(
            caption(
                "crew-row-status",
                line,
                TextStyle {
                    size: 11,
                    ..t.secondary
                },
            )
            .width(
                appearance::small_action_width(line, 11)
                    .saturating_add(6)
                    .min(118),
            ),
        );
    }
    row(parts).center_items().gap(5).padding_xy(6, 4)
}

impl Crew {
    pub(super) fn rail(&mut self) -> Rows {
        let first = self.first;
        let mut entries = Vec::new();
        let mut items = Vec::new();
        let today = calendar::now().date();
        for b in &self.snapshot.bruhs {
            let id = first + items.len() as u64;
            let wake = b
                .next_wake_ms
                .filter(|_| b.status == BruhStatus::Asleep)
                .map(|at| wake(at, today));
            let detail = status_line(b.status, wake.as_ref().map(|w| w.0.as_str()));
            let short = wake.map_or_else(|| b.status.label().into(), |w| w.1);
            entries.push(Entry {
                face: face_view(&b.look, b.status, 0, true),
                mark: OnceLock::new(),
                status: b.status,
                short,
                count: b.unread,
            });
            let mut item = Item::new(id, b.name.as_str()).detail(detail);
            if b.unread > 0 {
                item = item.trailing(format!("{} unread", b.unread));
            }
            items.push(item);
            self.targets.push(Target::Bruh(b.agent_id.clone()));
        }
        if rooms_ready(self.snapshot.protocol) {
            for room in room_rail_rows(&self.snapshot.rooms, &self.snapshot.bruhs) {
                items.push(Item::new(first + items.len() as u64, room.name).detail(room.line));
                self.targets.push(Target::Room(room.id));
            }
        }
        Rows::new(items)
            .expect("distinct Crew rows")
            .with_cells(32, move |i, t| {
                cell(
                    i,
                    t,
                    i.id.checked_sub(first)
                        .and_then(|n| usize::try_from(n).ok())
                        .and_then(|n| entries.get(n)),
                )
            })
            .with_full_width_cells()
            .with_selection(peel::SelectionStyle {
                fill: appearance::sidebar_selection(),
                radius: 8,
            })
    }
}
