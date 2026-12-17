//! Sample the desktop and its descendants while Diagnostics is visible.
use super::*;
use bruhs_desktop::resources::{Metric, Pid, Sampler, Snapshot, Usage};
use bruhs_models::num::{ToFloatLossy, ToIntSaturating};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Monitor {
    latest: Option<Snapshot>,
    history: VecDeque<(Instant, Usage)>,
    metric: Metric,
    range: Range,
    pub(super) poll: Option<Task<()>>,
}
#[derive(Clone, Copy, Default)]
enum Range {
    #[default]
    Five,
    Fifteen,
    Thirty,
    Hour,
}
impl Range {
    fn minutes(self) -> u32 {
        match self {
            Self::Five => 5,
            Self::Fifteen => 15,
            Self::Thirty => 30,
            Self::Hour => 60,
        }
    }
    fn key(self) -> &'static str {
        match self {
            Self::Five => "5",
            Self::Fifteen => "15",
            Self::Thirty => "30",
            Self::Hour => "60",
        }
    }
}
impl Workspace {
    pub(super) fn open_diagnostics(&mut self, cx: &mut Context<'_, Self>) {
        self.read_export_settings(cx);
        self.diagnostics.poll = Some(cx.spawn(async move |this, cx| {
            let mut sampler = Sampler::default();
            loop {
                if this
                    .read_with(cx, |this, _| {
                        this.settings_visible()
                            && this.settings_section == SettingsSection::Diagnostics
                    })
                    .ok()
                    != Some(true)
                {
                    break;
                }
                let first = !sampler.has_sample();
                let (reusable, snapshot) = cx
                    .background_spawn(async move {
                        let sample = sampler.sample(Pid::from_u32(std::process::id()));
                        (sampler, sample)
                    })
                    .await;
                sampler = reusable;
                if this
                    .update(cx, |this, cx| {
                        let monitor = &mut this.diagnostics;
                        while monitor.history.front().is_some_and(|(time, _)| {
                            snapshot.at.duration_since(*time) > Duration::from_secs(3600)
                        }) {
                            monitor.history.pop_front();
                        }
                        if snapshot.rates_ready {
                            monitor.history.push_back((snapshot.at, snapshot.total));
                        }
                        monitor.latest = Some(snapshot);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(if first {
                        Duration::from_secs(1)
                    } else {
                        Duration::from_secs(5)
                    })
                    .await;
            }
        }));
    }
    pub(super) fn choose_diagnostic(&mut self, id: &str, value: &str, cx: &mut Context<'_, Self>) {
        if id == "diagnostic-range" {
            self.diagnostics.range = match value {
                "5" => Range::Five,
                "15" => Range::Fifteen,
                "30" => Range::Thirty,
                "60" => Range::Hour,
                _ => return,
            };
        } else {
            self.diagnostics.metric = match value {
                "cpu" => Metric::Cpu,
                "memory" => Metric::Memory,
                "read" => Metric::Read,
                "write" => Metric::Write,
                _ => return,
            };
        }
        cx.notify();
    }

    /// Resource usage over a chosen window, the live process tree, then
    /// OpenTelemetry export.
    pub(super) fn render_diagnostics(&self, cx: &Context<'_, Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(self.settings_card("Resource usage", "", self.resource_rows(cx)))
            .child(self.settings_card(
                "OpenTelemetry export",
                "Enter an OTLP/HTTP receiver URL for each signal you want to send. Clear it to stop.",
                self.render_export_rows(cx),
            ))
            .into_any_element()
    }

    fn resource_rows(&self, cx: &Context<'_, Self>) -> Vec<AnyElement> {
        let monitor = &self.diagnostics;
        let pick = |dropdown: AnyElement| div().flex_1().min_w_0().child(dropdown);
        let controls = div()
            .w(px(SETTINGS_ROW_CONTROL_WIDTH_PX))
            .max_w_full()
            .min_w_0()
            .flex()
            .gap_2()
            .child(pick(self.choice_control(
                "diagnostic-metric",
                "Resource",
                monitor.metric.key(),
                &[
                    ("cpu", "CPU"),
                    ("memory", "Memory"),
                    ("read", "Read"),
                    ("write", "Write"),
                ],
                cx,
            )))
            .child(pick(self.choice_control(
                "diagnostic-range",
                "Time range",
                monitor.range.key(),
                &[
                    ("5", "5 min"),
                    ("15", "15 min"),
                    ("30", "30 min"),
                    ("60", "1 hour"),
                ],
                cx,
            )));
        let mut rows = vec![self.settings_row(
            "settings-diagnostic-resources",
            "Bruhs and child processes",
            "",
            controls.into_any_element(),
        )];
        let Some(s) = &monitor.latest else {
            rows.push(muted_block("Measuring…").into_any_element());
            return rows;
        };
        rows.push(self.resource_chart(s).into_any_element());
        rows.push(process_table(s).into_any_element());
        rows
    }

    /// The chosen metric's reading and peak over a bar per time slot; empty
    /// slots stay as a faint baseline so the window reads as a timeline.
    fn resource_chart(&self, s: &Snapshot) -> Div {
        let monitor = &self.diagnostics;
        let metric = monitor.metric;
        let window = f64::from(monitor.range.minutes()) * 60.;
        let mut buckets = [None::<f64>; 42];
        for (time, u) in &monitor.history {
            let age = s.at.saturating_duration_since(*time).as_secs_f64();
            if age < window {
                let i = buckets.len()
                    - 1
                    - (age * buckets.len().to_f64_lossy() / window).to_usize_saturating();
                let n = metric.number(*u);
                buckets[i] = Some(buckets[i].unwrap_or(0.).max(n));
            }
        }
        let peak = buckets.iter().flatten().copied().fold(0., f64::max);
        let ready = matches!(metric, Metric::Memory) || s.rates_ready;
        let now = if ready {
            format!("{} {}", metric.label(), metric.display(s.total))
        } else {
            "Measuring…".into()
        };
        let peak_label = buckets
            .iter()
            .any(Option::is_some)
            .then(|| format!("Peak {}", metric.value(peak)));
        // One core is 100%. A low first reading should not fill the chart.
        let scale = if matches!(metric, Metric::Cpu) {
            peak.max(100.)
        } else {
            peak.max(f64::EPSILON)
        };
        let graph = div()
            .h(px(CHART_HEIGHT_PX))
            .w_full()
            .flex()
            .items_end()
            .gap(px(2.))
            .children(buckets.iter().enumerate().map(|(index, value)| {
                let slot = div().flex_1().h_full().flex().items_end();
                let Some(n) = *value else {
                    return slot
                        .child(div().w_full().h(px(1.)).bg(theme::longan_700()))
                        .into_any_element();
                };
                let seconds = window / buckets.len().to_f64_lossy();
                let end = (buckets.len() - index - 1).to_f64_lossy() * seconds;
                let tip = format!(
                    "Peak {} {} · {:.0}–{:.0} s ago",
                    metric.label(),
                    metric.value(n),
                    end,
                    end + seconds
                );
                slot.id(("resource-sample", index))
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .hover(|el| el.bg(theme::fill_hover()))
                    .child(
                        div()
                            .w_full()
                            .h(px(((n / scale).to_f32_lossy() * CHART_HEIGHT_PX).max(2.)))
                            .bg(theme::blueberry_400()),
                    )
                    .into_any_element()
            }));
        let range = match monitor.range {
            Range::Hour => "1 hour ago".to_owned(),
            other => format!("{} min ago", other.minutes()),
        };
        div()
            .px(px(SETTINGS_ROW_X_PADDING_PX))
            .py_3()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(theme::APP_UI_TEXT_SIZE_PX))
            .line_height(px(20.))
            .child(
                div()
                    .debug_selector(|| "settings-diagnostic-reading".into())
                    .flex()
                    .justify_between()
                    .gap_2()
                    .child(div().text_color(theme::rambutan_100()).child(now))
                    .children(
                        peak_label.map(|peak| div().text_color(theme::rambutan_400()).child(peak)),
                    ),
            )
            .child(graph)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_color(theme::rambutan_400())
                    .child(range)
                    .child("Now"),
            )
    }
}

const CHART_HEIGHT_PX: f32 = 74.;
const PID_COLUMN_PX: f32 = 72.;
const CPU_COLUMN_PX: f32 = 64.;
const MEMORY_COLUMN_PX: f32 = 88.;

fn muted_block(text: &'static str) -> Div {
    div()
        .px(px(SETTINGS_ROW_X_PADDING_PX))
        .py_3()
        .text_size(px(theme::APP_UI_TEXT_SIZE_PX))
        .text_color(theme::rambutan_400())
        .child(text)
}

/// The sampled tree as columns: children indented under their parent.
fn process_table(s: &Snapshot) -> Div {
    let line = |name: AnyElement, pid: String, cpu: String, memory: String| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().flex_1().min_w_0().child(name))
            .child(div().w(px(PID_COLUMN_PX)).flex().justify_end().child(pid))
            .child(div().w(px(CPU_COLUMN_PX)).flex().justify_end().child(cpu))
            .child(
                div()
                    .w(px(MEMORY_COLUMN_PX))
                    .flex()
                    .justify_end()
                    .child(memory),
            )
    };
    let heading = line(
        div()
            .child(if s.rows.len() > 1 {
                format!("Processes ({})", s.rows.len())
            } else {
                "Process".to_owned()
            })
            .into_any_element(),
        "PID".into(),
        "CPU".into(),
        "Memory".into(),
    )
    .text_color(theme::rambutan_400());
    div()
        .debug_selector(|| "settings-diagnostic-process-table".into())
        .px(px(SETTINGS_ROW_X_PADDING_PX))
        .py_3()
        .flex()
        .flex_col()
        .gap_1()
        .text_size(px(theme::APP_UI_TEXT_SIZE_PX))
        .line_height(px(20.))
        .child(heading)
        .when(s.rows.len() > 1, |el| {
            el.child(
                line(
                    div().child("Total").into_any_element(),
                    String::new(),
                    if s.rates_ready {
                        Metric::Cpu.display(s.total)
                    } else {
                        "…".into()
                    },
                    Metric::Memory.display(s.total),
                )
                .font_weight(FontWeight::MEDIUM),
            )
        })
        .children(s.rows.iter().map(|p| {
            let cpu = if s.rates_ready {
                Metric::Cpu.display(p.usage)
            } else {
                "…".into()
            };
            line(
                div()
                    .id(("diagnostic-process", p.pid.as_u32() as usize))
                    .truncate()
                    .pl(px((p.depth.min(5) * 12).to_f32_lossy()))
                    .tooltip({
                        let name = p.name.clone();
                        move |window, cx| Tooltip::new(name.clone()).build(window, cx)
                    })
                    .child(p.name.clone())
                    .into_any_element(),
                p.pid.to_string(),
                cpu,
                Metric::Memory.display(p.usage),
            )
            .text_color(theme::rambutan_100())
        }))
}
