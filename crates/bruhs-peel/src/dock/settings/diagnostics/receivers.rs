use super::*;
use bruhs_models::telemetry::{Endpoint, ExportSettings, SetEndpoint, Signal};

/// The local owner service controls the destination for each diagnostic signal.
pub trait ReceiverHost: Send + Sync {
    /// Read the current settings or apply an explicit change to one signal.
    fn settings(&self, change: Option<&SetEndpoint>) -> Result<ExportSettings, &'static str>;
    /// Check a receiver only after the user requests it.
    fn check(&self, change: &SetEndpoint) -> Result<(), &'static str>;
}

impl crate::chat::DesktopServices {
    /// Expose local diagnostic receiver settings in the desktop application.
    #[must_use]
    pub fn with_receivers(mut self, host: impl ReceiverHost + 'static) -> Self {
        self.owner.receivers = Some(Arc::new(host));
        self
    }
}

const LOAD: Key = "diagnostic-receivers";
const URLS: [Key; 3] = [
    "settings-export-traces",
    "settings-export-metrics",
    "settings-export-logs",
];
const NAMES: [Key; 3] = [
    "export-traces-name",
    "export-metrics-name",
    "export-logs-name",
];
const CHECKS: [Key; 3] = [
    "diagnostic-export-0-Check",
    "diagnostic-export-1-Check",
    "diagnostic-export-2-Check",
];
const STATUS: [Key; 3] = [
    "export-traces-status",
    "export-metrics-status",
    "export-logs-status",
];

fn valid(text: &str) -> bool {
    url::Url::parse(text).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.fragment().is_none()
    })
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Job {
    Save,
    Check,
}

#[derive(Clone)]
pub(crate) enum Event {
    Load,
    Loaded(Result<Arc<ExportSettings>, &'static str>),
    Text(Signal, String),
    Request(Signal, Job),
    Finished(Signal, u64, Result<Option<Endpoint>, &'static str>),
}
fn event(e: Event) -> Action {
    change(Change::Receiver(e))
}

#[derive(Default)]
struct Field {
    saved: Endpoint,
    text: String,
    working: Option<(Job, u64, String)>,
    pending: Option<Job>,
    message: Option<&'static str>,
}

pub(super) struct Editor {
    host: Arc<dyn ReceiverHost>,
    fields: [Field; 3],
    loaded: bool,
    loading: bool,
    failed: Option<&'static str>,
    sequence: u64,
}

impl Editor {
    pub(super) fn new(host: Arc<dyn ReceiverHost>) -> Self {
        Self {
            host,
            fields: Default::default(),
            loaded: false,
            loading: false,
            failed: None,
            sequence: 0,
        }
    }

    pub(super) fn dismiss(&mut self) {
        for field in &mut self.fields {
            if field.pending == Some(Job::Check) {
                field.pending = None;
            }
        }
    }

    pub(super) fn update(&mut self, e: Event, visible: bool, cx: &mut Context<Action>) {
        match e {
            Event::Load
                if visible && !self.loading && self.fields.iter().all(|v| v.working.is_none()) =>
            {
                self.loading = true;
                self.failed = None;
                let host = self.host.clone();
                cx.latest(LOAD, move || {
                    event(Event::Loaded(host.settings(None).map(Arc::new)))
                });
            }
            Event::Loaded(result) if self.loading => {
                self.loading = false;
                match result {
                    Ok(settings) => {
                        for (field, saved) in self.fields.iter_mut().zip(&settings.signals) {
                            if field.text == field.saved.url || saved.environment.is_some() {
                                field.text.clone_from(&saved.url);
                                field.message = None;
                            }
                            field.saved.clone_from(saved);
                        }
                        self.loaded = true;
                    }
                    Err(message) => {
                        self.failed = Some(message);
                        if visible {
                            cx.announce(message);
                        }
                    }
                }
            }
            Event::Text(signal, text)
                if visible && self.loaded && !self.loading && self.failed.is_none() =>
            {
                let f = &mut self.fields[signal.index()];
                if f.saved.environment.is_none() && f.text != text {
                    f.text = text;
                    f.message = None;
                    f.pending = None;
                }
            }
            Event::Request(signal, job) if visible => self.request(signal, job, cx),
            Event::Finished(signal, seq, result) => {
                let field = &mut self.fields[signal.index()];
                let Some((_, id, submitted)) = &field.working else {
                    return;
                };
                if seq != *id {
                    return;
                }
                let unchanged = field.text.trim() == submitted;
                field.working = None;
                let next = field.pending.take();
                let ok = result.is_ok();
                let message = match result {
                    Ok(Some(saved)) => {
                        if unchanged || saved.environment.is_some() {
                            field.text.clone_from(&saved.url);
                        }
                        field.saved = saved;
                        if field.saved.url.is_empty() {
                            "Off"
                        } else {
                            "Saved"
                        }
                    }
                    Ok(None) => "Receiver answered",
                    Err(message) => message,
                };
                if unchanged {
                    field.message = Some(message);
                    if visible {
                        cx.announce(&format!("{}. {message}", signal.label()));
                    }
                }
                if let Some(job) = next {
                    if (job == Job::Save || visible) && (ok || !unchanged) {
                        self.request(signal, job, cx);
                    }
                }
            }
            _ => {}
        }
    }

    fn request(&mut self, signal: Signal, mut job: Job, cx: &mut Context<Action>) {
        if self.loading || !self.loaded || self.failed.is_some() {
            return;
        }
        let i = signal.index();
        let f = &mut self.fields[i];
        let url = f.text.trim().to_owned();
        if (job == Job::Save && f.saved.environment.is_some())
            || (job == Job::Check && url.is_empty())
        {
            return;
        }
        if !url.is_empty() && !valid(&url) {
            let message = "Use an http:// or https:// URL.";
            f.message = Some(message);
            cx.announce(message);
            return;
        }
        if f.working.is_some() {
            if job == Job::Check || f.pending.is_none() {
                f.pending = Some(job);
            }
            return;
        }
        if job == Job::Save && url == f.saved.url {
            return;
        }
        if job == Job::Check && f.saved.environment.is_none() && url != f.saved.url {
            f.pending = Some(Job::Check);
            job = Job::Save;
        }
        self.sequence += 1;
        let seq = self.sequence;
        f.working = Some((job, seq, url.clone()));
        f.message = None;
        let host = self.host.clone();
        cx.latest(URLS[i], move || {
            let change = SetEndpoint { signal, url };
            let result = match job {
                Job::Check => host.check(&change).map(|()| None),
                Job::Save => host
                    .settings(Some(&change))
                    .map(|settings| Some(settings.signals[i].clone())),
            };
            event(Event::Finished(signal, seq, result))
        });
    }
    pub(super) fn view(&self) -> View<Action> {
        let mut rows=vec![label("diagnostic-export","OpenTelemetry export").height(26),
            label("diagnostic-export-hint","Enter an OTLP/HTTP receiver URL for each signal you want to send. Clear it to stop.").height(48)
            .control_style(ControlStyle{wrap_label:true,text:appearance::theme().secondary,..Default::default()})];
        if let Some(message) = self.failed {
            rows.push(
                label("export-error", message)
                    .height(42)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    }),
            );
            rows.push(button("export-retry", "Retry", event(Event::Load)).height(30));
        } else if !self.loaded {
            rows.push(label("export-loading", "Loading receivers…").height(28));
        } else {
            for signal in Signal::ALL {
                let i = signal.index();
                let f = &self.fields[i];
                let name = signal.label();
                let title = f
                    .saved
                    .environment
                    .as_ref()
                    .map_or_else(|| name.to_owned(), |key| format!("{name}  ·  Set by {key}"));
                rows.push(label(NAMES[i], title).height(24));
                let edit: fn(String) -> Action = match signal {
                    Signal::Traces => |v| event(Event::Text(Signal::Traces, v)),
                    Signal::Metrics => |v| event(Event::Text(Signal::Metrics, v)),
                    Signal::Logs => |v| event(Event::Text(Signal::Logs, v)),
                };
                let save = event(Event::Request(signal, Job::Save));
                let mut controls =
                    vec![
                        input(URLS[i], format!("{name} receiver URL"), &f.text, edit)
                            .on_submit(save.clone())
                            .on_blur(save)
                            .enabled(f.saved.environment.is_none() && !self.loading),
                    ];
                if valid(f.text.trim()) {
                    controls.push(
                        button(
                            CHECKS[i],
                            "Check",
                            event(Event::Request(signal, Job::Check)),
                        )
                        .enabled(
                            !self.loading
                                && f.pending != Some(Job::Check)
                                && !matches!(f.working, Some((Job::Check, _, _))),
                        )
                        .accessibility(format!("Check {name} receiver"))
                        .width(78),
                    );
                }
                rows.push(row(controls).gap(8).height(34));
                let status = match f.working {
                    Some((Job::Save, _, _)) => "Saving…",
                    Some((Job::Check, _, _)) => "Checking…",
                    None => f.message.unwrap_or(""),
                };
                rows.push(
                    label(STATUS[i], status)
                        .height(32)
                        .control_style(ControlStyle {
                            wrap_label: true,
                            text: appearance::theme().secondary,
                            ..Default::default()
                        }),
                );
            }
        }
        column(rows).gap(5)
    }
}

#[cfg(test)]
mod tests;
