use super::*;
use crate::dock::settings::voice::{card, section, style, Style};
use crate::trust::WorkspaceTrustHost;
use bruhs_models::workspace_trust::{SETTINGS_DESCRIPTION, SETTINGS_TITLE};
use bruhs_ui::controls::{ButtonStyle, Controls};
use peel::{Item, RowButton, RowCommand, Rows};

pub(super) const LINK: Key = "settings-trusted-folders";
pub(super) const TITLE: &str = SETTINGS_TITLE;
const WORK: Key = "settings-trusted-folders-work";
const REFRESH: Key = "settings-refresh-trusted-folders";
const LIST: Key = "settings-trusted-folder-list";
const REVOKE: Key = "revoke-trust";
const LINE: u16 = 20;
const TEXT_GAP: u16 = 4;
const ROW_PADDING: u16 = 12;
const TEXT_INSET: u16 = 13;
const ROW_INSET: u16 = 15;
const MIN_ROW: u16 = 44;
const PATH_ROW: u16 = 44;
const PATH_PITCH: u16 = 30;
const PATH_LEADING: u16 = 9;
const REVOKE_WIDTH: u16 = 112;
const CONTENT: u16 = 672;

#[derive(Clone)]
pub(crate) enum Change {
    Refresh,
    Revoke(u64),
    Row,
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
        TITLE,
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

    pub(super) fn view(&self) -> View<Action> {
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
        let mut rows = vec![header(title, &lines, refresh, width, &s)];
        if !self.paths.is_empty() {
            rows.push(self.list());
        }
        let page = section(
            "settings-folder-permissions",
            "Folder permissions",
            card(rows, &s),
            &s,
        );
        column([spacer().height(1), page.0.height(page.1)]).gap(0)
    }

    fn list(&self) -> (View<Action>, u16) {
        let commands: Arc<[RowCommand]> = Arc::new([RowCommand {
            key: REVOKE,
            label: "Revoke trust".into(),
        }]);
        let rows = Rows::with_buttons(
            (0u64..).zip(&self.paths).map(|(id, path)| {
                Item::new(id, path.as_str())
                    .indent(TEXT_INSET - PATH_LEADING)
                    .context_menu(commands.clone())
            }),
            [RowButton {
                key: REVOKE,
                width: REVOKE_WIDTH,
                icon: None,
            }],
        )
        .expect("one row per trusted folder");
        let count = u16::try_from(self.paths.len()).unwrap_or(u16::MAX);
        let rows_height = PATH_PITCH.saturating_mul(count);
        let inset = (PATH_ROW - PATH_PITCH) / 2;
        let height = rows_height.saturating_add(2 * inset);
        let list = list_box(LIST, TITLE, rows, |_| change(Change::Row))
            .without_default_selection()
            .on_context_menu(|id, _| change(Change::Revoke(id)))
            .height(rows_height);
        let band = column([spacer().height(inset), list, spacer().height(inset)])
            .gap(0)
            .height(height);
        (band, height)
    }
}

fn header(
    title: &str,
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
    let mut left = vec![text("settings-trusted-folders-title", title, s.title)];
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

impl Sidebar {
    pub(super) fn open_trusted_folders(&mut self, origin: Key, cx: &mut Context<Action>) {
        self.dock.settings = Settings {
            trusted: true,
            ..Default::default()
        };
        self.dock.overlay = Overlay::Settings(origin);
        self.dock.trusted.update(None, cx);
        cx.focus(LINK);
    }

    pub(super) fn trusted_edit(&mut self, event: Change, cx: &mut Context<Action>) {
        if !self.dock.settings.trusted || !matches!(self.dock.overlay, Overlay::Settings(_)) {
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
            Change::Row => {}
            Change::Done { revoking, result } => {
                if folders.finished(revoking, result) {
                    self.invalidate_trust(cx);
                }
                let notice = self.dock.trusted.notice;
                if !notice.is_empty() {
                    cx.announce(notice);
                }
            }
        }
    }
}
