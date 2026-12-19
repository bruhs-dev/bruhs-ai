use crate::{appearance, Action, Sidebar};
use bruhs_ui::{controls::ButtonStyle, icons};
use peel::{
    button, column, label, row, spacer, Context, ControlStyle, Dialog, Rect, Rgb, TextStyle, View,
};
use std::{cell::RefCell, collections::HashSet, path::PathBuf, sync::Arc};

const SAVE: peel::Key = "export-save-work";
const FILE: &str = "response.zip";
const WIDTH: f64 = 360.;
const PADDING: u16 = 14;
const GAP: u16 = 10;
const HEADER: u16 = 24;
const TITLE: u16 = 18;
const LINE: u16 = 15;
const ROW_PADDING: (u16, u16) = (10, 8);
const BOX: u16 = 14;
const BOX_GAP: u16 = 10;
const CHIP: u16 = 18;
const ADVANCE: f64 = 6.8;
const FOOTER: u16 = 30;
const REMOTE: &str = "Include external media";
const STATE: &str = "Include saved widget values";
const UNAVAILABLE: &str = "The file chooser is unavailable.";
const NO_HOST: &str = "Exporting needs the Bruhs desktop app.";
const SAVED: &str = "Saved the reply as a ZIP.";

/// Where a widget in an exported reply comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WidgetSource {
    /// An inline `bruhs-html` widget's markup.
    Html(String),
    /// A published artifact, whose markup the host reads by id.
    Artifact(String),
}

/// A widget whose saved values an export can carry, under the scope GPUI
/// keys its saved state with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportWidget {
    pub scope: String,
    pub source: WidgetSource,
}

/// One reply to bundle as a ZIP at `path` (GPUI Export reply).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRequest {
    /// The reply's text, then each artifact it published.
    pub markdown: String,
    /// The folder local media paths resolve against.
    pub project: String,
    pub widgets: Vec<ExportWidget>,
    /// Include the values typed into the reply's interactive widgets.
    pub include_state: bool,
    /// Download linked remote media into the archive.
    pub include_remote: bool,
    pub path: PathBuf,
}

/// Writes reply bundles to disk.
pub trait ExportHost: Send + Sync {
    /// Runs on a worker and may block. The error is a sentence the user reads.
    fn export_reply(&self, request: &ExportRequest) -> Result<(), String>;
}

impl super::DesktopServices {
    /// Let Export reply save a reply as a ZIP bundle.
    #[must_use]
    pub fn with_export(mut self, host: impl ExportHost + 'static) -> Self {
        self.export = Some(Arc::new(host));
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Open(usize),
    Close,
    Remote,
    State,
    Save,
    Chosen(Result<Vec<PathBuf>, String>),
    Done(Result<(), String>),
}

#[derive(Default)]
pub(crate) struct Panel {
    pub(crate) host: Option<Arc<dyn ExportHost>>,
    open: Option<(u64, usize)>,
    remote: HashSet<(u64, usize)>,
    state: HashSet<(u64, usize)>,
    saving: Option<(u64, usize)>,
    error: Option<String>,
}

impl Panel {
    fn toggle(set: &mut HashSet<(u64, usize)>, reply: (u64, usize)) {
        if !set.remove(&reply) {
            set.insert(reply);
        }
    }

    fn fail(&mut self, error: String, cx: &mut Context<Action>) {
        cx.announce(&error);
        self.error = Some(error);
    }
}

fn action(event: Event) -> Action {
    Action::Export(event)
}

impl Sidebar {
    pub(crate) fn export_event(&mut self, event: Event, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let key = self.threads[&self.current].key;
        let panel = &mut live.export;
        match event {
            Event::Open(index) => {
                panel.open = Some((key, index));
                panel.error = None;
                cx.focus("export-remote");
            }
            Event::Close => {
                panel.open = None;
                panel.error = None;
                cx.focus("draft");
            }
            Event::Remote | Event::State => {
                if let Some(reply) = panel.open {
                    let set = if event == Event::Remote {
                        &mut panel.remote
                    } else {
                        &mut panel.state
                    };
                    Panel::toggle(set, reply);
                }
            }
            Event::Save => {
                let Some(reply) = panel.open.filter(|_| panel.saving.is_none()) else {
                    return;
                };
                if panel.host.is_none() {
                    return panel.fail(NO_HOST.into(), cx);
                }
                panel.error = None;
                let chosen = move |paths: peel::FileSelection| {
                    action(Event::Chosen(paths.map_err(|error| error.to_string())))
                };
                if cx.save_file(FILE, chosen) {
                    panel.saving = Some(reply);
                } else {
                    panel.fail(UNAVAILABLE.into(), cx);
                }
            }
            Event::Chosen(paths) => {
                let Some(reply) = panel.saving.take() else {
                    return;
                };
                let path = match paths {
                    Err(error) => return panel.fail(error, cx),
                    Ok(mut paths) => match paths.pop() {
                        Some(path) => path,
                        None => return,
                    },
                };
                let Some(request) = self.export_request(reply, path) else {
                    return;
                };
                let Some(live) = self.live.as_mut() else {
                    return;
                };
                let panel = &mut live.export;
                let Some(host) = panel.host.clone() else {
                    return;
                };
                if cx.submit(SAVE, move || {
                    action(Event::Done(host.export_reply(&request)))
                }) {
                    panel.saving = Some(reply);
                }
            }
            Event::Done(result) => {
                panel.saving = None;
                match result {
                    Ok(()) => cx.announce(SAVED),
                    Err(error) => panel.fail(error, cx),
                }
            }
        }
    }

    fn export_request(&self, (key, index): (u64, usize), path: PathBuf) -> Option<ExportRequest> {
        let (id, thread) = self.threads.iter().find(|(_, thread)| thread.key == key)?;
        let (markdown, widgets) = thread.reply.export(index, id)?;
        let panel = &self.live.as_ref()?.export;
        let project = thread
            .reply
            .place()
            .worktree
            .clone()
            .unwrap_or_else(|| thread.reply.project_path().to_owned());
        Some(ExportRequest {
            markdown,
            project,
            widgets,
            include_state: panel.state.contains(&(key, index)),
            include_remote: panel.remote.contains(&(key, index)),
            path,
        })
    }

    pub(crate) fn export_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let panel = &self.live.as_ref()?.export;
        let key = self.threads[&self.current].key;
        let reply = panel.open.filter(|(owner, _)| *owner == key)?;
        let prose = appearance::prose();
        let ink = |index: usize| Rgb::from_hex(prose.palette.text[index]);
        let tone = |index: usize| Rgb::from_hex(prose.palette.surface[index]);
        let window = appearance::theme().window;
        let fill = appearance::overlay(window, tone(1), 95);
        let border = appearance::overlay(fill, tone(3), 70);
        let width = WIDTH.min(bounds.width - 24.).max(0.);
        let inner = width - f64::from(2 * PADDING + 2);
        let remote = panel.remote.contains(&reply);
        let state = panel.state.contains(&reply);
        let small = appearance::small_label();
        let medium = appearance::small_action().font;
        let text = |size: u16, foreground: Rgb, bold: bool| TextStyle {
            font: if bold { medium } else { small.font },
            size,
            foreground: Some(foreground),
            ..small
        };
        let header = row([
            label("export-icon", "")
                .control_style(ControlStyle {
                    svg: Some(appearance::tinted_icon(
                        icons::DOWNLOAD,
                        Rgb::from_hex(prose.palette.accent[3]),
                    )),
                    preserve_svg_color: true,
                    svg_size: Some(13),
                    centered: true,
                    ..Default::default()
                })
                .width(13)
                .height(HEADER),
            label("export-title", "Export reply")
                .control_style(ControlStyle {
                    text: text(12, ink(0), true),
                    ..Default::default()
                })
                .width(u16::try_from("Export reply".len()).unwrap_or(0) * 8)
                .height(HEADER),
            column([label("export-zip", "ZIP")
                .control_style(ControlStyle {
                    text: text(10, ink(3), true),
                    centered: true,
                    text_padding: Some((0, 0)),
                    ..Default::default()
                })
                .height(CHIP - 2)
                .background(appearance::overlay(fill, tone(2), 80))
                .corner_radius(CHIP / 2 - 1)])
            .padding(1)
            .background(appearance::overlay(fill, tone(3), 60))
            .corner_radius(CHIP / 2)
            .width(32)
            .height(CHIP),
            spacer(),
            button("export-close", "", action(Event::Close))
                .control_style(ControlStyle {
                    svg: Some(appearance::tinted_icon(icons::CLOSE, ink(4))),
                    preserve_svg_color: true,
                    svg_size: Some(13),
                    icon_only: true,
                    centered: true,
                    radius: 6,
                    accessibility_label: Some("Close export options".into()),
                    ..Default::default()
                })
                .width(HEADER)
                .height(HEADER),
        ])
        .gap(6)
        .center_items()
        .height(HEADER);
        let mut height = 2 * PADDING + 2 + HEADER;
        let mut items = vec![header];
        let description = if remote {
            "Downloads linked remote media into the archive."
        } else {
            "Keeps remote links; local media and widgets are included."
        };
        let choices = [
            (
                "export-remote",
                "export-remote-detail",
                REMOTE,
                description,
                remote,
                Event::Remote,
            ),
            (
                "export-state",
                "export-state-detail",
                STATE,
                "Includes text and inputs entered in interactive widgets.",
                state,
                Event::State,
            ),
        ];
        let surface = (appearance::overlay(fill, tone(0), 50), tone(2));
        let mut boxes = Vec::new();
        for (key, detail, title, description, checked, event) in choices {
            let (view, rows) = checkbox(
                (key, detail),
                (title, description),
                checked,
                action(event),
                inner,
                surface,
                (text(12, ink(1), true), text(11, ink(4), false)),
            );
            height += rows;
            boxes.push(view);
        }
        height += GAP + 6 + GAP + FOOTER;
        items.push(column(boxes).gap(6));
        if let Some(error) = &panel.error {
            let lines = wrapped(error, inner);
            items.push(
                column([label("export-error", error.clone())
                    .control_style(ControlStyle {
                        text: text(12, appearance::danger_menu(), false),
                        wrap_label: true,
                        line_height: Some(f64::from(LINE)),
                        ..Default::default()
                    })
                    .height(lines * LINE)])
                .alert("export-alert", error.clone())
                .height(lines * LINE),
            );
            height += GAP + lines * LINE;
        }
        let controls = appearance::controls();
        let saving = panel.saving.is_some();
        let save = if saving {
            controls.small_button_disabled(
                "export-save",
                "Save ZIP",
                action(Event::Save),
                ButtonStyle::Primary,
                fill,
            )
        } else {
            controls.small_button(
                "export-save",
                "Save ZIP",
                Some(appearance::tinted_icon(icons::DOWNLOAD, tone(0))),
                action(Event::Save),
                ButtonStyle::Primary,
                fill,
            )
        };
        items.push(
            row([
                save,
                spacer(),
                controls.small_button(
                    "export-cancel",
                    "Close",
                    None,
                    action(Event::Close),
                    ButtonStyle::Ghost,
                    fill,
                ),
            ])
            .center_items()
            .height(FOOTER),
        );
        let size = (width, f64::from(height));
        Some(Dialog {
            bounds: Rect {
                x: ((bounds.width - size.0) / 2.).max(0.),
                y: ((bounds.height - size.1) / 2.).max(0.),
                width: size.0,
                height: size.1,
            },
            dismiss: action(Event::Close),
            body: column([column(items)
                .gap(GAP)
                .padding(PADDING)
                .background(fill)
                .corner_radius(7)])
            .padding(1)
            .background(border)
            .corner_radius(8)
            .accessibility_group("export-panel", "Export reply"),
        })
    }
}

fn wrapped(text: &str, width: f64) -> u16 {
    let per_line = (width / ADVANCE).floor().max(1.);
    let mut lines = 1u16;
    let mut used = 0.;
    for word in text.split_whitespace() {
        let length = f64::from(u32::try_from(word.chars().count()).unwrap_or(u32::MAX));
        if used > 0. && used + 1. + length > per_line {
            lines = lines.saturating_add(1);
            used = length;
        } else {
            used += if used > 0. { 1. + length } else { length };
        }
    }
    lines
}

fn checkbox(
    (key, detail): (peel::Key, peel::Key),
    (title, description): (&str, &str),
    checked: bool,
    toggle: Action,
    width: f64,
    (row_fill, ring): (Rgb, Rgb),
    (strong, muted): (TextStyle, TextStyle),
) -> (View<Action>, u16) {
    let text_width = width - f64::from(2 + 2 * ROW_PADDING.0 + BOX + BOX_GAP);
    let lines = wrapped(description, text_width);
    let toggle = button(key, title, toggle)
        .checked(checked)
        .control_style(ControlStyle {
            text: strong,
            svg: Some(check_box(checked)),
            preserve_svg_color: true,
            svg_size: Some(BOX),
            svg_spacing: BOX_GAP - 2,
            leading: true,
            text_padding: Some((0, 0)),
            ..Default::default()
        })
        .height(TITLE);
    let detail = row([
        spacer().width(BOX + BOX_GAP),
        label(detail, description.to_owned())
            .control_style(ControlStyle {
                text: muted,
                text_padding: Some((0, 0)),
                wrap_label: true,
                line_height: Some(f64::from(LINE)),
                ..Default::default()
            })
            .height(lines * LINE),
    ])
    .gap(0)
    .height(lines * LINE);
    let height = 2 + 2 * ROW_PADDING.1 + TITLE + 2 + lines * LINE;
    let view = column([column([toggle, detail])
        .gap(2)
        .padding_xy(ROW_PADDING.0, ROW_PADDING.1)
        .background(row_fill)
        .corner_radius(5)])
    .padding(1)
    .background(appearance::overlay(row_fill, ring, 80))
    .corner_radius(6)
    .height(height);
    (view, height)
}

type DrawnBox = (bool, Rgb, Rgb, &'static [u8]);

fn check_box(checked: bool) -> &'static [u8] {
    thread_local! {
        static BOXES: RefCell<Vec<DrawnBox>> = const { RefCell::new(Vec::new()) };
    }
    let palette = appearance::prose().palette;
    let (edge, inside) = if checked {
        (palette.accent[4], palette.accent[4])
    } else {
        (palette.text[4], palette.surface[1])
    };
    let (edge, inside) = (Rgb::from_hex(edge), Rgb::from_hex(inside));
    BOXES.with_borrow_mut(|cache| {
        if let Some(&(.., bytes)) = cache
            .iter()
            .find(|(c, e, i, _)| *c == checked && *e == edge && *i == inside)
        {
            return bytes;
        }
        let hex = |Rgb(r, g, b): Rgb| format!("#{r:02x}{g:02x}{b:02x}");
        let mark = if checked {
            format!(
                "<path d=\"M4 7.2 6.1 9.3 10 5\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.6\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                hex(Rgb::from_hex(palette.surface[0]))
            )
        } else {
            String::new()
        };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"14\" height=\"14\" viewBox=\"0 0 14 14\"><rect x=\"0.5\" y=\"0.5\" width=\"13\" height=\"13\" rx=\"3.5\" fill=\"{}\" stroke=\"{}\"/>{mark}</svg>",
            hex(inside),
            hex(edge)
        );
        let bytes: &'static [u8] = Box::leak(svg.into_bytes().into_boxed_slice());
        cache.push((checked, edge, inside, bytes));
        bytes
    })
}
