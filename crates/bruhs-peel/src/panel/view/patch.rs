use super::{panel_button, selection};
use crate::{
    appearance, icons,
    panel::{review::Find, Action, Event, Panel},
};
use bruhs_models::logic::review::DiffReviewFilter;
use bruhs_models::num::ToIntSaturating;
use peel::{column, label, list_box, row, spacer, ControlStyle, Item, Rgb, TextStyle, View};
use std::cell::RefCell;

pub(super) struct ReviewBar {
    pub chip_padding: u16,
    pub gap: u16,
    pub fold_text: bool,
    pub trailing: u16,
}

pub(super) fn review_bar_fit(width: u16, viewed: &str, fold: &str) -> ReviewBar {
    let bar = |chip_padding, gap, fold_text, trailing| ReviewBar {
        chip_padding,
        gap,
        fold_text,
        trailing,
    };
    let fits = |bar: &ReviewBar| {
        let chips: u16 = FILTERS
            .iter()
            .map(|(_, filter)| chip_width(filter.label(), bar.chip_padding) + bar.gap)
            .sum();
        let action = if bar.fold_text {
            chip_width(fold, CHIP_PADDING)
        } else {
            FOLD_ICON
        };
        let end = viewed_width(viewed) + VIEWED_GAP + action + bar.trailing;
        EDGE + INSET + chips + end <= width
    };
    [
        bar(CHIP_PADDING, 4, true, INSET),
        bar(CHIP_PADDING, 4, false, 7),
    ]
    .into_iter()
    .find(fits)
    .unwrap_or_else(|| bar(11, 2, false, INSET))
}

const FILTERS: [(peel::Key, DiffReviewFilter); 4] = [
    ("panel-all", DiffReviewFilter::All),
    ("panel-code", DiffReviewFilter::Code),
    ("panel-tests", DiffReviewFilter::Tests),
    ("panel-docs", DiffReviewFilter::Docs),
];

fn chip_width(caption: &str, padding: u16) -> u16 {
    mono_width(caption.chars().count(), 75) + padding
}

fn viewed_width(caption: &str) -> u16 {
    mono_width(caption.chars().count(), 75) + 2
}

const EDGE: u16 = 1;
const LABEL_INSET: u16 = 2;
const CHIP_PADDING: u16 = 18;
const FOLD_ICON: u16 = 26;
const VIEWED_GAP: u16 = 3;
const TOOLBAR_GAP: u16 = 8;
const TOOLBAR_ICON: u16 = 28;
const FILE_LINE: u16 = 18;
const TOOLBAR: u16 = 35;
const REVIEW_BAR: u16 = 31;
const INSET: u16 = 12;

fn tone(dark: u32, light: u32) -> Rgb {
    Rgb::from_hex(if appearance::theme().dark {
        dark
    } else {
        light
    })
}

#[derive(Clone, Copy)]
pub(in crate::panel) struct Colors {
    pub added: Rgb,
    pub removed: Rgb,
    pub added_text: Rgb,
    pub removed_text: Rgb,
}

impl Panel {
    pub(crate) fn set_default_wrap(&mut self, wrap: Option<bool>) {
        self.unwrapped = wrap == Some(false);
    }

    pub(crate) fn apply_diff_preferences(&mut self, saved: Option<&serde_json::Value>) {
        let enabled = |key: &str| {
            saved
                .and_then(|v| v.get(key))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
        };
        self.set_default_wrap(appearance::Desktop::current().wrap_code);
        self.blue_orange = enabled("blue_orange");
        self.hide_whitespace = enabled("hide_whitespace");
        self.collapsed = enabled("collapsed");
        self.split = cfg!(target_os = "macos") && enabled("split");
    }

    pub(in crate::panel) fn diff_colors(&self) -> Colors {
        if self.blue_orange {
            let accent = appearance::prose().palette.accent;
            Colors {
                added: tone(0x5b9adf, 0x225b96),
                removed: Rgb::from_hex(accent[3]),
                added_text: tone(0xa1cbff, 0x214d7c),
                removed_text: Rgb::from_hex(accent[2]),
            }
        } else {
            Colors {
                added: tone(bruhs_ui::tokens::PANDAN_400_DARK, 0x286924),
                removed: appearance::danger_menu(),
                added_text: tone(0x7fcc6e, 0x245521),
                removed_text: appearance::danger_text(),
            }
        }
    }
}

fn ink(index: usize) -> Rgb {
    Rgb::from_hex(appearance::prose().palette.text[index])
}

fn argon(color: Rgb) -> TextStyle {
    let prose = appearance::prose();
    TextStyle {
        size: 12,
        foreground: Some(color),
        ..prose.body
    }
}

fn tracked(color: Rgb) -> TextStyle {
    TextStyle {
        foreground: Some(color),
        ..appearance::small_label()
    }
}

fn neon(color: Rgb) -> TextStyle {
    let prose = appearance::prose();
    TextStyle {
        font: prose.code,
        size: 12,
        foreground: Some(color),
        ..prose.body
    }
}

fn mono_width(chars: usize, tenths: u16) -> u16 {
    let chars = u16::try_from(chars).unwrap_or(u16::MAX);
    chars.saturating_mul(tenths).saturating_add(5) / 10
}

fn small_text_width(chars: u32) -> u16 {
    ((f64::from(chars) * 7.75).round()).to_u16_saturating()
}

fn chevron(ink: Rgb) -> &'static [u8] {
    thread_local! {
        static MARKS: RefCell<Vec<(Rgb, &'static [u8])>> = const { RefCell::new(Vec::new()) };
    }
    MARKS.with_borrow_mut(|cache| {
        if let Some(&(_, bytes)) = cache.iter().find(|(color, _)| *color == ink) {
            return bytes;
        }
        let Rgb(r, g, b) = ink;
        let source = String::from_utf8_lossy(appearance::icon(icons::CHEVRON_DOWN, "").bytes);
        let svg = source.replace("currentColor", &format!("#{r:02x}{g:02x}{b:02x}"));
        let bytes: &'static [u8] = Box::leak(svg.into_bytes().into_boxed_slice());
        cache.push((ink, bytes));
        bytes
    })
}

fn rule(percent: u8) -> View<Action> {
    spacer().height(1).background(appearance::overlay(
        appearance::theme().window,
        Rgb::from_hex(appearance::prose().palette.surface[2]),
        percent,
    ))
}

pub(in crate::panel) fn numbered_look(split: bool) -> peel::NumberedLook {
    let theme = appearance::theme();
    let rule = appearance::overlay(
        theme.window,
        Rgb::from_hex(appearance::prose().palette.surface[2]),
        50,
    );
    peel::NumberedLook {
        marker_gap: if split { 0. } else { 5.5 },
        fill_edges: true,
        centered: true,
        closing_rule: Some((rule, 4)),
    }
}

fn lowered<A>(view: View<A>, width: u16) -> View<A> {
    column([spacer().height(7), view.height(20)])
        .gap(0)
        .width(width)
        .height(27)
}

fn text(key: peel::Key, caption: &str, style: TextStyle, width: u16) -> View<Action> {
    lowered(
        label(key, caption).control_style(ControlStyle {
            text: style,
            trailing: true,
            ..Default::default()
        }),
        width + 2,
    )
}

fn counts<A>(
    colors: Colors,
    keys: [peel::Key; 2],
    totals: &str,
    style: fn(Rgb) -> TextStyle,
    (gap, line_height): (u16, Option<f64>),
) -> View<A> {
    let (plus, minus) = totals.split_once(' ').unwrap_or((totals, ""));
    let part = |key, caption: &str, color| {
        label(key, caption)
            .width(mono_width(caption.chars().count(), 75) + 4)
            .height(18)
            .control_style(ControlStyle {
                text: style(color),
                trailing: true,
                line_height,
                ..Default::default()
            })
    };
    row([
        part(keys[0], plus, colors.added),
        part(keys[1], minus, colors.removed),
    ])
    .gap(gap.saturating_sub(4))
    .width(mono_width(totals.chars().count().saturating_sub(1), 75) + gap + 4)
    .height(18)
}

fn icon_button(
    key: peel::Key,
    title: &str,
    name: &str,
    event: Event,
    path: &str,
    active: bool,
) -> View<Action> {
    let view = panel_button(key, title, event)
        .height(28)
        .control_style(ControlStyle {
            text: tracked(ink(if active { 0 } else { 3 })),
            accessibility_label: Some(name.into()),
            ..Default::default()
        })
        .icon(appearance::icon(path, "").bytes);
    if active {
        view.background(selection()).corner_radius(8)
    } else {
        view
    }
}

pub(in crate::panel) fn file_cell(item: &Item, colors: Colors) -> View<()> {
    let lead = item.leading.as_deref().unwrap_or_default();
    let (changed, lead) = lead
        .strip_prefix("Changed")
        .map_or((false, lead), |rest| (true, rest.trim_start()));
    let mut marks = lead.split_whitespace();
    let arrow = marks.next().unwrap_or_default();
    let badge = marks.next().unwrap_or_default();
    let badge_color = match badge {
        "A" => colors.added,
        "D" => colors.removed,
        _ => tone(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707),
    };
    let cell = |key, caption: &str, style: TextStyle, width: Option<u16>| {
        let view = label(key, caption)
            .height(FILE_LINE)
            .control_style(ControlStyle {
                text: style,
                line_height: Some(f64::from(FILE_LINE)),
                ..Default::default()
            });
        match width {
            Some(width) => view.width(width),
            None => view,
        }
    };
    let mut parts = Vec::new();
    if changed {
        parts.push(cell(
            "panel-file-changed",
            "Changed",
            argon(tone(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707)),
            Some(mono_width(7, 75)),
        ));
    }
    parts.push(cell("panel-file-fold", arrow, neon(ink(4)), Some(12)));
    parts.push(cell("panel-file-badge", badge, neon(badge_color), Some(12)));
    let (dir, name) = item
        .label
        .rsplit_once('/')
        .map_or(("", item.label.as_ref()), |(dir, _)| {
            item.label.split_at(dir.len() + 1)
        });
    let name = cell("panel-file-name", name, neon(ink(0)), None);
    parts.push(if dir.is_empty() {
        name
    } else {
        row([
            cell(
                "panel-file-dir",
                dir,
                neon(ink(4)),
                Some(mono_width(dir.chars().count(), 75)),
            ),
            name,
        ])
        .gap(0)
        .height(18)
    });
    if let Some(totals) = item.trailing.as_deref() {
        parts.push(counts(
            colors,
            ["panel-file-added", "panel-file-removed"],
            totals,
            neon,
            (4, Some(f64::from(FILE_LINE))),
        ));
    }
    row([
        spacer().width(2),
        row(parts).gap(8).center_items(),
        spacer().width(1),
    ])
    .gap(0)
    .center_items()
}

impl Panel {
    fn scope_chip(&self, reserved: u16) -> View<Action> {
        let chars = self.review.label.chars().take(60).count();
        let chars = u32::try_from(chars).unwrap_or(u32::MAX);
        let width = (small_text_width(chars) + 34)
            .min(256)
            .min(self.width.saturating_sub(reserved));
        panel_button("panel-scope", &self.review.label, Event::Scopes)
            .height(24)
            .width(width)
            .control_style(ControlStyle {
                text: tracked(ink(0)),
                leading: true,
                text_padding: Some((9, 0)),
                accessory: Some((chevron(ink(3)), 12)),
                preserve_svg_color: true,
                ..Default::default()
            })
            .background(Rgb::from_hex(appearance::prose().palette.surface[2]))
            .corner_radius(8)
    }

    fn diff_toolbar(&self, totals: bool) -> View<Action> {
        let whitespace_gap = if self.width < 496 { 4 } else { TOOLBAR_GAP };
        let counts_width = if totals {
            mono_width(self.changes.totals.chars().count().saturating_sub(1), 77) + 10
        } else {
            0
        };
        let reserved =
            EDGE + 2 * INSET + 3 * TOOLBAR_ICON + 2 * TOOLBAR_GAP + whitespace_gap + counts_width;
        let mut items = vec![self.scope_chip(reserved)];
        if totals {
            let totals = &self.changes.totals;
            items.push(spacer().width(TOOLBAR_GAP - LABEL_INSET));
            items.push(lowered(
                counts(
                    self.diff_colors(),
                    ["panel-note", "panel-note-removed"],
                    totals,
                    tracked,
                    (6, None),
                ),
                counts_width,
            ));
        }
        items.push(spacer());
        let title = if self.hide_whitespace {
            "Show whitespace changes"
        } else {
            "Hide whitespace changes"
        };
        let mut whitespace = panel_button("panel-whitespace", "¶", Event::Whitespace)
            .height(TOOLBAR_ICON)
            .width(TOOLBAR_ICON)
            .control_style(ControlStyle {
                text: tracked(ink(3)),
                accessibility_label: Some(title.into()),
                ..Default::default()
            });
        if self.hide_whitespace {
            whitespace = whitespace.background(selection()).corner_radius(8);
        }
        items.push(whitespace);
        items.push(spacer().width(whitespace_gap));
        items.push(icon_button(
            "panel-wrap",
            if self.unwrapped { "Wrap" } else { "Unwrap" },
            if self.unwrapped {
                "Enable line wrap"
            } else {
                "Disable line wrap"
            },
            Event::ToggleWrap,
            icons::WRAP_TEXT,
            !self.unwrapped,
        ));
        items.push(spacer().width(TOOLBAR_GAP));
        items.push(icon_button(
            "panel-refresh",
            "Refresh",
            "Refresh",
            Event::Reload,
            icons::REFRESH,
            false,
        ));
        row(items)
            .height(TOOLBAR)
            .padding_xy(INSET, 0)
            .gap(0)
            .center_items()
    }

    fn review_bar(&self) -> View<Action> {
        let n = self.rows.items().len();
        let viewed = format!("{} of {n} viewed", self.changes.viewed);
        let fold = if self.changes.expand {
            "Expand all"
        } else {
            "Collapse all"
        };
        let fit = review_bar_fit(self.width, &viewed, fold);
        let chip = |(key, filter): (peel::Key, DiffReviewFilter)| {
            let active = filter == self.changes.filter;
            let caption = filter.label();
            let view = panel_button(key, caption, Event::Filter(filter))
                .toggled(active)
                .height(24)
                .width(chip_width(caption, fit.chip_padding))
                .control_style(ControlStyle {
                    text: argon(ink(if active { 0 } else { 3 })),
                    ..Default::default()
                });
            if active {
                view.background(selection()).corner_radius(8)
            } else {
                view
            }
        };
        let mut items = vec![spacer().width(INSET - fit.gap)];
        items.extend(FILTERS.map(chip));
        if n == 0 {
            items.push(spacer());
        } else {
            let button = panel_button("panel-fold", fold, Event::FoldAll)
                .height(24)
                .control_style(ControlStyle {
                    text: argon(ink(3)),
                    accessibility_label: (!fit.fold_text).then(|| fold.into()),
                    ..Default::default()
                });
            let (button, width) = if fit.fold_text {
                (button, chip_width(fold, CHIP_PADDING))
            } else {
                let icon = if self.changes.expand {
                    icons::CHEVRON_RIGHT
                } else {
                    icons::CHEVRON_DOWN
                };
                (button.icon(appearance::icon(icon, "").bytes), FOLD_ICON)
            };
            let count = viewed_width(&viewed);
            items.push(
                row([
                    spacer(),
                    text("panel-viewed", &viewed, argon(ink(3)), count - 2),
                    spacer().width(VIEWED_GAP),
                    button.width(width),
                    spacer().width(fit.trailing),
                ])
                .gap(0)
                .center_items(),
            );
        }
        row(items).height(REVIEW_BAR).gap(fit.gap).center_items()
    }

    fn wide_find_bar(&self, body: &mut Vec<View<Action>>) {
        let search = &self.changes.find;
        if !search.open() {
            return;
        }
        let action = |find| Action::Panel(Event::Find(find));
        let prose = appearance::prose();
        let field = peel::input(
            "panel-find",
            "Find in diff",
            search.query.clone(),
            |query| Action::Panel(Event::Find(Find::Query(query))),
        )
        .on_submit(action(Find::Step(true)))
        .on_shift_submit(action(Find::Step(false)))
        .on_cancel(action(Find::Close))
        .plain_field()
        .height(16)
        .control_style(ControlStyle {
            text: TextStyle {
                font: prose.code,
                size: 14,
                foreground: Some(ink(0)),
                ..prose.body
            },
            placeholder: Some(ink(4)),
            ..Default::default()
        });
        let step = |key, caption, name: &str, event| {
            panel_button(key, caption, Event::Find(event))
                .height(24)
                .width(24)
                .control_style(ControlStyle {
                    text: argon(ink(3)),
                    accessibility_label: Some(name.into()),
                    ..Default::default()
                })
        };
        let count = search.count();
        let close = panel_button("panel-find-close", "×", Event::Find(Find::Close))
            .height(24)
            .control_style(ControlStyle {
                text: argon(ink(3)),
                accessibility_label: Some("Close find".into()),
                ..Default::default()
            })
            .icon(appearance::icon(icons::CLOSE, "").bytes);
        body.push(
            row([
                spacer().width(2),
                field,
                text(
                    "panel-find-count",
                    &count,
                    argon(ink(3)),
                    mono_width(count.chars().count(), 75),
                ),
                step("panel-find-prev", "↑", "Previous match", Find::Step(false)),
                step("panel-find-next", "↓", "Next match", Find::Step(true)),
                close,
                spacer().width(INSET - 8),
            ])
            .height(TOOLBAR)
            .gap(8)
            .center_items()
            .background(appearance::theme().surface),
        );
        body.push(rule(60));
    }

    fn wide_files(&self, body: &mut Vec<View<Action>>) {
        use super::super::editor::Command;
        let n = self.rows.items().len();
        if n == 0 {
            return;
        }
        let row_height = 30;
        let limit = if self.bounds.height < 520. { 1 } else { 3 };
        let visible = u16::try_from(n.min(limit)).expect("bounded file rows");
        let height = row_height * visible + 2;
        let files = list_box(
            "panel-review",
            "Files. Enter to fold or expand, Space to mark viewed or unviewed",
            self.rows.clone(),
            |id| Action::Panel(Event::Review(id, "toggle-fold")),
        )
        .active_row(self.changes.active)
        .on_check(|id, checked| {
            Action::Panel(Event::Review(id, if checked { "view" } else { "unview" }))
        })
        .on_context_menu(|id, key| Action::Panel(Event::Review(id, key)))
        .height(height);
        let files = if self.changes.find.open() {
            files.preview_row(self.changes.find.path_hit())
        } else {
            files
        };
        let (title, command) = if n == 1 {
            ("Open", Command::Open(self.rows.items()[0].id))
        } else {
            ("Open…", Command::Files(self.rows.items()[0].id))
        };
        let open = panel_button("panel-open-editor", title, Event::Editor(command))
            .height(24)
            .width(40)
            .control_style(ControlStyle {
                text: neon(ink(3)),
                leading: true,
                accessibility_label: Some(if n == 1 {
                    format!("Open {} in editor", self.rows.items()[0].label)
                } else {
                    "Choose a file to open in editor".into()
                }),
                ..Default::default()
            });
        body.push(
            row([spacer().width(8), files, open, spacer().width(INSET)])
                .background(appearance::theme().surface)
                .height(height)
                .gap(0)
                .center_items(),
        );
        if let Some(message) = &self.editor.status {
            body.push(
                label("panel-editor-status", message)
                    .height(28)
                    .padding_xy(INSET, 0),
            );
        }
    }

    pub(super) fn diff_document(&self, text: &peel::TextSnapshot) -> View<Action> {
        peel::document("panel-content", "Diff", text.clone())
            .text_actions(self.changes.links.clone())
            .control_style(ControlStyle {
                search_match: self.changes.match_range(),
                #[cfg(target_os = "macos")]
                search_line: Some(Rgb::from_hex(appearance::prose().palette.accent[3])),
                horizontal_scroll: self.unwrapped,
                line_height: Some(20.),
                text_padding: Some((if cfg!(target_os = "macos") { 4 } else { 0 }, 0)),
                fill: Some(appearance::theme().window),
                ..Default::default()
            })
    }

    pub(in crate::panel) fn wide_diff(&self) -> View<Action> {
        let available = self.changes.available();
        let totals = available && !self.rows.items().is_empty();
        let mut body = vec![self.diff_toolbar(totals), rule(50)];
        if !available {
            self.wide_find_bar(&mut body);
        }
        if self.busy {
            body.push(
                label("panel-loading", "Loading diff…")
                    .height(32)
                    .padding_xy(INSET, 0),
            );
        } else if let Some(error) = &self.error {
            body.push(label("panel-error", error).height(56).padding_xy(INSET, 0));
        } else {
            if available {
                body.push(self.review_bar());
                body.push(rule(50));
                self.wide_find_bar(&mut body);
                self.wide_files(&mut body);
            }
            if !self.note.is_empty() && !totals {
                body.push(
                    label("panel-note", &self.note)
                        .height(32)
                        .padding_xy(INSET, 0),
                );
            }
            if let Some(text) = &self.document {
                body.push(spacer().height(4));
                let edge = if cfg!(target_os = "macos") { 0 } else { 4 };
                body.push(column([self.diff_document(text)]).padding_xy(edge, 0));
                body.push(spacer().height(8));
            }
        }
        column(body).gap(0)
    }
}
