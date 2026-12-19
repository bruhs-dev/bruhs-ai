use super::{appearance, icons, Action, Context, Sidebar};
use bruhs_models::{
    num::ToIntSaturating,
    workspace_trust::{banner_summary, WorkspaceTrustStatus},
};
use peel::{button, column, label, row, spacer, ControlStyle, Rgb, TextStyle, View};
use std::{path::Path, sync::Arc};

const INSPECT: peel::Key = "workspace-trust";
const SAVE: peel::Key = "workspace-trust-save";
const TRUST: &str = "Trust folder";
const TRUSTING: &str = "Trusting…";
const TITLE_LINE: u16 = 21;
const DETAIL_LINE: u16 = 19;
const BUTTON_HEIGHT: u16 = 28;
const ICON: u16 = 16;
const PADDING_X: u16 = 12;
const PADDING_Y: u16 = 8;
const ICON_GAP: u16 = 10;
const ACTION_GAP: u16 = 12;
const TITLE_ADVANCE: f64 = 7.8;
const DETAIL_ADVANCE: f64 = 7.2;
const BUTTON_ADVANCE: f64 = 7.488;

/// Reads and saves the host's Workspace Trust for project folders.
pub trait WorkspaceTrustHost: Send + Sync {
    /// Passively inspect a folder. Runs on a worker and may block.
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus;
    /// Trust a folder and return its refreshed status. Runs on a worker.
    /// The error is a sentence shown after "Could not trust folder: ".
    fn trust(&self, path: &Path) -> Result<WorkspaceTrustStatus, String>;
    /// Every trusted folder, as saved. Runs on a worker.
    fn trusted(&self) -> Result<Vec<String>, String>;
    /// Remove `path` from the trusted folders and return the rest. Runs on a
    /// worker.
    fn revoke(&self, path: &str) -> Result<Vec<String>, String>;
}

impl crate::chat::DesktopServices {
    /// Warn above the composer when a project folder's own configs are isolated.
    #[must_use]
    pub fn with_workspace_trust(mut self, host: impl WorkspaceTrustHost + 'static) -> Self {
        self.workspace_trust = Some(Arc::new(host));
        self
    }
}

#[derive(Clone)]
pub(crate) enum Event {
    Inspected {
        path: String,
        status: WorkspaceTrustStatus,
    },
    Trust,
    Saved {
        path: String,
        result: Result<WorkspaceTrustStatus, String>,
    },
}

#[derive(Default)]
pub(crate) struct Trust {
    pub(crate) host: Option<Arc<dyn WorkspaceTrustHost>>,
    scope: Option<(u64, String)>,
    status: Option<WorkspaceTrustStatus>,
    saving: bool,
    error: Option<String>,
}

impl Trust {
    fn path(&self) -> Option<&str> {
        self.scope.as_ref().map(|(_, path)| path.as_str())
    }
}

fn lines(text: &str, width: f64, advance: f64) -> u16 {
    let columns = (width / advance).floor().max(1.);
    let mut used = 0.;
    let mut count = 1u16;
    for word in text.split_whitespace() {
        let length = f64::from(u32::try_from(word.chars().count()).unwrap_or(u32::MAX));
        if used > 0. && used + 1. + length > columns {
            count = count.saturating_add(1);
            used = length;
        } else {
            used += length + if used > 0. { 1. } else { 0. };
        }
        while used > columns {
            count = count.saturating_add(1);
            used -= columns;
        }
    }
    count
}

fn button_width(title: &str) -> u16 {
    let chars = f64::from(u32::try_from(title.chars().count()).unwrap_or(u32::MAX));
    (chars * BUTTON_ADVANCE + 18.).round().to_u16_saturating()
}

impl Sidebar {
    pub(crate) fn reconcile_trust(&mut self, cx: &mut Context<Action>) {
        let Some(host) = &self.trust.host else {
            return;
        };
        let thread = &self.threads[&self.current];
        let path = thread.reply.project_path();
        let scoped = thread.project.is_some() && !path.is_empty();
        let unchanged = match &self.trust.scope {
            Some((key, seen)) => scoped && *key == thread.key && seen == path,
            None => !scoped,
        };
        if unchanged {
            return;
        }
        let host = host.clone();
        let wanted = scoped.then(|| (thread.key, path.to_owned()));
        let same_path = wanted.as_ref().map(|(_, path)| path.as_str()) == self.trust.path();
        self.trust.scope = wanted;
        self.trust.error = None;
        if !same_path {
            self.trust.status = None;
        }
        let Some(path) = self.trust.path().map(str::to_owned) else {
            cx.cancel(INSPECT);
            return;
        };
        cx.latest(INSPECT, move || {
            let status = host.inspect(Path::new(&path));
            Action::Trust(Event::Inspected { path, status })
        });
    }

    pub(crate) fn trust_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Inspected { path, status } => {
                if self.trust.path() == Some(path.as_str()) {
                    let warned = self
                        .trust
                        .status
                        .as_ref()
                        .is_some_and(WorkspaceTrustStatus::should_warn);
                    if status.should_warn() && !warned {
                        cx.announce(&banner_summary(&status.risks));
                    }
                    self.trust.status = Some(status);
                }
            }
            Event::Trust => {
                if self.trust.saving || !self.trust_warns() {
                    return;
                }
                let (Some(host), Some(path)) = (
                    self.trust.host.clone(),
                    self.trust.path().map(str::to_owned),
                ) else {
                    return;
                };
                if cx.submit(SAVE, move || {
                    let result = host.trust(Path::new(&path));
                    Action::Trust(Event::Saved { path, result })
                }) {
                    self.trust.saving = true;
                    self.trust.error = None;
                }
            }
            Event::Saved { path, result } => {
                self.trust.saving = false;
                if self.trust.path() != Some(path.as_str()) {
                    return;
                }
                match result {
                    Ok(status) => {
                        cx.cancel(INSPECT);
                        let hidden = !status.should_warn();
                        self.trust.status = Some(status);
                        self.trust.error = None;
                        if hidden && self.live.is_some() {
                            cx.focus("draft");
                        }
                    }
                    Err(error) => {
                        let error = format!("Could not trust folder: {error}");
                        cx.announce(&error);
                        self.trust.error = Some(error);
                    }
                }
            }
        }
    }

    pub(crate) fn invalidate_trust(&mut self, cx: &mut Context<Action>) {
        if self.trust.saving {
            return;
        }
        let (Some(host), Some(path)) = (
            self.trust.host.clone(),
            self.trust.path().map(str::to_owned),
        ) else {
            return;
        };
        self.trust.error = None;
        cx.latest(INSPECT, move || {
            let status = host.inspect(Path::new(&path));
            Action::Trust(Event::Inspected { path, status })
        });
    }

    fn trust_warns(&self) -> bool {
        let current = &self.threads[&self.current];
        self.trust
            .scope
            .as_ref()
            .is_some_and(|(_, path)| path == current.reply.project_path())
            && self
                .trust
                .status
                .as_ref()
                .is_some_and(WorkspaceTrustStatus::should_warn)
    }

    pub(crate) fn trust_banner(&self, content_width: f64) -> Option<View<Action>> {
        if !self.trust_warns() {
            return None;
        }
        let status = self.trust.status.as_ref()?;
        let summary = banner_summary(&status.risks);
        let width = self
            .layout
            .width
            .limit()
            .map_or(content_width - 24., |limit| {
                (content_width - 24.).min(f64::from(limit))
            });
        let saving = self.trust.saving;
        let title = if saving { TRUSTING } else { TRUST };
        let action_width = button_width(title);
        let text_width = width
            - f64::from(2 + 2 * PADDING_X + ICON + ICON_GAP + ACTION_GAP)
            - f64::from(action_width);
        let title_height = TITLE_LINE * lines(&summary, text_width, TITLE_ADVANCE);
        let detail = self.trust.error.clone();
        let detail_height = detail
            .as_deref()
            .map_or(0, |d| DETAIL_LINE * lines(d, text_width, DETAIL_ADVANCE));
        let text_height = title_height
            + if detail.is_some() {
                2 + detail_height
            } else {
                0
            };
        let theme = appearance::theme();
        let ink = appearance::fruit(bruhs_ui::tokens::DURIAN_200_DARK, 0x5c3c04);
        let fill = appearance::overlay(theme.window, appearance::fruit(0xcd8e0d, 0x89600a), 16);
        let accent = appearance::fruit(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707);
        let ring = appearance::overlay(fill, accent, 20);
        let icon = label("trust-icon", "")
            .control_style(ControlStyle {
                svg: Some(appearance::icon(icons::ALERT_TRIANGLE, "").bytes),
                svg_size: Some(ICON),
                text: TextStyle {
                    foreground: Some(accent),
                    ..theme.body
                },
                centered: true,
                ..Default::default()
            })
            .width(ICON)
            .height(ICON);
        let mut text = vec![label("trust-summary", summary)
            .control_style(ControlStyle {
                wrap_label: true,
                line_height: Some(f64::from(TITLE_LINE)),
                text: TextStyle {
                    font: appearance::medium(),
                    size: 13,
                    foreground: Some(ink),
                    ..theme.body
                },
                ..Default::default()
            })
            .height(title_height)];
        if let Some(detail) = detail {
            text.push(
                label("trust-detail", detail)
                    .control_style(ControlStyle {
                        wrap_label: true,
                        line_height: Some(f64::from(DETAIL_LINE)),
                        text: TextStyle {
                            font: appearance::prose().code,
                            size: 12,
                            foreground: Some(ink),
                            ..theme.body
                        },
                        ..Default::default()
                    })
                    .height(detail_height),
            );
        }
        let text = column(text).gap(2).height(text_height);
        let content = if self.trust.error.is_some() {
            row([
                column([spacer().height(2), icon]).gap(0).width(ICON),
                spacer().width(ICON_GAP),
                text,
            ])
            .gap(0)
            .height(text_height)
        } else {
            row([icon, spacer().width(ICON_GAP), text])
                .gap(0)
                .center_items()
                .height(text_height)
        };
        let action = button("trust-folder", title, Action::Trust(Event::Trust))
            .enabled(!saving)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(theme.window),
                    ..appearance::small_action()
                },
                accessibility_label: Some(title.to_owned()),
                ..Default::default()
            })
            .width(action_width)
            .height(BUTTON_HEIGHT)
            .background(Rgb::from_hex(appearance::prose().palette.accent[4]))
            .corner_radius(8);
        let height = text_height.max(BUTTON_HEIGHT) + 2 * PADDING_Y + 2;
        Some(
            column([row([content, spacer().width(ACTION_GAP), action])
                .gap(0)
                .center_items()
                .padding_xy(PADDING_X, PADDING_Y)
                .background(fill)
                .corner_radius(13)])
            .gap(0)
            .padding(1)
            .height(height)
            .background(ring)
            .corner_radius(14),
        )
    }
}

#[cfg(test)]
mod tests;
