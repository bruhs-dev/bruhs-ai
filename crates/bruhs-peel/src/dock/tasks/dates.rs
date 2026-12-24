use super::*;
use bruhs_ui::calendar::{self as cal, Date};
use peel::{Rgb, Theme};
use std::time::Duration;

fn display(value: &str, today: Date) -> Option<(String, Rgb)> {
    let due = Date::parse(value, "%Y-%m-%d").ok()?;
    let palette = appearance::prose().palette;
    if due == today {
        return Some(("today".into(), Rgb::from_hex(palette.accent[3])));
    }
    let future = Rgb::from_hex(palette.text[4]);
    if today.succ() == Some(due) {
        return Some(("tomorrow".into(), future));
    }
    let color = if due < today {
        appearance::danger_menu()
    } else {
        future
    };
    Some((due.format("%b %-d").to_string(), color))
}

pub(super) fn label(item: &Item, theme: Theme, day: Date, trailing: bool) -> Option<View<()>> {
    let value = item.detail.as_deref()?;
    let (text, style) = if cfg!(target_os = "macos") {
        let (text, color) = display(value, day)?;
        (
            text,
            peel::TextStyle {
                font: appearance::prose().code,
                size: 12,
                foreground: Some(color),
                ..theme.secondary
            },
        )
    } else {
        (value.to_owned(), theme.secondary)
    };
    Some(peel::label("due", text).control_style(ControlStyle {
        text: style,
        line_height: cfg!(target_os = "macos").then_some(18.),
        trailing,
        ..Default::default()
    }))
}

impl Board {
    pub(super) fn today(&self) -> Date {
        self.day.unwrap_or_else(|| cal::now().date())
    }
}

fn until_tomorrow(now: i64, day: Date, offset: impl Fn(i64) -> i32 + Copy) -> Option<Duration> {
    let midnight = cal::instant_from_wall_clock(cal::at_hour(day.succ()?, 0), offset);
    let delay = u64::try_from(midnight.checked_sub(now)?).ok()?;
    (delay > 0).then(|| Duration::from_millis(delay))
}

impl Sidebar {
    pub(super) fn update_task_day(&mut self, now: i64) {
        let day = cal::wall_clock_from_instant(now, cal::local_offset_minutes_east)
            .unwrap_or_else(cal::now)
            .date();
        let board = &mut self.dock.board;
        let palette = appearance::prose().palette;
        if board.day != Some(day) || board.row_palette != Some(palette) {
            board.day = Some(day);
            board.refresh();
        }
    }

    pub(in crate::dock) fn arm_task_dates(&mut self, cx: &mut Context<Action>) {
        if !cfg!(target_os = "macos") {
            return;
        }
        let now = self.dock.agenda.planning_now().as_millis();
        self.update_task_day(now);
        let board = &self.dock.board;
        if board.counts.dated {
            if let Some(delay) = until_tomorrow(now, board.today(), cal::local_offset_minutes_east)
            {
                cx.after("task-midnight", delay, edit(Edit::Midnight));
                return;
            }
        }
        cx.cancel("task-midnight");
    }
}

#[cfg(test)]
mod tests;
