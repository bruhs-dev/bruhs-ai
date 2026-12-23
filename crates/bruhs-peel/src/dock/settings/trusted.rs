use super::*;
use crate::dock::settings::voice::{card, section, style, Style};
use crate::trust::WorkspaceTrustHost;
use bruhs_models::num::ToIntSaturating;
use bruhs_models::workspace_trust::{SETTINGS_DESCRIPTION, SETTINGS_TITLE};
use bruhs_ui::controls::{ButtonStyle, Controls};
use std::{
    collections::BTreeMap,
    sync::{Mutex, PoisonError},
};

pub(super) const TITLE: &str = SETTINGS_TITLE;
const WORK: Key = "settings-trusted-folders-work";
const REFRESH: Key = "settings-refresh-trusted-folders";
const LINE: u16 = 20;
const TEXT_GAP: u16 = 4;
const ROW_PADDING: u16 = 12;
const TEXT_INSET: u16 = 13;
const ROW_INSET: u16 = 15;
const MIN_ROW: u16 = 44;
const CONTENT: u16 = 672;
const REVOKE: &str = "Revoke trust";
const SECTION_GAP: u16 = 24;

fn indexed(prefix: &'static str, n: usize) -> Key {
    static KEYS: Mutex<BTreeMap<(&str, usize), Key>> = Mutex::new(BTreeMap::new());
    let mut keys = KEYS.lock().unwrap_or_else(PoisonError::into_inner);
    keys.entry((prefix, n))
        .or_insert_with(|| Box::leak(format!("{prefix}{n}").into_boxed_str()))
}

pub(crate) fn revoke_key(n: usize) -> Key {
    indexed("settings-revoke-trust-", n)
}

pub(crate) fn path_key(n: usize) -> Key {
    indexed("settings-trusted-folder-", n)
}

#[derive(Clone)]
pub(crate) enum Change {
    Refresh,
    Revoke(u64),
    Done {
        revoking: bool,
        result: Result<Vec<String>, String>,
    },
}

pub(super) fn change(change: Change) -> Action {
    edit(Edit::Trusted(change))
}

pub(super) fn search_entry() -> (u64, &'static str, &'static str, &'static str) {
    (
        TRUSTED,
        TITLE,
        sharing::TITLE,
        "workspace trust trusted folders revoke folder permissions untrusted repo configs",
    )
}

#[derive(Default)]
pub(crate) struct Folders {
    pub(crate) host: Option<Arc<dyn WorkspaceTrustHost>>,
    paths: Vec<String>,
    busy: bool,
    notice: &'static str,
}

impl Folders {
    pub(crate) fn available(&self) -> bool {
        self.host.is_some()
    }

    pub(super) fn update(&mut self, revoke: Option<String>, cx: &mut Context<Action>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let revoking = revoke.is_some();
        self.busy = true;
        self.notice = if revoking {
            "Revoking trust…"
        } else {
            "Loading trusted folders…"
        };
        cx.latest(WORK, move || {
            let result = match revoke {
                Some(path) => host.revoke(&path),
                None => host.trusted(),
            };
            change(Change::Done { revoking, result })
        });
    }

    fn finished(&mut self, revoking: bool, result: Result<Vec<String>, String>) -> bool {
        self.busy = false;
        match result {
            Ok(paths) => {
                self.notice = match (revoking, paths.is_empty()) {
                    (true, true) => "Trust revoked. No trusted folders.",
                    (true, false) => "Trust revoked.",
                    (false, _) => "",
                };
                self.paths = paths;
                revoking
            }
            Err(_) => {
                self.notice = if revoking {
                    "Could not revoke trust. Try again."
                } else {
                    "Could not load trusted folders. Refresh to try again."
                };
                false
            }
        }
    }

    pub(super) fn view(&self) -> (View<Action>, f64) {
        let s = style();
        let controls = appearance::controls();
        let refresh = if self.busy {
            controls.small_button_disabled(
                REFRESH,
                "Refresh",
                change(Change::Refresh),
                ButtonStyle::Outline,
                s.fill,
            )
        } else {
            controls.small_button(
                REFRESH,
                "Refresh",
                None,
                change(Change::Refresh),
                ButtonStyle::Outline,
                s.fill,
            )
        }
        .accessibility("Refresh trusted folders");
        let title = if self.paths.is_empty() && self.notice.is_empty() {
            "No trusted folders"
        } else {
            TITLE
        };
        let mut lines = Vec::new();
        if !self.paths.is_empty() {
            lines.push(("settings-trusted-folders-detail", SETTINGS_DESCRIPTION));
        }
        if !self.notice.is_empty() {
            lines.push(("settings-trusted-folders-notice", self.notice));
        }
        let width = Controls::small_width("Refresh", false);
        let mut rows = vec![header(
            ("settings-trusted-folders-title", title),
            &lines,
            refresh,
            width,
            &s,
        )];
        let revoke_width = Controls::small_width(REVOKE, false);
        for (index, path) in self.paths.iter().enumerate() {
            let key = revoke_key(index);
            let id = u64::try_from(index).unwrap_or(u64::MAX);
            let button = if self.busy {
                controls.small_button_disabled(
                    key,
                    REVOKE,
                    change(Change::Revoke(id)),
                    ButtonStyle::Outline,
                    s.fill,
                )
            } else {
                controls.small_button(
                    key,
                    REVOKE,
                    None,
                    change(Change::Revoke(id)),
                    ButtonStyle::Outline,
                    s.fill,
                )
            }
            .accessibility(format!("Revoke trust for {path}"));
            rows.push(header(
                (path_key(index), path),
                &[],
                button,
                revoke_width,
                &s,
            ));
        }
        section(
            "settings-folder-permissions",
            "Folder permissions",
            card(rows, &s),
            &s,
        )
    }
}

fn header(
    (title_key, title): (Key, &str),
    lines: &[(Key, &str)],
    control: View<Action>,
    control_width: u16,
    s: &Style,
) -> (View<Action>, u16) {
    let text = |key, value: &str, style| {
        label(key, value)
            .control_style(ControlStyle {
                text: style,
                wrap_label: true,
                line_height: Some(f64::from(LINE)),
                ..Default::default()
            })
            .height(LINE)
    };
    let text_width = CONTENT - control_width - 32;
    let mut left = vec![text(title_key, title, s.title)];
    let mut text_height = LINE;
    for &(key, value) in lines {
        let chars = u16::try_from(value.chars().count()).unwrap_or(u16::MAX);
        let count = (chars.saturating_mul(8) / text_width.max(1)).saturating_add(1);
        left.push(spacer().height(TEXT_GAP));
        left.push(text(key, value, s.muted).height(LINE * count));
        text_height += TEXT_GAP + LINE * count;
    }
    let inner = text_height.max(28);
    let height = (inner + 2 * ROW_PADDING).max(MIN_ROW);
    let middle = |view: View<Action>, own: u16| {
        column([
            spacer().height(inner.saturating_sub(own) / 2),
            view.height(own),
        ])
        .gap(0)
        .height(inner)
    };
    (
        row([
            spacer().width(TEXT_INSET),
            middle(column(left).gap(0), text_height).width(text_width),
            spacer(),
            middle(control, 28).width(control_width),
            spacer().width(ROW_INSET),
        ])
        .gap(0)
        .padding_xy(0, (height - inner) / 2)
        .height(height),
        height,
    )
}

const SCROLL: (&str, &str) = ("settings-sharing-scroll", sharing::TITLE);

impl Sidebar {
    pub(super) fn access_page(
        &self,
        page: &sharing::Page,
        width: f64,
        height: f64,
    ) -> (View<Action>, Option<(&'static str, &'static str)>) {
        let phone = &self.dock.phone;
        let folders = self
            .dock
            .trusted
            .available()
            .then(|| self.dock.trusted.view());
        if !phone.available {
            let (card, card_height) = folders.unwrap_or((spacer(), 0.));
            return (
                column([spacer().height(1), card.exact_height(card_height)]).gap(0),
                Some(SCROLL),
            );
        }
        let Some((card, card_height)) = folders.filter(|_| !page.panel_open(phone)) else {
            return (page.view(phone, width, height), None);
        };
        let shared = page.view_sized(phone, (width, height), true);
        let shared_height = shared.natural_height().ceil().to_u16_saturating();
        let content = column([
            shared.height(shared_height),
            spacer().height(SECTION_GAP),
            card.exact_height(card_height),
        ])
        .gap(0);
        (content, Some(SCROLL))
    }

    pub(super) fn trusted_edit(&mut self, event: Change, cx: &mut Context<Action>) {
        if self.dock.settings.sharing.is_none()
            || !matches!(self.dock.overlay, Overlay::Settings(_))
        {
            if let Change::Done { revoking, result } = event {
                if self.dock.trusted.finished(revoking, result) {
                    self.invalidate_trust(cx);
                }
            }
            return;
        }
        let folders = &mut self.dock.trusted;
        match event {
            Change::Refresh => folders.update(None, cx),
            Change::Revoke(id) => {
                let path = usize::try_from(id)
                    .ok()
                    .and_then(|i| folders.paths.get(i))
                    .cloned();
                if let Some(path) = path {
                    folders.update(Some(path), cx);
                }
            }
            Change::Done { revoking, result } => {
                if folders.finished(revoking, result) {
                    self.invalidate_trust(cx);
                }
                if revoking {
                    cx.focus(REFRESH);
                }
                let notice = self.dock.trusted.notice;
                if !notice.is_empty() {
                    cx.announce(notice);
                }
            }
        }
    }
}
