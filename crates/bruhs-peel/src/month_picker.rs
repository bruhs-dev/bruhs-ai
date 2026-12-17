use crate::{appearance, icons, Action};
use bruhs_models::calendar::picker::{month_grid, MONTHS, WEEKDAYS};
use peel::{button, label, row, spacer, ControlStyle, View};

pub(super) fn rows(
    (year, month): (i32, u32),
    selected: Option<(i32, u32, u32)>,
    step: impl Fn(i32) -> Action,
    pick: impl Fn(u32) -> Action,
) -> Vec<View<Action>> {
    const KEYS: [&str; 31] = [
        "day-1", "day-2", "day-3", "day-4", "day-5", "day-6", "day-7", "day-8", "day-9", "day-10",
        "day-11", "day-12", "day-13", "day-14", "day-15", "day-16", "day-17", "day-18", "day-19",
        "day-20", "day-21", "day-22", "day-23", "day-24", "day-25", "day-26", "day-27", "day-28",
        "day-29", "day-30", "day-31",
    ];
    let title = format!("{} {}", MONTHS[month as usize - 1], year);
    let navigation = |key, name: &str, icon, delta, width| {
        let button = button(key, name, step(delta));
        if cfg!(target_os = "macos") {
            button.icon(appearance::icon(icon, "").bytes).width(28)
        } else {
            button.width(width)
        }
    };
    let mut body = vec![
        row([
            navigation("previous-month", "Previous", icons::CHEVRON_LEFT, -1, 92)
                .enabled((year, month) > (1, 1)),
            label("month", title).control_style(ControlStyle {
                centered: true,
                text: appearance::theme().body,
                ..Default::default()
            }),
            navigation("next-month", "Next", icons::CHEVRON_RIGHT, 1, 72)
                .enabled((year, month) < (9999, 12)),
        ])
        .center_items()
        .height(32),
        row(WEEKDAYS.map(|day| {
            label(day, day).control_style(ControlStyle {
                centered: true,
                text: appearance::small_label(),
                ..Default::default()
            })
        }))
        .gap(2)
        .height(20),
    ];
    let days = month_grid(year, month, false);
    for week in days.chunks(7) {
        body.push(
            row(week.iter().map(|date| {
                let Some((_, _, day)) = *date else {
                    return spacer();
                };
                let cell = button(KEYS[day as usize - 1], day.to_string(), pick(day))
                    .control_style(ControlStyle {
                        accessibility_label: Some(format!(
                            "{year:04}-{month:02}-{day:02}{}",
                            if selected == *date { ", selected" } else { "" }
                        )),
                        ..Default::default()
                    });
                if selected == *date {
                    cell.background(appearance::theme().selection)
                        .corner_radius(4)
                } else {
                    cell
                }
            }))
            .gap(2),
        );
    }
    body
}
