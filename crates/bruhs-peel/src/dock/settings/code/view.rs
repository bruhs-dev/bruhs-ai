use super::*;
use crate::dock::settings::voice::{
    card, section, stacked_lines, style, style_at, tinted, title_lines, unnamed, wrapped, Style,
};
use bruhs_ui::controls::{ButtonStyle, Controls, SWITCH_WIDTH};
use peel::{editor, input, Item, Rgb, Rows, TextStyle};

mod project;
mod roles;
mod worktrees;

pub(super) const AUTO_PULL: Key = "settings-auto-pull";
pub(super) const CREDITS: Key = "settings-delivery-credits";
pub(super) const GUIDES: Key = "settings-review-guides";
pub(super) const TEMPLATES: Key = "settings-delivery-templates";
pub(super) const MERGE: Key = "settings-delivery-merge";
pub(super) const STYLE: Key = "settings-writing-style";
pub(super) const OPTIONS: Key = "settings-code-options";
pub(super) const ADVANCED: Key = "settings-writer-advanced";
pub(super) const DELIVERY: Key = "retry-delivery-prefs";
pub(super) const CHOOSE_FOLDER: Key = "settings-browse-worktree-location";
pub(super) const START_FOLDER: Key = "settings-project-start-folder";
pub(super) const ADD_PROJECT: Key = "settings-add-project";
pub(super) const INSTRUCTIONS: Key = "settings-writer-instructions";
pub(super) const RESET_STYLE: Key = "reset-writing-style";
pub(super) const COPY_FOLDER: Key = "copy-worktree-location";
pub(super) const PROJECT_LIST: Key = "settings-project-list";
const INSTRUCTIONS_DOCUMENT: u64 = 1;
const EDITOR_HEIGHT: u16 = 96;
const EDITOR_INSET: u16 = 16;
const PROJECT_ROW: u16 = 52;
const ICON_BUTTON: u16 = 24;
const TITLE_GAP: u16 = 4;
pub(in crate::dock::settings) const CONTENT: u16 = 672;
const GAP: u16 = 32;
pub(in crate::dock::settings) const LINE: u16 = 20;
const TEXT_GAP: u16 = 4;
pub(in crate::dock::settings) const ROW_PADDING: u16 = 12;
const TEXT_INSET: u16 = 13;
pub(in crate::dock::settings) const ROW_INSET: u16 = 15;
const SECTION_GAP: u16 = 24;
const MIN_ROW: u16 = 44;
const SCOPED_TITLE: u16 = 28;
pub(in crate::dock::settings) const CONTROL_WIDTH: u16 = 320;
const STACK_GAP: u16 = 12;
const SWITCH_HEIGHT: u16 = 20;
const FIELD_HEIGHT: u16 = 32;
pub(in crate::dock::settings) const SELECT_HEIGHT: u16 = 32;
const SELECT_INSET: u16 = 10;
const FOLDER_INSET: u16 = 8;
const SELECT_TEXT: u16 = 14;
const ICON: u16 = 16;
pub(in crate::dock::settings) const SMALL: u16 = 28;
const FOLDER_WIDTH: u16 = 400;
pub(in crate::dock::settings) const OPTION_HEIGHT: u16 = 30;
pub(in crate::dock::settings) const DISCLOSURE: u16 = 40;
const STATUS_LINE: u16 = 21;
const CHAR_TENTHS: u16 = 81;
const STATUS_TENTHS: u16 = 87;

pub(super) fn select_key(select: Select) -> Key {
    match select {
        Select::Merge => MERGE,
        Select::Style => STYLE,
    }
}

fn select_name(select: Select) -> &'static str {
    match select {
        Select::Merge => "Preferred merge method",
        Select::Style => "Writing style",
    }
}

fn lines(value: &str, width: u16) -> u16 {
    wrapped(value, width.saturating_sub(2) * 10 / CHAR_TENTHS)
}

pub(in crate::dock::settings) fn text(
    key: Key,
    value: &str,
    style: TextStyle,
    lines: u16,
) -> View<Action> {
    label(key, value)
        .control_style(ControlStyle {
            text: style,
            wrap_label: lines > 1,
            line_height: Some(f64::from(LINE)),
            ..Default::default()
        })
        .height(LINE * lines.max(1))
}

pub(in crate::dock::settings) fn vcenter(
    view: View<Action>,
    height: u16,
    outer: u16,
) -> View<Action> {
    column([
        spacer().exact_height(f64::from(outer.saturating_sub(height)) / 2.),
        view.height(height),
    ])
    .gap(0)
    .height(outer)
}

pub(in crate::dock::settings) struct Setting<'a> {
    keys: (Key, Key),
    title: &'a str,
    description: &'a str,
    title_line: u16,
    reset: Option<View<Action>>,
}

impl<'a> Setting<'a> {
    pub(in crate::dock::settings) fn new(
        keys: (Key, Key),
        title: &'a str,
        description: &'a str,
    ) -> Self {
        Self {
            keys,
            title,
            description,
            title_line: LINE,
            reset: None,
        }
    }

    fn scoped(mut self) -> Self {
        self.title_line = SCOPED_TITLE;
        self
    }

    pub(in crate::dock::settings) fn reset(mut self, button: Option<View<Action>>) -> Self {
        if button.is_some() {
            self.title_line = SCOPED_TITLE;
        }
        self.reset = button;
        self
    }

    pub(in crate::dock::settings) fn view(
        self,
        control: Option<View<Action>>,
        (width, height): (u16, u16),
        s: &Style,
    ) -> (View<Action>, u16) {
        let text_width = s.stacked.unwrap_or(s.inline_width + 2 - GAP - width);
        let described = if self.keys.1 == "settings-project-folder" {
            let per_line = usize::from((text_width * 10 / CHAR_TENTHS).max(1));
            let wrapped = self.description.chars().count().div_ceil(per_line);
            u16::try_from(wrapped.min(32))
                .expect("bounded folder text")
                .max(lines(self.description, text_width).min(32))
        } else if let Some(content) = s.stacked {
            stacked_lines(self.description, content)
        } else {
            lines(self.description, text_width)
        };
        let titled = if self.reset.is_some() {
            1
        } else {
            s.stacked.map_or_else(
                || lines(self.title, text_width).max(1),
                |_| title_lines(self.title, s),
            )
        };
        let title_line = self.title_line + LINE * (titled - 1);
        let text_height = title_line
            + if described > 0 {
                TEXT_GAP + LINE * described
            } else {
                0
            };
        let inner = text_height.max(height);
        let drawn = if width == SWITCH_WIDTH {
            text_height.max(SWITCH_HEIGHT)
        } else {
            inner
        };
        let title = text(self.keys.0, self.title, s.title, titled);
        let title = match self.reset {
            Some(reset) => row([
                vcenter(
                    title.width(text_width_of(self.title)),
                    LINE,
                    self.title_line,
                ),
                spacer().width(TITLE_GAP),
                vcenter(reset.width(ICON_BUTTON), ICON_BUTTON, self.title_line),
                spacer(),
            ])
            .gap(0)
            .height(self.title_line),
            None => vcenter(title, LINE * titled, title_line),
        };
        let mut left = vec![title];
        if described > 0 {
            left.push(spacer().height(TEXT_GAP));
            left.push(text(self.keys.1, self.description, s.muted, described));
        }
        if let Some(content) = s.stacked {
            let heading = row([
                spacer().width(TEXT_INSET),
                column(left).gap(0),
                spacer().width(ROW_INSET + 2),
            ])
            .gap(0)
            .height(text_height);
            let Some(control) = control else {
                let height = text_height + 2 * ROW_PADDING;
                return (heading.padding_xy(0, ROW_PADDING).height(height), height);
            };
            let slack = if width == SWITCH_WIDTH {
                (height - SWITCH_HEIGHT) / 2
            } else {
                0
            };
            let below = height + STACK_GAP - slack;
            let total = text_height + below + 2 * ROW_PADDING - slack;
            return (
                column([
                    spacer().height(ROW_PADDING),
                    heading,
                    spacer().height(STACK_GAP - slack),
                    row([
                        spacer().width(if height <= STATUS_LINE {
                            TEXT_INSET
                        } else {
                            ROW_INSET
                        }),
                        control.width(width.min(content)).height(height),
                        spacer(),
                    ])
                    .gap(0)
                    .height(height),
                    spacer().height(ROW_PADDING - slack),
                ])
                .gap(0)
                .height(total),
                total,
            );
        }
        let mut parts = vec![
            spacer().width(TEXT_INSET),
            vcenter(column(left).gap(0), text_height, inner),
            spacer().width(GAP),
        ];
        if let Some(control) = control {
            parts.push(vcenter(control, height, inner).width(width));
        }
        parts.push(spacer().width(ROW_INSET));
        let height = (drawn + 2 * ROW_PADDING).max(MIN_ROW);
        (
            row(parts)
                .gap(0)
                .padding_xy(0, (height - inner) / 2)
                .height(height),
            height,
        )
    }
}

fn copied_ink() -> Rgb {
    Rgb::from_hex(if appearance::theme().dark {
        bruhs_ui::tokens::PANDAN_400_DARK
    } else {
        0x286924
    })
}

fn text_width_of(value: &str) -> u16 {
    8 * u16::try_from(value.chars().count()).unwrap_or(1) + 2
}

fn switch(key: Key, name: &str, on: bool, action: Action, s: &Style) -> View<Action> {
    switch_with(key, name, (on, true), action, s)
}

pub(in crate::dock::settings) fn switch_with(
    key: Key,
    name: &str,
    (on, enabled): (bool, bool),
    action: Action,
    s: &Style,
) -> View<Action> {
    appearance::controls().switch(key, name, (on, enabled), action, s.fill, s.field)
}

pub(in crate::dock::settings) fn icon_button(
    key: Key,
    (name, icon): (&str, &'static str),
    ink: Rgb,
    action: Action,
) -> View<Action> {
    icon_button_sized(key, (name, icon), (ink, 14), action)
}

pub(in crate::dock::settings) fn icon_button_sized(
    key: Key,
    (name, icon): (&str, &'static str),
    (ink, size): (Rgb, u16),
    action: Action,
) -> View<Action> {
    button(key, name, action)
        .control_style(ControlStyle {
            svg: Some(tinted(icon, ink)),
            preserve_svg_color: true,
            svg_size: Some(size),
            icon_only: true,
            radius: 6,
            accessibility_label: Some(name.to_owned()),
            ..Default::default()
        })
        .width(ICON_BUTTON)
        .height(ICON_BUTTON)
}

fn status(key: Key, value: &str, s: &Style) -> (View<Action>, u16) {
    let count = u16::try_from(value.chars().count()).unwrap_or(1);
    let width = (STATUS_TENTHS * count).div_ceil(10) + 2;
    let style = TextStyle {
        size: SELECT_TEXT,
        ..s.muted
    };
    let line = label(key, value).control_style(ControlStyle {
        text: style,
        line_height: Some(f64::from(STATUS_LINE)),
        ..Default::default()
    });
    (line.height(STATUS_LINE).width(width), width)
}

fn select(select: Select, caption: &str, s: &Style) -> View<Action> {
    let prose = appearance::prose();
    let name = select_name(select);
    let control = button(select_key(select), caption, change(Change::Choose(select)))
        .control_style(ControlStyle {
            text: TextStyle {
                font: prose.code,
                size: SELECT_TEXT,
                foreground: s.text.foreground,
                ..prose.body
            },
            leading: true,
            text_padding: Some((SELECT_INSET, 0)),
            accessory: Some((tinted(icons::CHEVRON_DOWN, s.icon), ICON)),
            preserve_svg_color: true,
            accessibility_label: Some(format!("{name}, {caption}")),
            ..Default::default()
        });
    column([control.background(s.field).corner_radius(7)])
        .gap(0)
        .padding(1)
        .background(s.field_ring)
        .corner_radius(8)
        .height(SELECT_HEIGHT)
}

fn field(
    key: Key,
    (placeholder, name): (&str, &str),
    value: &str,
    change: fn(String) -> Action,
    s: &Style,
) -> View<Action> {
    input(key, placeholder, value, change).control_style(ControlStyle {
        fill: Some(s.field),
        border: Some(s.field_ring),
        radius: 8,
        text: TextStyle {
            font: appearance::prose().code,
            size: SELECT_TEXT,
            ..s.text
        },
        placeholder: s.muted.foreground,
        text_padding: Some((appearance::FIELD_TEXT_INSET, FIELD_HEIGHT / 2)),
        accessibility_label: Some(name.to_owned()),
        ..Default::default()
    })
}

fn disclosure(open: bool, s: &Style) -> (View<Action>, u16) {
    let state = if open { "expanded" } else { "collapsed" };
    let name = format!("Advanced commit and pull request settings, {state}");
    parts::disclosure(
        (ADVANCED, "Advanced"),
        (open, &name),
        change(Change::Advanced),
        s,
    )
}

pub(in crate::dock::settings) fn page(parts: Vec<(View<Action>, f64)>) -> View<Action> {
    column(parts.into_iter().map(|(view, h)| view.exact_height(h))).gap(SECTION_GAP)
}

impl Sidebar {
    pub(in crate::dock::settings) fn code_page(&self, page: Page, width: f64) -> View<Action> {
        let s = if self.dock.settings.project.is_some() {
            style()
        } else {
            style_at(width)
        };
        match page {
            Page::Projects => self.projects_page(&s, width),
            Page::SourceControl => self.source_page(&s),
            Page::Worktrees => self.worktrees_page(&s),
        }
    }

    fn projects_page(&self, s: &Style, width: f64) -> View<Action> {
        if let Some(detail) = self.dock.settings.project.as_deref() {
            return self.checkout_page(detail, s, width);
        }
        let rows = if self.projects.is_empty() {
            let title = "Add project";
            let width = Controls::small_width(title, false);
            let add = appearance::controls()
                .small_button(
                    ADD_PROJECT,
                    title,
                    None,
                    change(Change::AddProject),
                    ButtonStyle::Primary,
                    s.fill,
                )
                .enabled(self.can_choose_project());
            vec![Setting::new(
                ("settings-projects-empty", "settings-projects-empty-detail"),
                "No projects",
                "",
            )
            .view(Some(add), (width, SMALL), s)]
        } else {
            let rows = Rows::new((0u64..).zip(&self.projects).map(|(id, project)| {
                let item =
                    Item::new(id, self.checkout_label(project)).detail(project.path.as_str());
                if cfg!(target_os = "macos") {
                    if let Some(mark) = self.project_marks.folder(&project.path) {
                        return item.detail_mark(mark, None);
                    }
                }
                item
            }))
            .expect("one row per project")
            .with_cells(PROJECT_ROW, project::project_row);
            let count = u16::try_from(self.projects.len()).unwrap_or(u16::MAX);
            let height = PROJECT_ROW.saturating_mul(count);
            vec![(
                list_box(PROJECT_LIST, "Projects", rows, |id| {
                    projects::action(projects::Event::Open(id))
                })
                .without_default_selection()
                .height(height)
                .padding_xy(0, 0),
                height,
            )]
        };
        let folder = field(
            START_FOLDER,
            ("~/", "Default project folder"),
            &self.dock.code.prefs.project_start_folder,
            |value| change(Change::StartFolder(value)),
            s,
        );
        let mut options = vec![Setting::new(
            (
                "settings-project-start-title",
                "settings-project-start-detail",
            ),
            "Default project folder",
            "",
        )
        .view(Some(folder), (CONTROL_WIDTH, FIELD_HEIGHT), s)];
        if cfg!(target_os = "macos") {
            let title = "Group clones by host and owner";
            options.push(
                Setting::new(("settings-clone-title", "settings-clone-detail"), title, "").view(
                    Some(switch(
                        "settings-clone-host-folders",
                        title,
                        self.dock.code.prefs.clone_host_folders,
                        change(Change::GroupClones),
                        s,
                    )),
                    (SWITCH_WIDTH, SWITCH_WIDTH),
                    s,
                ),
            );
        }
        let new_projects = card(options, s);
        page(vec![
            unnamed(card(rows, s)),
            section("settings-new-projects", "New projects", new_projects, s),
        ])
    }

    fn source_page(&self, s: &Style) -> View<Action> {
        let code = &self.dock.code;
        let state = &code.delivery;
        let pull = code.prefs.auto_pull;
        let checkout = card(
            vec![Setting::new(
                ("settings-auto-pull-title", "settings-auto-pull-detail"),
                "Keep checkout up to date",
                "Fast-forward clean default checkouts after fetching.",
            )
            .scoped()
            .view(
                Some(switch(
                    AUTO_PULL,
                    "Keep checkout up to date",
                    pull,
                    change(Change::AutoPull),
                    s,
                )),
                (SWITCH_WIDTH, SWITCH_WIDTH),
                s,
            )],
            s,
        );
        let waiting = if state.saving {
            "Saving…"
        } else if state.error.is_some() {
            "Unavailable"
        } else {
            "Loading…"
        };
        let ready = state.value.as_ref().filter(|_| !state.saving);
        let loaded = state.value.as_ref();
        let toggle = |key, name: &str, on: Option<(bool, bool)>, action: Change| match on {
            Some(on) => (
                Some(switch_with(key, name, on, change(action), s)),
                (SWITCH_WIDTH, SWITCH_WIDTH),
            ),
            None => {
                let (view, width) = status(key, waiting, s);
                (Some(view), (width, STATUS_LINE))
            }
        };
        let chooser = |select: Select| {
            let shown = match select {
                Select::Merge => ready,
                Select::Style => loaded,
            };
            match shown.and(code.selected(select)) {
                Some(id) => {
                    let caption = Code::options(select)
                        .get(usize::try_from(id).unwrap_or(usize::MAX))
                        .copied()
                        .unwrap_or_default();
                    (
                        Some(self::select(select, caption, s)),
                        (CONTROL_WIDTH, SELECT_HEIGHT),
                    )
                }
                None => {
                    let (view, width) = status(select_key(select), waiting, s);
                    (Some(view), (width, STATUS_LINE))
                }
            }
        };
        let options = |select: Select| {
            let names = Code::options(select);
            let rows = Rows::new((0u64..).zip(names).map(|(id, name)| Item::new(id, *name)))
                .expect("distinct code choices");
            let count = u16::try_from(names.len()).unwrap_or_default();
            let height = OPTION_HEIGHT * count + 2;
            let mut list = list_box(OPTIONS, select_name(select), rows, |id| {
                change(Change::Pick(id))
            })
            .wrap_navigation()
            .width(CONTROL_WIDTH)
            .height(height);
            if let Some(id) = code.selected(select) {
                list = list.initial_selection(id).active_row(id);
            }
            (
                if s.stacked.is_some() {
                    row([spacer().width(ROW_INSET), list, spacer()])
                } else {
                    row([spacer(), list, spacer().width(ROW_INSET + 1)])
                }
                .gap(0)
                .height(height + ROW_PADDING),
                height + ROW_PADDING,
            )
        };
        const CREDITS_TITLE: &str = "Omit agent credits from merge messages";
        let (control, size) = toggle(
            CREDITS,
            CREDITS_TITLE,
            ready.map(|v| (v.remove_agent_credits, true)),
            Change::Credits,
        );
        let mut merging = vec![Setting::new(
            ("settings-credits-title", "settings-credits-detail"),
            CREDITS_TITLE,
            "Removes coding agents' co-author trailers and attribution lines from merge and squash messages. Rebase merges keep each commit as written.",
        )
        .view(control, size, s)];
        let (control, size) = chooser(Select::Merge);
        merging.push(
            Setting::new(
                ("settings-merge-title", "settings-merge-detail"),
                "Preferred merge method",
                "Choose the default for the delivery form. You can change it before merging.",
            )
            .view(control, size, s),
        );
        if code.choosing == Some(Select::Merge) {
            merging.push(options(Select::Merge));
        }
        if state.error.is_some() || state.retrying {
            let error = state.error.as_deref().unwrap_or("Loading…");
            let retry = appearance::controls().small_button(
                DELIVERY,
                "Retry",
                None,
                change(Change::Retry),
                ButtonStyle::Outline,
                s.fill,
            );
            merging.push(
                Setting::new(
                    ("settings-delivery-host", "settings-delivery-error"),
                    "Delivery host",
                    error,
                )
                .view(
                    Some(retry),
                    (Controls::small_width("Retry", false), SMALL),
                    s,
                ),
            );
        }
        let (control, size) = chooser(Select::Style);
        let reset = code.resettable_style().then(|| {
            icon_button(
                RESET_STYLE,
                ("Reset writing style", icons::ROTATE_CCW),
                s.icon,
                change(Change::ResetStyle),
            )
        });
        let (style_row, style_height) = Setting::new(
            ("settings-style-title", "settings-style-detail"),
            "Writing style",
            "",
        )
        .reset(reset)
        .view(control, size, s);
        let mut writing = vec![(style_row, style_height)];
        if code.choosing == Some(Select::Style) {
            writing.push(options(Select::Style));
        }
        if loaded.is_some_and(|v| v.writing_style == WritingStyle::Custom) {
            let field = editor(
                INSTRUCTIONS,
                "Writing style for commit messages and pull requests",
                INSTRUCTIONS_DOCUMENT,
                code.instructions(),
                |value| change(Change::Instructions(value)),
            )
            .control_style(ControlStyle {
                fill: Some(s.field),
                border: Some(s.field_ring),
                radius: 8,
                text: s.text,
                text_padding: Some((10, 8)),
                accessibility_label: Some(
                    "Writing style for commit messages and pull requests".to_owned(),
                ),
                ..Default::default()
            })
            .height(EDITOR_HEIGHT);
            let last = writing.len() - 1;
            let (above, height) = writing.remove(last);
            writing.push((
                column([
                    above.height(height),
                    row([
                        spacer().width(EDITOR_INSET),
                        field,
                        spacer().width(EDITOR_INSET),
                    ])
                    .gap(0)
                    .height(EDITOR_HEIGHT),
                    spacer().height(ROW_PADDING),
                ])
                .gap(0),
                height + EDITOR_HEIGHT + ROW_PADDING,
            ));
        }
        const GUIDES_TITLE: &str = "Review guides";
        let (control, size) = toggle(
            GUIDES,
            GUIDES_TITLE,
            loaded.map(|v| (v.review_guides_enabled, !state.saving)),
            Change::Guides,
        );
        writing.push(
            Setting::new(
                ("settings-guides-title", "settings-guides-detail"),
                GUIDES_TITLE,
                "Show an AI walkthrough in the Guide tab of each pull request. This feature is in beta.",
            )
            .view(control, size, s),
        );
        writing.push(disclosure(code.advanced, s));
        if code.advanced {
            const TEMPLATES_TITLE: &str = "Use the repository template for pull request drafts";
            let (control, size) = toggle(
                TEMPLATES,
                TEMPLATES_TITLE,
                loaded.map(|v| (v.follow_templates, !state.saving)),
                Change::Templates,
            );
            writing.push(
                Setting::new(
                    ("settings-templates-title", "settings-templates-detail"),
                    TEMPLATES_TITLE,
                    "When drafting a description, Bruhs looks for a committed template in the current checkout.",
                )
                .view(control, size, s),
            );
        }
        page(vec![
            unnamed(checkout),
            section("settings-merging", "Merging", card(merging, s), s),
            section(
                "settings-git-writing",
                "Git writing and review",
                card(writing, s),
                s,
            ),
        ])
    }

    fn worktrees_page(&self, s: &Style) -> View<Action> {
        let folder = &self.dock.code.folder;
        let caption = folder.path.as_ref().map_or_else(
            || {
                if folder.busy {
                    "Loading…"
                } else {
                    "Choose folder"
                }
                .to_owned()
            },
            |p| p.display().to_string(),
        );
        let ready = peel::FOLDER_PICKER && !folder.busy;
        let folder_ink = if ready {
            s.icon
        } else {
            appearance::overlay(s.fill, s.icon, 50)
        };
        let choose = button(
            CHOOSE_FOLDER,
            caption.as_str(),
            change(Change::ChooseFolder),
        )
        .control_style(ControlStyle {
            text: TextStyle {
                foreground: s.text.foreground,
                ..appearance::small_action()
            },
            leading: true,
            text_padding: Some((FOLDER_INSET, 0)),
            accessory: Some((tinted(icons::FOLDER, folder_ink), ICON)),
            preserve_svg_color: true,
            accessibility_label: Some(format!("Choose worktree folder, {caption}")),
            ..Default::default()
        })
        .enabled(ready);
        let browse = column([choose.background(s.fill).corner_radius(7)])
            .gap(0)
            .padding(1)
            .background(if ready {
                s.field_ring
            } else {
                appearance::overlay(s.fill, s.field_ring, 60)
            })
            .corner_radius(8)
            .height(SMALL);
        let control = match &folder.path {
            Some(_) => {
                let (name, icon, ink) = match folder.copied {
                    Some(true) => ("Copied worktree path", icons::CHECK, copied_ink()),
                    _ => ("Copy worktree path", icons::COPY, s.icon),
                };
                row([
                    browse,
                    spacer().width(TITLE_GAP),
                    vcenter(
                        icon_button(COPY_FOLDER, (name, icon), ink, change(Change::CopyFolder)),
                        ICON_BUTTON,
                        SMALL,
                    )
                    .width(ICON_BUTTON),
                ])
                .gap(0)
                .height(SMALL)
            }
            None => browse,
        };
        let detail = if folder.copied == Some(false) {
            "Could not copy the worktree path."
        } else {
            folder.error.as_deref().unwrap_or_default()
        };
        let mut creation = Vec::new();
        if self.dock.code.worktree_page.scope.is_empty() {
            creation.push(
                Setting::new(
                    (
                        "settings-worktree-folder-title",
                        "settings-worktree-folder-error",
                    ),
                    "Worktree folder",
                    detail,
                )
                .view(Some(control), (FOLDER_WIDTH, SMALL), s),
            );
        }
        creation.extend(self.worktree_creation_rows(s));
        let mut parts: Vec<_> = self
            .worktree_scope_rows(s)
            .map(|rows| unnamed(card(rows, s)))
            .into_iter()
            .collect();
        parts.extend([
            section(
                "settings-worktree-creation",
                "Creation",
                card(creation, s),
                s,
            ),
            section(
                "settings-worktree-branches",
                "Branches",
                card(self.worktree_branch_rows(s), s),
                s,
            ),
            section(
                "settings-worktree-cleanup",
                "Cleanup",
                card(self.worktree_cleanup_rows(s), s),
                s,
            ),
        ]);
        page(parts)
    }
}
