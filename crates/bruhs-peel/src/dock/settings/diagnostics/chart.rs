use super::*;
use bruhs_models::num::ToFloatLossy;
use peel::{canvas, Rgb, Scene};
use std::cell::OnceCell;

const SLOTS: usize = 42;
const HEIGHT: u16 = 74;

pub(super) struct Chart {
    metric: usize,
    range: usize,
    slots: [Option<f64>; SLOTS],
    scene: Scene,
    status: String,
    description: String,
    readings: OnceCell<TextSnapshot>,
}

impl Chart {
    pub(super) fn new(monitor: &Monitor, sample: &Resources) -> Self {
        let metric = monitor.metric;
        let range = monitor.range;
        let window = f64::from(RANGES[range].2) * 60.;
        let mut slots = [None::<f64>; SLOTS];
        for (time, values) in &monitor.history {
            let age = sample.at.saturating_duration_since(*time).as_secs_f64();
            let value = values[metric];
            if age < window && value.is_finite() {
                let offset = (age * SLOTS.to_f64_lossy() / window).to_usize_saturating();
                let i = (SLOTS - 1).saturating_sub(offset);
                slots[i] = Some(slots[i].unwrap_or(0.).max(value));
            }
        }
        let peak = slots.iter().flatten().copied().reduce(f64::max);
        let now = if metric == 1 || monitor.rates_ready {
            display(metric, sample.total[metric])
        } else {
            "Measuring…".to_owned()
        };
        let name = METRICS[metric].1;
        let mut status = format!("{name} {now}");
        let summary = if let Some(value) = peak {
            let peak = display(metric, value);
            status.push_str(&format!("    Peak {peak}"));
            let count = slots.iter().flatten().count();
            format!("Peak {peak}. {count} of {SLOTS} time slots have readings.")
        } else {
            "No readings yet.".to_owned()
        };
        let description = format!("{name} history, last {}. {summary}", RANGES[range].1);
        let scale = peak
            .unwrap_or(0.)
            .max(if metric == 0 { 100. } else { f64::EPSILON });
        let palette = appearance::prose().palette;
        let mut scene = Scene::new(Rgb::from_hex(palette.surface[0]));
        let baseline = Rgb::from_hex(palette.surface[3]);
        let bar = Rgb::from_hex(palette.accent[4]);
        let gap = 2. / 704.;
        let step = (1. + gap) / SLOTS.to_f32_lossy();
        for (index, value) in slots.iter().enumerate() {
            let (height, color) = match value {
                None => (1. / f32::from(HEIGHT), baseline),
                Some(n) => ((n / scale).to_f32_lossy().max(2. / f32::from(HEIGHT)), bar),
            };
            scene.fill(
                index.to_f32_lossy() * step,
                1. - height,
                step - gap,
                height,
                color,
            );
        }
        Self {
            metric,
            range,
            slots,
            scene,
            status,
            description,
            readings: OnceCell::new(),
        }
    }

    fn readings(&self) -> TextSnapshot {
        self.readings
            .get_or_init(|| {
                let mut text = TextBuffer::default();
                text.push(&self.description);
                text.push("\n\n");
                let seconds = f64::from(RANGES[self.range].2) * 60. / SLOTS.to_f64_lossy();
                for (offset, sample) in self.slots.iter().rev().enumerate() {
                    if let Some(value) = sample {
                        let end = offset.to_f64_lossy() * seconds;
                        text.push(&format!(
                            "{end:.0}–{:.0} s ago    Peak {} {}\n",
                            end + seconds,
                            METRICS[self.metric].1,
                            display(self.metric, *value)
                        ));
                    }
                }
                text.snapshot().start_at_top(true)
            })
            .clone()
    }

    pub(super) fn controls(&self, details: bool, table: &TextSnapshot) -> [View<Action>; 4] {
        let tick = |key, value: String| {
            label(key, value).control_style(ControlStyle {
                text: appearance::theme().secondary,
                ..Default::default()
            })
        };
        let (toggle, body) = if details {
            (
                "Show processes",
                document(
                    "diagnostic-readings",
                    "Peak readings by time",
                    self.readings(),
                ),
            )
        } else {
            (
                "Show readings",
                document("diagnostic-processes", "Processes", table.clone()),
            )
        };
        [
            label("diagnostic-current", self.status.as_str()).height(28),
            canvas(
                "diagnostic-history",
                self.description.as_str(),
                self.scene.clone(),
            )
            .height(HEIGHT),
            row([
                tick("diagnostic-past", format!("{} ago", RANGES[self.range].1)),
                button(
                    "diagnostic-detail",
                    toggle,
                    change(Change::Details(!details)),
                )
                .width(136),
                spacer(),
                tick("diagnostic-now", "Now".into()).width(30),
            ])
            .height(32)
            .gap(4)
            .center_items(),
            body.flex_basis(52),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history() -> (Monitor, Resources) {
        let start = Instant::now();
        let mut monitor = Monitor {
            rates_ready: true,
            ..Monitor::default()
        };
        for (elapsed, values) in [
            (0, [190., 8192., 300., 500.]),
            (1, [0., 0., 0., 0.]),
            (290, [70., 100., 24., 0.]),
            (296, [25., 1024., 50., 4096.]),
            (300, [15., 80., 32., 8.]),
        ] {
            monitor
                .history
                .push_back((start + Duration::from_secs(elapsed), values));
        }
        let (at, total) = *monitor.history.back().unwrap();
        (
            monitor,
            Resources {
                at,
                total,
                rates_ready: true,
                processes: vec![],
            },
        )
    }

    #[test]
    fn cpu_slots_exclude_the_window_edge_preserve_gaps_and_scale_per_core() {
        let (mut monitor, sample) = history();
        let chart = Chart::new(&monitor, &sample);
        assert_eq!(chart.slots[0], Some(0.));
        assert_eq!(chart.slots[1], None);
        assert_eq!(chart.slots[40], Some(70.));
        assert_eq!(chart.slots[41], Some(25.));
        assert!(chart.status.contains("15.0%") && chart.status.contains("Peak 70.0%"));
        assert!(chart.description.contains("3 of 42"));
        let bars = chart.scene.instances();
        assert_eq!(bars.len(), SLOTS);
        assert_eq!(bars[0][3], 2. / 74.);
        assert_eq!(bars[1][3], 1. / 74.);
        assert_ne!(bars[0][4..7], bars[1][4..7]);
        assert!((bars[40][3] - 0.7).abs() < 0.001);
        assert!(bars
            .windows(2)
            .all(|pair| pair[0][0] + pair[0][2] < pair[1][0]));
        assert!(chart.readings.get().is_none());
        let readings = chart.readings().text();
        assert!(readings.contains("0–7 s ago    Peak CPU 25.0%"));
        assert!(readings.contains("293–300 s ago    Peak CPU 0.0%"));
        monitor.range = 1;
        let longer = Chart::new(&monitor, &sample);
        assert!(longer.status.contains("Peak 190.0%"));
        assert_eq!(longer.scene.instances()[27][3], 1.);
        assert!((longer.scene.instances()[41][3] - 70. / 190.).abs() < 0.001);
    }

    #[test]
    fn non_cpu_metrics_use_their_own_peak_and_units() {
        let (mut monitor, sample) = history();
        for (metric, peak) in [(1, 1024.), (2, 50.), (3, 4096.)] {
            monitor.metric = metric;
            let chart = Chart::new(&monitor, &sample);
            assert_eq!(chart.scene.instances()[41][3], 1.);
            assert!(chart
                .status
                .ends_with(&format!("Peak {}", display(metric, peak))));
            let details = chart.readings().text();
            assert!(details.contains(&format!(
                "Peak {} {}",
                METRICS[metric].1,
                display(metric, peak)
            )));
        }
    }
}
