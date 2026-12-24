use super::*;
use bruhs_models::logic::task_detail;
use bruhs_models::num::ToIntSaturating;
use bruhs_ui::controls::overlay;
use peel::{Rgb, TextStyle};
use std::cell::RefCell;

pub(super) const WIDTH: u16 = 384;
pub(super) const DOCKED_HEIGHT: f64 = 710.;
pub(super) const INLINE_PLANNING_HEIGHT: f64 = 896.;
pub(super) const SCROLLS: bool = cfg!(any(target_os = "macos", target_os = "ios"));
pub(super) const SCROLL: Key = "task-detail-scroll";

const PAD: u16 = 16;
pub(super) const SECTION_GAP: u16 = 16;
pub(super) const CONTENT: u16 = WIDTH - 2 - 2 * PAD;
const FIELD_GAP: u16 = 8;
const LABEL_HEIGHT: u16 = 20;
const CONTROL: u16 = 32;
const CHIP_HEIGHT: u16 = 28;
const CHIP_GAP: u16 = 6;
const DESCRIPTION_HEIGHT: u16 = 118;
const DESCRIPTION_LINE: f64 = 20.;
const PLANNING_GAP: u16 = 12;
const PLANNING_HEADING: u16 = 18;
const PLANNING_HEADING_DROP: u16 = if cfg!(target_os = "macos") { 0 } else { 2 };
const SMALL_CHAR_WIDTH: f64 = 12. * 1283. / 2000.;
const CHIP_INSET: u16 = 11;
const LABEL_INSET: u16 = if cfg!(target_os = "macos") { 0 } else { 3 };
const SELECT_INSET: u16 = 8;
const MARK_GAP: u16 = 2;
const SELECT_CHEVRON: &str = "\u{2304}";
const DUE_ICON_INSET: u16 = 11;
const DUE_TEXT_GAP: u16 = 6;
const GRID_GAP: u16 = 12;
const TEXT_INSET: u16 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fit {
    pub docked: bool,
    pub handoff: bool,
    pub inline_planning: bool,
}

pub(super) fn fit(scrolls: bool, wide: bool, height: f64, section: f64) -> Fit {
    let docked = wide && (scrolls || height >= DOCKED_HEIGHT);
    let handoff = docked && (scrolls || height >= DOCKED_HEIGHT + section);
    let below = if handoff { section } else { 0. };
    Fit {
        docked,
        handoff,
        inline_planning: docked && (scrolls || height >= INLINE_PLANNING_HEIGHT + below),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    Status,
    Priority,
}

impl Menu {
    pub(super) fn origin(self) -> Key {
        match self {
            Self::Status => "task-detail-status",
            Self::Priority => "task-detail-priority",
        }
    }
}

pub(super) struct OpenMenu {
    pub menu: Menu,
    pub anchor: Option<Rect>,
}

fn glyph_svg(status: Status, ink: Rgb) -> String {
    let Rgb(r, g, b) = ink;
    let color = format!("#{r:02x}{g:02x}{b:02x}");
    let shape = match status {
        Status::Backlog => format!(
            r#"<rect x="1.2" y="1.7" width="10.6" height="10.6" fill="none" stroke="{color}" stroke-width="0.8" stroke-dasharray="1.1 0.9"/>"#
        ),
        Status::Todo => format!(
            r#"<circle cx="7.7" cy="8" r="7.1" fill="none" stroke="{color}" stroke-width="1.1"/>"#
        ),
        Status::InProgress => format!(
            r#"<circle cx="6" cy="7" r="4.6" fill="none" stroke="{color}" stroke-width="0.9"/><path d="M6 2.4a4.6 4.6 0 0 0 0 9.2z" fill="{color}"/>"#
        ),
        Status::Done => format!(r#"<circle cx="3.7" cy="7" r="2.65" fill="{color}"/>"#),
        Status::Canceled => format!(
            r#"<circle cx="4.4" cy="7.5" r="3.1" fill="none" stroke="{color}" stroke-width="0.8"/><path d="M2.3 9.6L6.5 5.4" stroke="{color}" stroke-width="0.8"/>"#
        ),
    };
    let side = glyph_metrics(status).0;
    format!(
        r#"<svg width="{side}" height="{side}" viewBox="0 0 {side} {side}" xmlns="http://www.w3.org/2000/svg">{shape}</svg>"#
    )
}

fn glyph(status: Status, ink: Rgb) -> &'static [u8] {
    thread_local! {
        static GLYPHS: RefCell<Vec<(Status, Rgb, &'static [u8])>> = const { RefCell::new(Vec::new()) };
    }
    GLYPHS.with_borrow_mut(|cache| {
        if let Some(&(_, _, bytes)) = cache.iter().find(|(s, c, _)| *s == status && *c == ink) {
            return bytes;
        }
        let bytes: &'static [u8] =
            Box::leak(glyph_svg(status, ink).into_bytes().into_boxed_slice());
        cache.push((status, ink, bytes));
        bytes
    })
}

fn glyph_color(status: Status) -> Rgb {
    let palette = appearance::prose().palette;
    let dark = appearance::theme().dark;
    Rgb::from_hex(match status {
        Status::Backlog | Status::Canceled => palette.text[4],
        Status::Todo if dark => 0x5b9adf,
        Status::Todo => 0x225b96,
        Status::InProgress if dark => bruhs_ui::tokens::DURIAN_400_DARK,
        Status::InProgress => 0x7f5707,
        Status::Done if dark => bruhs_ui::tokens::PANDAN_400_DARK,
        Status::Done => 0x286924,
    })
}

fn glyph_text(status: Status) -> &'static str {
    match status {
        Status::Backlog => "⬚",
        Status::Todo => "◯",
        Status::InProgress => "◐",
        Status::Done => "●",
        Status::Canceled => "⊘",
    }
}

fn priority_text(priority: Priority) -> String {
    let mark = match priority {
        Priority::Urgent => "‼ ",
        Priority::High => "▲ ",
        Priority::Medium => "◆ ",
        Priority::Low => "▼ ",
        Priority::None => "",
    };
    format!("{mark}{}", priority.label())
}

fn glyph_metrics(status: Status) -> (u16, u16, f64) {
    match status {
        Status::Backlog => (14, 2, 18.1),
        Status::Todo => (16, 1, 19.2),
        Status::InProgress => (14, 2, 18.3),
        Status::Done => (12, 0, 14.2),
        Status::Canceled => (13, 0, 15.4),
    }
}

fn select_glyph_size(chip: u16) -> u16 {
    if cfg!(target_os = "macos") {
        (chip * 13 + 6) / 12
    } else {
        chip
    }
}

fn chip_width(status: Status, inset: u16) -> u16 {
    let chars = u32::try_from(status.label().chars().count()).unwrap_or(u32::MAX);
    let width =
        2. * f64::from(inset) + glyph_metrics(status).2 + SMALL_CHAR_WIDTH * f64::from(chars);
    width.ceil().to_u16_saturating()
}

struct Tones {
    surface: Rgb,
    ring: Rgb,
    chip: Rgb,
    field: Rgb,
    field_ring: Rgb,
    value: Rgb,
    select: Rgb,
    label: TextStyle,
}

fn tones() -> Tones {
    let theme = appearance::theme();
    let prose = appearance::prose();
    let ink = if theme.dark {
        Rgb(255, 255, 255)
    } else {
        Rgb(0, 0, 0)
    };
    let surface = theme.surface;
    let style = appearance::field_style(false, Some(surface));
    let field = style.fill.unwrap_or_else(|| overlay(surface, ink, 5));
    let value = style.text.foreground.unwrap_or(ink);
    let text = Rgb::from_hex(prose.palette.text[0]);
    Tones {
        surface,
        ring: overlay(surface, ink, 5),
        chip: Rgb::from_hex(prose.palette.surface[2]),
        field,
        field_ring: style.border.unwrap_or_else(|| overlay(field, ink, 10)),
        value,
        select: if value == text {
            Rgb::from_hex(prose.palette.text[1])
        } else {
            value
        },
        label: TextStyle {
            font: appearance::medium(),
            size: 13,
            foreground: Some(Rgb::from_hex(prose.palette.text[0])),
            ..theme.body
        },
    }
}

fn line(color: Rgb) -> View<Action> {
    spacer().height(1).background(color)
}

fn field_label(key: Key, text: &str, tones: &Tones) -> View<Action> {
    column([
        spacer().height(LABEL_INSET),
        label(key, text).control_style(ControlStyle {
            text: tones.label,
            line_height: cfg!(target_os = "macos").then_some(f64::from(LABEL_HEIGHT)),
            ..Default::default()
        }),
    ])
    .gap(0)
    .height(LABEL_HEIGHT)
}

fn inset(control: View<Action>) -> View<Action> {
    row([
        spacer().width(TEXT_INSET),
        control,
        spacer().width(TEXT_INSET),
    ])
    .gap(0)
}

fn field(label: View<Action>, control: View<Action>, height: u16) -> View<Action> {
    column([label, inset(control.height(height)).height(height)])
        .gap(FIELD_GAP)
        .height(LABEL_HEIGHT + FIELD_GAP + height)
}

fn grid(left: View<Action>, right: View<Action>, height: u16) -> View<Action> {
    row([left, right])
        .gap(GRID_GAP - 2 * TEXT_INSET)
        .height(height)
}

fn select(key: Key, value: String, name: &str, action: Action, tones: &Tones) -> View<Action> {
    select_marked(key, value, name, action, (None, tones))
}

fn select_marked(
    key: Key,
    value: String,
    name: &str,
    action: Action,
    (mark, tones): (Option<Status>, &Tones),
) -> View<Action> {
    let prose = appearance::prose();
    let control = button(key, value.as_str(), action).control_style(ControlStyle {
        text: TextStyle {
            font: prose.code,
            size: 13,
            foreground: Some(tones.select),
            ..prose.body
        },
        leading: true,
        text_padding: Some((SELECT_INSET, 0)),
        svg: mark.map(|status| glyph(status, tones.select)),
        preserve_svg_color: mark.is_some(),
        svg_size: mark.map(|status| select_glyph_size(glyph_metrics(status).0)),
        svg_spacing: mark.map_or(0, |status| glyph_metrics(status).1 + MARK_GAP),
        trailing_caption: Some((
            SELECT_CHEVRON.into(),
            TextStyle {
                font: prose.code,
                size: 13,
                foreground: Some(Rgb::from_hex(prose.palette.text[4])),
                ..prose.body
            },
        )),
        accessibility_label: Some(format!(
            "{name}, {}",
            value.trim_start_matches(|c: char| !c.is_alphanumeric())
        )),
        ..Default::default()
    });
    let control = if key == "task-dependencies" {
        planning::dependency_navigation(control)
    } else {
        control
    };
    framed(control, tones)
}

fn framed(content: View<Action>, tones: &Tones) -> View<Action> {
    column([content.background(tones.field).corner_radius(7)])
        .padding(1)
        .background(tones.field_ring)
        .corner_radius(8)
}

pub(super) fn due_field(trigger: Rect, panel: u16) -> Rect {
    let width = f64::from(panel.saturating_sub(2 + 2 * PAD + GRID_GAP) / 2);
    let x = trigger.x - f64::from(DUE_ICON_INSET);
    Rect {
        x,
        y: trigger.y + (trigger.height - f64::from(CONTROL)) / 2.,
        width,
        height: f64::from(CONTROL),
    }
}

fn edit_detail(change: details::Change) -> Action {
    edit(Edit::Detail(change))
}

impl Board {
    fn chips(&self, key: u64, current: Status, width: u16, padding: u16) -> View<Action> {
        let tones = tones();
        let prose = appearance::prose();
        let accent = Rgb::from_hex(prose.palette.accent[3]);
        let chip = |status: Status, width| {
            let active = status == current;
            let fill = if active {
                overlay(tones.surface, Rgb::from_hex(prose.palette.accent[4]), 24)
            } else {
                tones.chip
            };
            let (side, spacing, _) = glyph_metrics(status);
            let name = status.label();
            button(status_key(status), name, edit(Edit::Set(key, status)))
                .background(fill)
                .corner_radius(8)
                .width(width)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(prose.palette.text[1])),
                        ..appearance::small_action()
                    },
                    svg: Some(glyph(status, glyph_color(status))),
                    preserve_svg_color: true,
                    leading: true,
                    text_padding: Some((padding, 0)),
                    svg_size: Some(side),
                    svg_spacing: spacing,
                    border: Some(if active {
                        overlay(fill, accent, 30)
                    } else {
                        overlay(fill, Rgb(255, 255, 255), 5)
                    }),
                    radius: 8,
                    accessibility_label: Some(if active {
                        format!("Status, {name}, selected")
                    } else {
                        format!("Set status to {name}")
                    }),
                    ..Default::default()
                })
        };
        let rows = chip_rows(
            width,
            Status::all().iter().map(|&status| {
                let width = chip_width(status, padding);
                (width, chip(status, width))
            }),
        );
        let count = u16::try_from(rows.len()).unwrap_or(u16::MAX);
        let height = count * (CHIP_HEIGHT + CHIP_GAP) - CHIP_GAP;
        inset(column(rows).gap(CHIP_GAP).height(height)).height(height)
    }

    pub(super) fn panel(
        &self,
        key: u64,
        width: u16,
        handoff: Option<(View<Action>, u16)>,
    ) -> View<Action> {
        let task = &self.items[self.keys.index(key).expect("loaded task index")];
        let theme = appearance::theme();
        let prose = appearance::prose();
        let tones = tones();
        let (padding, chip_inset) = if cfg!(target_os = "macos") && !self.docked && width < 336 {
            (6, 5)
        } else {
            (PAD, CHIP_INSET)
        };
        let content = width.saturating_sub(2 + 2 * padding);
        let status = task.status();
        let priority = task.priority.parse().unwrap_or(Priority::None);
        let input_style = |multiline| {
            let mut style = appearance::field_style(multiline, Some(tones.surface));
            style.text.font = prose.code;
            style.text_padding = Some(if multiline {
                (11, 9)
            } else {
                (appearance::FIELD_TEXT_INSET, CONTROL / 2)
            });
            style.line_height = multiline.then_some(DESCRIPTION_LINE);
            style
        };
        let header = row([
            column([
                spacer().height(6),
                label("task-detail-heading", "Task").control_style(ControlStyle {
                    text: TextStyle {
                        font: appearance::medium(),
                        size: 14,
                        foreground: Some(Rgb::from_hex(prose.palette.text[0])),
                        ..theme.body
                    },
                    ..Default::default()
                }),
            ])
            .gap(0),
            self.reveal_button(key, status),
            button(
                "task-detail-close",
                "Close",
                edit_detail(details::Change::Close),
            )
            .width(if cfg!(target_os = "macos") { 28 } else { 60 })
            .height(28)
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(Rgb::from_hex(prose.palette.text[3])),
                    ..theme.body
                },
                svg: Some(appearance::icon(icons::CLOSE, "").bytes),
                svg_size: Some(14),
                icon_only: true,
                ..Default::default()
            }),
            spacer().width(TEXT_INSET),
        ])
        .gap(0)
        .padding_xy(padding - TEXT_INSET, 12)
        .height(52);
        let mut body = vec![self.chips(key, status, content, chip_inset)];
        body.push(field(
            field_label("task-detail-title-label", "Title", &tones),
            input("task-detail-title", "Task title", &task.title, |s| {
                edit_detail(details::Change::Title(s))
            })
            .control_style(input_style(false))
            .on_cancel(edit_detail(details::Change::Close)),
            CONTROL,
        ));
        if let Some(link) = self.source_button(task, key) {
            body.push(field(
                field_label("task-source-label", "Source", &tones),
                link,
                CONTROL,
            ));
        }
        if let Some((section, height)) = handoff {
            body.push(section.height(height));
        }
        body.push(field(
            field_label("task-detail-description-label", "Description", &tones),
            peel::editor(
                "task-body",
                "Task description",
                key,
                task.description.as_deref().unwrap_or_default(),
                |s| edit_detail(details::Change::Description(s)),
            )
            .control_style(input_style(true)),
            DESCRIPTION_HEIGHT,
        ));
        body.push(grid(
            field(
                field_label("task-detail-project-label", "Project", &tones),
                select(
                    Picker::Detail(key).origin(),
                    self.projects
                        .name(task.project_id.as_deref())
                        .unwrap_or("No project")
                        .to_owned(),
                    "Project",
                    edit(Edit::PickProject(Picker::Detail(key))),
                    &tones,
                ),
                CONTROL,
            ),
            field(
                field_label("task-detail-status-label", "Status", &tones),
                select_marked(
                    Menu::Status.origin(),
                    status.label().to_owned(),
                    "Status",
                    edit_detail(details::Change::Menu(Menu::Status)),
                    (Some(status), &tones),
                ),
                CONTROL,
            ),
            LABEL_HEIGHT + FIELD_GAP + CONTROL,
        ));
        body.push(grid(
            field(
                field_label("task-detail-priority-label", "Priority", &tones),
                select(
                    Menu::Priority.origin(),
                    priority_text(priority),
                    "Priority",
                    edit_detail(details::Change::Menu(Menu::Priority)),
                    &tones,
                ),
                CONTROL,
            ),
            field(
                field_label("task-detail-due-label", "Due date", &tones),
                self.due_field(key, task.due_date.as_deref(), &tones),
                CONTROL,
            ),
            LABEL_HEIGHT + FIELD_GAP + CONTROL,
        ));
        if self.inline_planning {
            let links = self.planning_links(key, task, content, PLANNING_GAP);
            body.push(planning(key, &task.planning, &tones, links));
        } else {
            body.push(
                inset(
                    column([line(tones.ring), self.planning_button()])
                        .gap(PLANNING_GAP)
                        .height(41),
                )
                .height(41),
            );
        }
        let delete = appearance::destructive(
            "task-delete",
            "Delete task",
            edit(Edit::Remove(Remove::Task(key))),
        )
        .height(28);
        let panel = column([
            header,
            line(tones.ring),
            column(body)
                .gap(SECTION_GAP)
                .padding_xy(padding - TEXT_INSET, PAD)
                .scroll_y_fit(SCROLL)
                .scroll_label("Task details"),
            line(tones.ring),
            column([delete]).padding_xy(padding, 12).height(52),
        ])
        .gap(0)
        .background(tones.surface);
        column([panel])
            .padding(1)
            .background(tones.ring)
            .width(width)
    }

    fn planning_button(&self) -> View<Action> {
        button(
            "task-planning",
            "Planning",
            edit_detail(details::Change::Plan(planning::Command::Show)),
        )
        .height(28)
    }

    fn due_field(&self, key: u64, due: Option<&str>, tones: &Tones) -> View<Action> {
        let prose = appearance::prose();
        let ink = tones.value;
        let mut style = appearance::field_style(false, Some(tones.surface));
        style.text.font = prose.code;
        style.border = None;
        style.placeholder = Some(ink);
        style.text_padding = Some((0, CONTROL / 2));
        style.accessibility_label = Some("Task due date".into());
        let trigger = button(
            due::Target::Detail(key).key(),
            "Task due date",
            edit(Edit::Date(due::Command::Open(due::Target::Detail(key)))),
        )
        .width(if cfg!(target_os = "macos") { 16 } else { 112 })
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: Some(ink),
                ..prose.body
            },
            svg: Some(appearance::icon(icons::CALENDAR, "").bytes),
            svg_size: Some(16),
            icon_only: true,
            ..Default::default()
        });
        let value = input(
            "task-detail-due",
            "Select date",
            due.unwrap_or_default(),
            |s| edit_detail(details::Change::Due(s)),
        )
        .plain_field()
        .control_style(style)
        .on_cancel(edit_detail(details::Change::Close));
        framed(
            row([
                spacer().width(DUE_ICON_INSET - 1),
                trigger,
                spacer().width(DUE_TEXT_GAP),
                value,
            ])
            .gap(0)
            .center_items(),
            tones,
        )
    }

    pub(super) fn menu_dialog(&self, open: &OpenMenu, bounds: Rect) -> Option<Dialog<Action>> {
        let task = self.items.get(self.keys.index(self.selected?)?)?;
        let (items, selected): (Vec<Item>, u64) = match open.menu {
            Menu::Status => {
                let current = task.status();
                let mut selected = 0;
                let items = (0u64..)
                    .zip(Status::all())
                    .map(|(i, s)| {
                        if *s == current {
                            selected = i;
                        }
                        Item::new(i, format!("{} {}", glyph_text(*s), s.label()))
                    })
                    .collect();
                (items, selected)
            }
            Menu::Priority => {
                let mut selected = 0;
                let items = (0u64..)
                    .zip(Priority::all())
                    .map(|(i, p)| {
                        if p.as_str() == task.priority {
                            selected = i;
                        }
                        Item::new(i, priority_text(*p))
                    })
                    .collect();
                (items, selected)
            }
        };
        let count = f64::from(u32::try_from(items.len()).unwrap_or(u32::MAX));
        let rows = Rows::new(items).expect("menu option indices");
        let name = match open.menu {
            Menu::Status => "Status",
            Menu::Priority => "Priority",
        };
        let anchor = open.anchor.unwrap_or(Rect {
            x: bounds.x + (bounds.width - 168.) / 2.,
            y: bounds.y + bounds.height / 3.,
            ..Default::default()
        });
        let width = anchor.width.max(120.);
        let height = 30. * count + 10.;
        let tones = tones();
        Some(Dialog {
            bounds: anchor.popover_below(bounds, (width, height), 4., 8.),
            body: column([column([list_box("task-detail-menu", name, rows, |i| {
                edit_detail(details::Change::Choose(i))
            })
            .active_row(selected)
            .initial_selection(selected)])
            .padding(4)
            .background(tones.chip)
            .corner_radius(7)])
            .padding(1)
            .background(overlay(tones.chip, Rgb(255, 255, 255), 15))
            .corner_radius(8),
            dismiss: edit_detail(details::Change::CloseMenu),
        })
    }
}

fn status_key(status: Status) -> Key {
    match status {
        Status::Backlog => "task-backlog",
        Status::Todo => "task-todo",
        Status::InProgress => "task-progress",
        Status::Done => "task-done",
        Status::Canceled => "task-cancel",
    }
}

fn planning(
    owner: u64,
    plan: &WorkItemPlanning,
    tones: &Tones,
    links: Option<(View<Action>, u16)>,
) -> View<Action> {
    let prose = appearance::prose();
    let estimate = plan.estimate_minutes.map_or_else(
        || "No estimate".into(),
        |minutes| format!("{minutes} minutes"),
    );
    let repeat = plan
        .recurrence
        .map_or("Does not repeat", bruhs_models::RecurrenceRule::label);
    let ghost = |key, title: &str, name: &str, cmd| {
        let chars = u32::try_from(title.chars().count()).unwrap_or(u32::MAX);
        button(key, title, edit_detail(details::Change::Plan(cmd)))
            .width(
                (f64::from(chars) * SMALL_CHAR_WIDTH + 18.)
                    .ceil()
                    .to_u16_saturating(),
            )
            .control_style(ControlStyle {
                text: TextStyle {
                    foreground: Some(Rgb::from_hex(prose.palette.text[0])),
                    ..appearance::small_action()
                },
                accessibility_label: Some(format!("{name}, {title}")),
                tab_moves_focus: true,
                ..Default::default()
            })
    };
    let text_field =
        |key, (name, example): (&str, &str), value: Option<&str>, change: fn(String) -> Action| {
            let mut style = appearance::field_style(false, Some(tones.surface));
            style.text.font = prose.code;
            style.text_padding = Some((appearance::FIELD_TEXT_INSET, CONTROL / 2));
            style.accessibility_label = Some(name.to_owned());
            input(key, example, value.unwrap_or_default(), change).control_style(style)
        };
    let heading = label("task-planning-label", "Planning").control_style(ControlStyle {
        text: TextStyle {
            font: appearance::medium(),
            size: 12,
            foreground: Some(Rgb::from_hex(prose.palette.text[1])),
            ..prose.body
        },
        line_height: cfg!(target_os = "macos").then_some(f64::from(PLANNING_HEADING)),
        ..Default::default()
    });
    let pair = LABEL_HEIGHT + FIELD_GAP + CONTROL;
    let dependencies = select(
        "task-dependencies",
        task_detail::ADD_DEPENDENCY_LABEL.into(),
        &format!("Dependencies ({})", plan.dependency_ids.len()),
        edit_detail(details::Change::Plan(planning::Command::Dependencies)),
        tones,
    );
    let dependencies = field(
        field_label("task-dependencies-label", "Dependencies", tones),
        dependencies,
        CONTROL,
    );
    let (dependencies, dependency_height) = if let Some((links, height)) = links {
        let gap = if plan.dependency_ids.is_empty() {
            PLANNING_GAP
        } else {
            FIELD_GAP
        };
        let total = pair + gap + height;
        (
            column([dependencies, inset(links).height(height)])
                .gap(gap)
                .height(total),
            total,
        )
    } else {
        (dependencies, pair)
    };
    column([
        inset(line(tones.ring)).height(1),
        column([
            spacer().height(PLANNING_HEADING_DROP),
            heading.height(PLANNING_HEADING - PLANNING_HEADING_DROP),
        ])
        .gap(0)
        .height(PLANNING_HEADING),
        inset(
            row([
                ghost(
                    "task-estimate",
                    &estimate,
                    "Cycle task estimate",
                    planning::Command::Estimate(owner),
                ),
                ghost(
                    "task-repeat",
                    repeat,
                    "Cycle task recurrence",
                    planning::Command::Repeat(owner),
                ),
                spacer(),
            ])
            .gap(8)
            .height(28),
        )
        .height(28),
        grid(
            field(
                field_label("task-cycle-label", "Cycle", tones),
                text_field(
                    "task-cycle",
                    ("Cycle", "e.g. 2026 W37"),
                    plan.cycle.as_deref(),
                    |s| edit_detail(details::Change::Plan(planning::Command::Cycle(s))),
                ),
                CONTROL,
            ),
            field(
                field_label("task-waiting-label", "Waiting on", tones),
                text_field(
                    "task-waiting-on",
                    ("Waiting on", "Person or condition"),
                    plan.waiting_on.as_deref(),
                    |s| edit_detail(details::Change::Plan(planning::Command::Waiting(s))),
                ),
                CONTROL,
            ),
            pair,
        ),
        dependencies,
    ])
    .gap(PLANNING_GAP)
    .height(1 + 18 + 28 + pair + dependency_height + 4 * PLANNING_GAP)
}

pub(super) fn chip_rows(
    width: u16,
    chips: impl IntoIterator<Item = (u16, View<Action>)>,
) -> Vec<View<Action>> {
    let mut rows = Vec::new();
    let mut current_row = Vec::new();
    let mut used = 0;
    for (w, chip) in chips {
        let needed = if current_row.is_empty() {
            w
        } else {
            used + CHIP_GAP + w
        };
        if !current_row.is_empty() && needed > width {
            current_row.push(spacer());
            rows.push(
                row(std::mem::take(&mut current_row))
                    .gap(CHIP_GAP)
                    .height(CHIP_HEIGHT),
            );
            used = w;
        } else {
            used = needed;
        }
        current_row.push(chip);
    }
    current_row.push(spacer());
    rows.push(row(current_row).gap(CHIP_GAP).height(CHIP_HEIGHT));

    rows
}
