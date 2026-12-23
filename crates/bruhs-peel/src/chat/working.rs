use super::{Action, EpochMs, Live, Thread};
use crate::{appearance, icons};
use bruhs_models::logic::transcript::fold_duration_label;
use peel::{column, label, row, spacer, Context, ControlStyle, Rgb, TextStyle, View};

const TICK: &str = "working-tick";

#[cfg(test)]
pub(crate) fn work<M: peel::App>(ui: &mut peel::Session<M>) -> Vec<peel::Request<M::Action>> {
    ui.take_requests()
        .into_iter()
        .filter(|request| request.key() != Some(TICK))
        .collect()
}
const ROW_HEIGHT: u16 = 24;
const LINE_RATIO: f64 = 1.5;
const TOP: u16 = 2;
const BOTTOM: u16 = 8;
const DOT: u16 = 6;
const DOT_LEAD: u16 = 3;
const DOT_GAP: u16 = if cfg!(target_os = "macos") { 7 } else { 9 };
const ICON: u16 = 14;
const ICON_LEAD: u16 = 3;
const ICON_GAP: u16 = if cfg!(target_os = "macos") { 9 } else { 11 };

pub(crate) fn working_label(elapsed_ms: i64) -> String {
    let ms = u64::try_from(elapsed_ms).unwrap_or(0);
    if ms < 60_000 {
        format!("Working for {}s", ms / 1000)
    } else {
        format!("Working for {}", fold_duration_label(ms))
    }
}

fn whole_points_above(line: f64) -> u16 {
    use bruhs_models::num::ToIntSaturating;
    ((f64::from(ROW_HEIGHT) - line) / 2.)
        .floor()
        .to_u16_saturating()
}

impl Live {
    pub(crate) fn stop_clock_when_idle(&self, cx: &mut Context<Action>) -> bool {
        let idle = !self.conversations.values().any(|c| c.running.is_some());
        if idle {
            cx.cancel(TICK);
        }
        idle
    }

    pub(crate) fn tick(&mut self, started: Option<i64>, cx: &mut Context<Action>) {
        self.clock = EpochMs::now();
        if self.stop_clock_when_idle(cx) {
            return;
        }
        let elapsed = started.map_or(0, |at| self.clock.as_millis().saturating_sub(at));
        let wait = 1000 - u64::try_from(elapsed.rem_euclid(1000)).unwrap_or(0);
        cx.after(
            TICK,
            std::time::Duration::from_millis(wait.max(1)),
            Action::WorkingTick,
        );
    }

    pub(crate) fn working_row(
        &self,
        thread: &Thread,
        compact: bool,
    ) -> Option<(View<Action>, u16)> {
        if !self.working(thread.key) {
            return None;
        }
        let (started, idle) = thread.reply.live_turn()?;
        let awaiting = self.waiting(thread.key);
        if compact && awaiting {
            return None;
        }
        let status = if self.needs_answer(thread.key) {
            "Waiting for your answer".to_owned()
        } else if awaiting {
            "Waiting for your approval".to_owned()
        } else {
            started.map_or_else(
                || "Working".to_owned(),
                |at| working_label(self.clock.as_millis().saturating_sub(at)),
            )
        };
        let prose = appearance::transcript();
        let line = if cfg!(target_os = "macos") {
            f64::from(prose.body.size) * LINE_RATIO
        } else {
            f64::from(ROW_HEIGHT)
        };
        let text = |key, caption: &str, ink: u32| {
            let label = label(key, caption)
                .exact_height(line)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(ink)),
                        ..prose.body
                    },
                    line_height: Some(line),
                    ..ControlStyle::default()
                });
            let above = whole_points_above(line);
            column([spacer().height(above), label]).gap(0)
        };
        let dot = if awaiting {
            appearance::fruit(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707)
        } else {
            appearance::fruit(0x5b9adf, 0x225b96)
        };
        let top = TOP + thread.reply.live_tail();
        let mut rows = vec![spacer().height(top)];
        if idle {
            let icon = Rgb::from_hex(prose.palette.text[4]);
            rows.push(
                row([
                    spacer().width(appearance::TRANSCRIPT_TEXT_X + ICON_LEAD),
                    label("working-thinking-icon", "")
                        .width(ICON)
                        .height(ICON)
                        .control_style(ControlStyle {
                            text: TextStyle {
                                foreground: Some(icon),
                                ..prose.body
                            },
                            svg: Some(appearance::tinted_icon(icons::BRAIN, icon)),
                            ..ControlStyle::default()
                        }),
                    spacer().width(ICON_GAP),
                    text("working-thinking", "Thinking", prose.palette.text[2]),
                ])
                .gap(0)
                .center_items()
                .height(ROW_HEIGHT),
            );
        }
        rows.push(
            row([
                spacer().width(appearance::TRANSCRIPT_TEXT_X + DOT_LEAD),
                spacer()
                    .width(DOT)
                    .height(DOT)
                    .background(dot)
                    .corner_radius(DOT / 2),
                spacer().width(DOT_GAP),
                text("working-status", &status, prose.palette.text[3]),
            ])
            .gap(0)
            .center_items()
            .height(ROW_HEIGHT),
        );
        rows.push(spacer().height(BOTTOM));
        let height = top + BOTTOM + ROW_HEIGHT * if idle { 2 } else { 1 };
        Some((column(rows).gap(0), height))
    }
}
