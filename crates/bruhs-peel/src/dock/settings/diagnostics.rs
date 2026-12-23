mod chart;
mod receivers;
use super::*;
use bruhs_models::{backup::format_bytes, num::ToIntSaturating};
use peel::{document, TextBuffer, TextSnapshot};
pub use receivers::ReceiverHost;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const SAMPLE: Key = "settings-resources";
const METRICS: [(Key, &str); 4] = [
    ("diagnostic-cpu", "CPU"),
    ("diagnostic-memory", "Memory"),
    ("diagnostic-read", "Read"),
    ("diagnostic-write", "Write"),
];
const RANGES: [(Key, &str, u32); 4] = [
    ("diagnostic-5", "5 min", 5),
    ("diagnostic-15", "15 min", 15),
    ("diagnostic-30", "30 min", 30),
    ("diagnostic-60", "1 hour", 60),
];

/// One entry in the desktop process tree. Values are CPU percent, resident
/// bytes, bytes read per second, and bytes written per second.
pub struct Process {
    pub pid: u32,
    pub depth: usize,
    pub name: String,
    pub values: [f64; 4],
}

/// A single resource reading for Bruhs and its child processes.
pub struct Resources {
    pub at: Instant,
    pub rates_ready: bool,
    pub total: [f64; 4],
    pub processes: Vec<Process>,
}
pub(crate) type Read = Arc<Mutex<Box<dyn FnMut() -> Resources + Send>>>;

impl crate::chat::DesktopServices {
    /// Read the local process tree on a worker while Diagnostics is visible.
    #[must_use]
    pub fn with_diagnostics(mut self, read: impl FnMut() -> Resources + Send + 'static) -> Self {
        self.diagnostics = Some(Arc::new(Mutex::new(Box::new(read))));
        self
    }
}

#[derive(Clone)]
pub(crate) enum Change {
    Poll,
    Receiver(receivers::Event),
    Measured(Option<Arc<Resources>>),
    Metric(usize),
    Range(usize),
    Details(bool),
}

fn change(event: Change) -> Action {
    edit(Edit::Diagnostics(event))
}

#[derive(Default)]
pub(crate) struct Monitor {
    pub(crate) read: Option<Read>,
    running: bool,
    receivers: Option<Box<receivers::Editor>>,
    rates_ready: bool,
    metric: usize,
    range: usize,
    latest: Option<Arc<Resources>>,
    history: VecDeque<(Instant, [f64; 4])>,
    table: Option<TextSnapshot>,
    chart: std::cell::OnceCell<Box<chart::Chart>>,
    details: bool,
}

fn display(metric: usize, value: f64) -> String {
    match metric {
        0 => format!("{value:.1}%"),
        1 => format_bytes(value.to_u64_saturating()),
        _ => format!("{}/s", format_bytes(value.to_u64_saturating())),
    }
}

impl Monitor {
    fn stop(&mut self) {
        self.running = false;
        self.latest = None;
        self.table = None;
        self.chart.take();
        self.details = false;
    }

    pub(super) fn start(&mut self, cx: &mut Context<Action>) {
        self.receiver(receivers::Event::Load, true, cx);
        if !self.running && self.read.is_some() {
            self.running = true;
            self.update(Change::Poll, cx);
        }
    }

    pub(super) fn update(&mut self, event: Change, cx: &mut Context<Action>) {
        if !self.running {
            return;
        }
        match event {
            Change::Poll => {
                let Some(read) = self.read.clone() else {
                    return;
                };
                cx.latest(SAMPLE, move || {
                    change(Change::Measured(
                        read.lock().ok().map(|mut f| Arc::new(f())),
                    ))
                });
            }
            Change::Measured(None) => self.stop(),
            Change::Measured(Some(sample)) => {
                let first = self.latest.is_none();
                let ready = sample.rates_ready && !first;
                self.rates_ready = ready;
                self.history.retain(|(at, _)| {
                    sample.at.saturating_duration_since(*at) < Duration::from_secs(3600)
                });
                if ready {
                    self.history.push_back((sample.at, sample.total));
                }
                let mut text = TextBuffer::default();
                for row in &sample.processes {
                    text.push(&format!(
                        "{}{}   PID {}\n",
                        "  ".repeat(row.depth.min(16)),
                        row.name,
                        row.pid
                    ));
                    for (i, (_, label)) in METRICS.iter().enumerate() {
                        if ready || i == 1 {
                            text.push(&format!("{label} {}   ", display(i, row.values[i])));
                        }
                    }
                    text.push("\n\n");
                }
                self.table = Some(text.snapshot().start_at_top(true));
                self.latest = Some(sample);
                self.chart.take();
                cx.after(
                    SAMPLE,
                    Duration::from_secs(if first { 1 } else { 5 }),
                    change(Change::Poll),
                );
            }
            Change::Metric(i) if i < METRICS.len() && i != self.metric => {
                self.metric = i;
                self.chart.take();
            }
            Change::Range(i) if i < RANGES.len() && i != self.range => {
                self.range = i;
                self.chart.take();
            }
            Change::Details(details) => self.details = details,
            _ => {}
        }
    }

    pub(crate) fn attach(&mut self, host: Option<Arc<dyn ReceiverHost>>) {
        self.receivers = host.map(|host| Box::new(receivers::Editor::new(host)));
    }

    pub(super) fn has_receivers(&self) -> bool {
        self.receivers.is_some()
    }

    pub(super) fn receiver(
        &mut self,
        event: receivers::Event,
        visible: bool,
        cx: &mut Context<Action>,
    ) {
        if let Some(editor) = &mut self.receivers {
            editor.update(event, visible, cx);
        }
    }

    pub(super) fn view(&self) -> View<Action> {
        let resources = self.resources();
        if let Some(editor) = &self.receivers {
            let height = if self.read.is_some() { 424 } else { 44 };
            column([resources.height(height), editor.view()]).gap(18)
        } else {
            resources
        }
    }

    fn resources(&self) -> View<Action> {
        if self.read.is_none() {
            return label(
                "diagnostic-offline",
                "Resource usage is available in live desktop sessions.",
            );
        }
        let theme = appearance::theme();
        let option = |key, name: &str, event, selected: bool, group| {
            button(
                key,
                if selected {
                    format!("✓ {name}")
                } else {
                    name.to_owned()
                },
                change(event),
            )
            .focus_group(group)
            .background(if selected {
                theme.selection
            } else {
                theme.surface
            })
            .corner_radius(8)
        };
        let mut controls = vec![
            label("diagnostic-title", "Bruhs and child processes").height(28),
            row(METRICS.into_iter().enumerate().map(|(i, (key, name))| {
                option(
                    key,
                    name,
                    Change::Metric(i),
                    self.metric == i,
                    "diagnostic-metrics",
                )
            }))
            .height(34),
            row(RANGES.into_iter().enumerate().map(|(i, (key, name, _))| {
                option(
                    key,
                    name,
                    Change::Range(i),
                    self.range == i,
                    "diagnostic-ranges",
                )
            }))
            .height(34),
        ];
        if !self.running {
            controls.push(label("diagnostic-error", "Resource usage unavailable"));
        } else if let (Some(sample), Some(table)) = (&self.latest, &self.table) {
            let chart = self
                .chart
                .get_or_init(|| Box::new(chart::Chart::new(self, sample)));
            controls.extend(chart.controls(self.details, table));
        } else {
            controls.push(label("diagnostic-loading", "Measuring…"));
        }
        column(controls).gap(8)
    }
}

impl Dock {
    pub(in crate::dock) fn stop_diagnostics_if_hidden(&mut self, cx: &mut Context<Action>) {
        if !matches!(self.overlay, Overlay::Settings(_)) || !self.settings.diagnostics {
            if let Some(editor) = &mut self.diagnostics.receivers {
                editor.dismiss();
            }
            if self.diagnostics.running {
                cx.cancel(SAMPLE);
                self.diagnostics.stop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peel::{Input, Session};

    #[test]
    fn settings_diagnostics_sampling_rates_peak_range_and_cancel() {
        let mut model = Sidebar::fixture();
        let mut step = 0u32;
        let start = Instant::now();
        model.dock.diagnostics.read = Some(Arc::new(Mutex::new(Box::new(move || {
            step += 1;
            let values = [if step == 2 { 84. } else { 12. }, 1024., 64., 32.];
            Resources {
                at: start + Duration::from_secs(u64::from(step) * 360),
                rates_ready: step > 1,
                total: values,
                processes: vec![Process {
                    pid: 22,
                    depth: 0,
                    name: "Bruhs".into(),
                    values,
                }],
            }
        }))));
        let mut ui = Session::new(model, 1100., 800.);
        assert!(ui
            .take_requests()
            .iter()
            .all(|request| request.delay().is_some()));
        assert!(ui.input("settings", Input::Activate));
        assert!(ui.input("settings-diagnostics", Input::Activate));
        let now = |ui: &Session<Sidebar>| {
            ui.node("diagnostic-current")
                .unwrap()
                .control
                .name()
                .to_owned()
        };
        let finish = |ui: &mut Session<Sidebar>, delay: Option<u64>| {
            let mut work = ui.take_requests();
            assert_eq!(work.len(), 1);
            let job = work.pop().unwrap();
            assert_eq!(job.delay(), delay.map(Duration::from_secs));
            assert!(ui.complete(job.run().unwrap()));
        };
        let scene = |ui: &Session<Sidebar>| {
            let chart = ui
                .node("diagnostic-history")
                .expect("missing history chart");
            let peel::Control::Canvas { scene, .. } = &chart.control else {
                panic!("history must be a retained scene");
            };
            scene.clone()
        };
        finish(&mut ui, None);
        assert!(now(&ui).contains("Measuring"));
        let initial = scene(&ui);
        assert_eq!(initial.instances().len(), 42);
        assert!(ui
            .node("diagnostic-history")
            .unwrap()
            .control
            .name()
            .contains("No readings"));
        assert!(ui.input("diagnostic-cpu", Input::Activate));
        ui.resize(650., 480.);
        assert!(initial.same_snapshot(&scene(&ui)));
        assert!(ui.node("diagnostic-processes").unwrap().bounds.height >= 36.);
        assert!(ui.input("diagnostic-memory", Input::Activate));
        assert!(now(&ui).contains("Memory"));
        assert!(ui.input("diagnostic-cpu", Input::Activate));
        finish(&mut ui, Some(1));
        finish(&mut ui, None);
        assert!(now(&ui).contains("84.0%"));
        assert!(!initial.same_snapshot(&scene(&ui)));
        finish(&mut ui, Some(5));
        finish(&mut ui, None);
        assert!(now(&ui).contains("Peak 12.0%"));
        let short = scene(&ui);
        assert!(ui.input("diagnostic-15", Input::Activate));
        assert!(now(&ui).contains("Peak 84.0%"));
        let long = scene(&ui);
        assert!(!short.same_snapshot(&long));
        assert!(ui
            .node("diagnostic-history")
            .unwrap()
            .control
            .name()
            .contains("15 min"));
        assert!(ui.input("diagnostic-detail", Input::Activate));
        assert!(ui.node("diagnostic-processes").is_none());
        let peel::Control::Document { text, .. } = &ui.node("diagnostic-readings").unwrap().control
        else {
            panic!("expected accessible time slots");
        };
        let text = text.text();
        assert!(text.contains("84.0%") && text.contains("12.0%"));
        assert!(long.same_snapshot(&scene(&ui)));
        assert!(ui.input("diagnostic-detail", Input::Activate));
        assert!(ui.node("diagnostic-processes").is_some());
        assert!(long.same_snapshot(&scene(&ui)));
        let timer = ui.take_requests().pop().unwrap();
        assert!(ui.input("settings-appearance", Input::Activate));
        assert!(timer.run().is_none());
        assert!(ui.input("settings-diagnostics", Input::Activate));
        let late = ui.take_requests().pop().unwrap().run().unwrap();
        assert!(ui.dismiss_dialog());
        assert!(!ui.complete(late));
        assert!(ui.take_requests().is_empty());
    }
}
