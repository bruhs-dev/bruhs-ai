use super::*;
use crate::chat::placement::settings::{
    self as worktree, edit as worktree_edit, resettable, submodules, Choice, Days, Edit, Field,
    Section, CLEANUP_MODE_CHOICES, NAMING_CHOICES, SUBMODULE_CHOICES,
};
use bruhs_models::coordination::worktree::CleanupMode;
use bruhs_models::coordination::worktree::KeepWhen;
use bruhs_models::logic::run_place::branch_naming::Mode;

const RULES_DOCUMENT: u64 = 2;
const DAYS_FIELD: u16 = 56;
const STEP: u16 = 28;
const STEP_GAP: u16 = 8;
const DAYS_LABEL: u16 = 34;
const RULES_NAME: &str = "Rules for branch names";

fn choice_button(choice: Choice, caption: &str, s: &Style) -> View<Action> {
    let prose = appearance::prose();
    let name = choice.name();
    let control = button(choice.key(), caption, worktree_edit(Edit::Choose(choice))).control_style(
        ControlStyle {
            text: TextStyle {
                font: prose.code,
                size: SELECT_TEXT,
                foreground: s.text.foreground,
                ..prose.body
            },
            leading: true,
            text_padding: Some((SELECT_INSET, 0)),
            accessory: Some((tinted(icons::CHEVRON_DOWN, s.icon), ICON)),
            accessibility_label: Some(format!("{name}, {caption}")),
            ..Default::default()
        },
    );
    column([row([spacer().width(SELECT_INSET), control])
        .gap(0)
        .background(s.field)
        .corner_radius(7)])
    .gap(0)
    .padding(1)
    .background(s.field_ring)
    .corner_radius(8)
    .height(SELECT_HEIGHT)
}

fn advanced(section: Section, open: bool, s: &Style) -> (View<Action>, u16) {
    let (key, name) = match section {
        Section::Creation => (worktree::CREATION_ADVANCED, "Advanced creation settings"),
        Section::Cleanup => (worktree::CLEANUP_ADVANCED, "Advanced cleanup settings"),
    };
    let caret = if open {
        icons::CHEVRON_DOWN
    } else {
        icons::CHEVRON_RIGHT
    };
    let state = if open { "expanded" } else { "collapsed" };
    (
        button(key, "Advanced", worktree_edit(Edit::Advanced(section))).control_style(
            ControlStyle {
                text: s.title,
                leading: true,
                svg: Some(tinted(caret, s.icon)),
                preserve_svg_color: true,
                svg_size: Some(14),
                svg_spacing: 7,
                text_padding: Some((ROW_INSET + 2, 0)),
                accessibility_label: Some(format!("{name}, {state}")),
                ..Default::default()
            },
        ),
        DISCLOSURE,
    )
}

fn toggle(key: Key, name: &str, on: bool, edit: Edit, s: &Style) -> Option<View<Action>> {
    Some(switch(key, name, on, worktree_edit(edit), s))
}

fn reset(field: Field, show: bool, scoped: bool, s: &Style) -> Option<View<Action>> {
    let (key, name) = match field {
        Field::Mode => (worktree::RESET_MODE, "branch naming mode"),
        Field::Prefix => (worktree::RESET_PREFIX, "branch prefix"),
        Field::Rules => (worktree::RESET_RULES, "branch name rules"),
        Field::Remote => (worktree::RESET_REMOTE, "Start from remote"),
        Field::Submodules => (worktree::RESET_SUBMODULES, "Submodules"),
    };
    let label = match (field, scoped) {
        (Field::Remote, _) => format!("Reset {name}"),
        (Field::Submodules, _) => format!("Reset {name} to the inherited value"),
        (_, false) => format!("Restore the built-in {name}"),
        (_, true) => format!("Use the environment’s {name}"),
    };
    show.then(|| {
        icon_button(
            key,
            (&label, icons::ROTATE_CCW),
            s.icon,
            worktree_edit(Edit::Reset(field)),
        )
    })
}

fn step(rule: Days, delta: i32, s: &Style) -> View<Action> {
    let [_, _, decrease, increase] = rule.keys();
    let (key, sign, verb) = if delta < 0 {
        (decrease, "−", "Decrease")
    } else {
        (increase, "+", "Increase")
    };
    button(key, sign, worktree_edit(Edit::Step(rule, delta)))
        .control_style(ControlStyle {
            text: s.text,
            radius: 6,
            accessibility_label: Some(format!("{verb} {}", rule.label())),
            ..Default::default()
        })
        .width(STEP)
        .height(STEP)
}

fn options(choice: Choice, names: &[String], selected: u64) -> (View<Action>, u16) {
    let rows = Rows::new(
        (0u64..)
            .zip(names)
            .map(|(id, name)| Item::new(id, name.as_str())),
    )
    .expect("distinct worktree choices");
    let count = u16::try_from(names.len()).unwrap_or_default();
    let height = OPTION_HEIGHT * count + 2;
    let list = list_box(worktree::OPTIONS, choice.name(), rows, |id| {
        worktree_edit(Edit::Pick(id))
    })
    .wrap_navigation()
    .width(CONTROL_WIDTH)
    .height(height)
    .initial_selection(selected)
    .active_row(selected);
    (
        row([spacer(), list, spacer().width(ROW_INSET + 1)])
            .gap(0)
            .height(height + ROW_PADDING),
        height + ROW_PADDING,
    )
}

fn caption(labels: &[&'static str], selected: u64) -> &'static str {
    usize::try_from(selected)
        .ok()
        .and_then(|i| labels.get(i))
        .copied()
        .unwrap_or_default()
}

impl Sidebar {
    pub(super) fn worktree_creation_rows(&self, s: &Style) -> Vec<(View<Action>, u16)> {
        let settings = &self.scoped_worktrees();
        let project = self.worktree_project();
        let scoped = !self.dock.code.worktree_page.scope.is_empty();
        let page = &self.dock.code.worktree_page;
        const REMOTE: &str = "Start from remote";
        let mut rows = vec![Setting::new(
            (
                "settings-row-worktree-remote",
                "settings-row-worktree-remote-detail",
            ),
            REMOTE,
            "Branch from the latest upstream commit when available.",
        )
        .scoped()
        .reset(reset(
            Field::Remote,
            resettable(Field::Remote, &self.dock.code.worktrees, project),
            scoped,
            s,
        ))
        .view(
            toggle(
                worktree::REMOTE,
                REMOTE,
                settings.prefs.start_from_remote,
                Edit::Remote,
                s,
            ),
            (SWITCH_WIDTH, SWITCH_WIDTH),
            s,
        )];
        rows.push(advanced(Section::Creation, page.creation_advanced, s));
        if page.creation_advanced {
            let current = submodules(settings);
            let label = SUBMODULE_CHOICES
                .iter()
                .find(|(v, _)| *v == current)
                .map_or("Recursive", |(_, l)| *l);
            rows.push(
                Setting::new(
                    (
                        "settings-row-worktree-submodules",
                        "settings-row-worktree-submodules-detail",
                    ),
                    "Submodules",
                    "Git submodules to initialize in new worktrees.",
                )
                .scoped()
                .reset(reset(
                    Field::Submodules,
                    resettable(Field::Submodules, &self.dock.code.worktrees, project),
                    scoped,
                    s,
                ))
                .view(
                    Some(choice_button(Choice::Submodules, label, s)),
                    (CONTROL_WIDTH, SELECT_HEIGHT),
                    s,
                ),
            );
            self.push_options(&mut rows, Choice::Submodules);
        }
        rows
    }

    fn push_options(&self, rows: &mut Vec<(View<Action>, u16)>, choice: Choice) {
        let page = &self.dock.code.worktree_page;
        if page.choosing == Some(choice) {
            rows.push(options(
                choice,
                &self.worktree_labels(choice),
                self.worktree_selected(choice),
            ));
        }
    }

    pub(super) fn worktree_scope_rows(&self, s: &Style) -> Option<Vec<(View<Action>, u16)>> {
        if self.worktree_scopes().is_empty() {
            return None;
        }
        let labels = self.worktree_labels(Choice::Scope);
        let selected = self.worktree_selected(Choice::Scope);
        let caption = usize::try_from(selected)
            .ok()
            .and_then(|index| labels.get(index))
            .map_or("This environment", String::as_str);
        let mut rows = vec![Setting::new(
            (
                "settings-row-defaults-scope",
                "settings-row-defaults-scope-detail",
            ),
            Choice::Scope.name(),
            "",
        )
        .view(
            Some(choice_button(Choice::Scope, caption, s)),
            (CONTROL_WIDTH, SELECT_HEIGHT),
            s,
        )];
        self.push_options(&mut rows, Choice::Scope);
        Some(rows)
    }

    pub(super) fn worktree_branch_rows(&self, s: &Style) -> Vec<(View<Action>, u16)> {
        let settings = &self.scoped_worktrees();
        let project = self.worktree_project();
        let scoped = !self.dock.code.worktree_page.scope.is_empty();
        let environment = &self.dock.code.worktrees;
        let page = &self.dock.code.worktree_page;
        let naming = &settings.naming;
        let selected = Choice::Naming.selected(settings);
        let labels: Vec<_> = NAMING_CHOICES.iter().map(|(_, l)| *l).collect();
        let help = if naming.mode == Mode::Semantic {
            "The model chooses a prefix such as feat/, fix/ or refactor/."
        } else {
            ""
        };
        let mut rows = vec![Setting::new(
            (
                "settings-row-branch-naming",
                "settings-row-branch-naming-detail",
            ),
            "Branch naming",
            help,
        )
        .scoped()
        .reset(reset(
            Field::Mode,
            resettable(Field::Mode, environment, project),
            scoped,
            s,
        ))
        .view(
            Some(choice_button(Choice::Naming, caption(&labels, selected), s)),
            (CONTROL_WIDTH, SELECT_HEIGHT),
            s,
        )];
        self.push_options(&mut rows, Choice::Naming);
        match naming.mode {
            Mode::Static => {
                let prefix = field(
                    worktree::PREFIX,
                    ("No prefix", "Prefix"),
                    page.prefix(naming),
                    |value| worktree_edit(Edit::Prefix(value)),
                    s,
                )
                .on_submit(worktree_edit(Edit::CommitPrefix))
                .on_blur(worktree_edit(Edit::CommitPrefix));
                rows.push(
                    Setting::new(
                        (
                            "settings-row-branch-prefix",
                            "settings-row-branch-prefix-detail",
                        ),
                        "Prefix",
                        "",
                    )
                    .scoped()
                    .reset(reset(
                        Field::Prefix,
                        resettable(Field::Prefix, environment, project),
                        scoped,
                        s,
                    ))
                    .view(Some(prefix), (CONTROL_WIDTH, FIELD_HEIGHT), s),
                );
            }
            Mode::Custom => {
                let (heading, height) = Setting::new(
                    (
                        "settings-row-branch-instructions",
                        "settings-row-branch-instructions-detail",
                    ),
                    RULES_NAME,
                    "",
                )
                .scoped()
                .reset(reset(
                    Field::Rules,
                    resettable(Field::Rules, environment, project),
                    scoped,
                    s,
                ))
                .view(None, (0, 0), s);
                let rules = editor(
                    worktree::RULES,
                    "Example: issue key first, then a few words, like bnle-42-login-timeout",
                    RULES_DOCUMENT,
                    page.rules(naming),
                    |value| worktree_edit(Edit::Rules(value)),
                )
                .control_style(ControlStyle {
                    fill: Some(s.field),
                    border: Some(s.field_ring),
                    radius: 8,
                    text: s.text,
                    text_padding: Some((10, 8)),
                    accessibility_label: Some(RULES_NAME.to_owned()),
                    ..Default::default()
                })
                .height(EDITOR_HEIGHT);
                rows.push((
                    column([
                        heading.height(height),
                        row([
                            spacer().width(EDITOR_INSET),
                            rules,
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
            Mode::Semantic | Mode::ThreadId => {}
        }
        rows
    }

    fn days_row(&self, rule: Days, s: &Style) -> (View<Action>, u16) {
        let settings = &self.scoped_worktrees();
        let page = &self.dock.code.worktree_page;
        let value = rule.value(&settings.retention);
        let draft = page.days(rule);
        let enabled = value.is_some() || draft.is_some();
        let [switch_key, input_key, ..] = rule.keys();
        let label = rule.label();
        let unit = match rule {
            Days::Inactive => "settings-cleanup-inactive-unit",
            Days::Settled => "settings-cleanup-settled-unit",
        };
        let mut parts = Vec::new();
        let mut width = SWITCH_WIDTH;
        if enabled {
            let shown = draft.map_or_else(
                || value.unwrap_or(8).to_string(),
                std::borrow::ToOwned::to_owned,
            );
            let change: fn(String) -> Action = match rule {
                Days::Inactive => |text| worktree_edit(Edit::DaysText(Days::Inactive, text)),
                Days::Settled => |text| worktree_edit(Edit::DaysText(Days::Settled, text)),
            };
            let days = field(
                input_key,
                ("", &format!("{label} in days")),
                &shown,
                change,
                s,
            )
            .on_submit(worktree_edit(Edit::CommitDays(rule, true)))
            .on_blur(worktree_edit(Edit::CommitDays(rule, false)));
            parts.extend([
                step(rule, -1, s),
                spacer().width(STEP_GAP),
                vcenter(days.width(DAYS_FIELD), FIELD_HEIGHT, FIELD_HEIGHT),
                spacer().width(STEP_GAP),
                vcenter(
                    text(unit, "days", s.muted, 1).width(DAYS_LABEL),
                    LINE,
                    FIELD_HEIGHT,
                ),
                spacer().width(STEP_GAP),
                step(rule, 1, s),
                spacer().width(STEP_GAP),
            ]);
            width += STEP * 2 + DAYS_FIELD + DAYS_LABEL + STEP_GAP * 4;
        }
        parts.push(vcenter(
            switch(
                switch_key,
                label,
                enabled,
                worktree_edit(Edit::Days(rule)),
                s,
            ),
            SWITCH_WIDTH,
            FIELD_HEIGHT,
        ));
        let control = row(parts.into_iter().map(|part| part.height(FIELD_HEIGHT)))
            .gap(0)
            .height(FIELD_HEIGHT);
        let (keys, help) = match rule {
            Days::Inactive => (
                ("settings-row-cleanup-inactive", "settings-row-cleanup-inactive-detail"),
                "Remove the worktree or scratch folder after this many days without thread activity. Keep the conversation.",
            ),
            Days::Settled => (
                ("settings-row-cleanup-settled", "settings-row-cleanup-settled-detail"),
                "Wait this many days before removing the worktree or scratch folder. Set 0 to allow cleanup after the grace period.",
            ),
        };
        Setting::new(keys, label, help).view(Some(control), (width, FIELD_HEIGHT), s)
    }

    fn cleanup_mode_row(&self, s: &Style) -> ((View<Action>, u16), Option<CleanupMode>) {
        let mode = self
            .worktree_project()
            .and_then(crate::chat::placement::ProjectDefaults::mode);
        let help = match mode {
            None => "Changes to the environment’s cleanup rules also apply here.",
            Some(CleanupMode::Off) => "Bruhs skips automatic cleanup for this project.",
            Some(CleanupMode::Custom) => {
                "The rules below override the environment for this project."
            }
        };
        let caption = CLEANUP_MODE_CHOICES
            .iter()
            .find(|(value, _)| *value == mode)
            .map_or("Inherit", |(_, label)| *label);
        let row = Setting::new(
            (
                "settings-row-worktree-cleanup-mode",
                "settings-row-worktree-cleanup-mode-detail",
            ),
            Choice::CleanupMode.name(),
            help,
        )
        .view(
            Some(choice_button(Choice::CleanupMode, caption, s)),
            (CONTROL_WIDTH, SELECT_HEIGHT),
            s,
        );
        (row, mode)
    }

    pub(super) fn worktree_cleanup_rows(&self, s: &Style) -> Vec<(View<Action>, u16)> {
        let settings = &self.scoped_worktrees();
        let page = &self.dock.code.worktree_page;
        let mut scoped_rows = Vec::new();
        if !page.scope.is_empty() {
            let (row, mode) = self.cleanup_mode_row(s);
            scoped_rows.push(row);
            self.push_options(&mut scoped_rows, Choice::CleanupMode);
            if mode != Some(CleanupMode::Custom) {
                return scoped_rows;
            }
        }
        let status = self
            .live
            .as_ref()
            .and_then(|live| live.places.cleanup.status.as_deref());
        const DELETED: &str = "Clean up after thread deletion";
        const MERGED: &str = "Remove worktrees after their pull request merges";
        let mut rows = vec![
            Setting::new(
                ("settings-row-cleanup-deleted", "settings-row-cleanup-deleted-detail"),
                DELETED,
                status.unwrap_or(
                    "Remove the deleted thread’s unused worktree or scratch folder. Keep the Git branch.",
                ),
            )
            .view(
                toggle(worktree::DELETED, DELETED, settings.cleanup_deleted, Edit::Deleted, s),
                (SWITCH_WIDTH, SWITCH_WIDTH),
                s,
            ),
            Setting::new(
                ("settings-row-cleanup-merged", "settings-row-cleanup-merged-detail"),
                MERGED,
                "Remove the worktree after Bruhs confirms the merge and checks that the default branch includes the work.",
            )
            .view(
                toggle(worktree::MERGED, MERGED, settings.retention.merged, Edit::Merged, s),
                (SWITCH_WIDTH, SWITCH_WIDTH),
                s,
            ),
            self.days_row(Days::Inactive, s),
            advanced(Section::Cleanup, page.cleanup_advanced, s),
        ];
        scoped_rows.append(&mut rows);
        let mut rows = scoped_rows;
        if !page.cleanup_advanced {
            return rows;
        }
        const UNCHANGED: &str = "Remove worktrees with no unique commits";
        rows.push(self.days_row(Days::Settled, s));
        rows.push(
            Setting::new(
                ("settings-row-cleanup-unchanged", "settings-row-cleanup-unchanged-detail"),
                UNCHANGED,
                "For settled or archived threads, check that the default branch contains every commit on the worktree branch.",
            )
            .view(
                toggle(worktree::UNCHANGED, UNCHANGED, settings.retention.unchanged, Edit::Unchanged, s),
                (SWITCH_WIDTH, SWITCH_WIDTH),
                s,
            ),
        );
        let keep = settings.keep_when;
        let scratch = match keep {
            KeepWhen::TrackedChanges => "Scratch folders can be removed with their files.",
            _ => "Scratch folders are kept if they contain anything besides a top-level node_modules folder.",
        };
        let description = if page.scope.is_empty() {
            format!("{} {scratch}", keep.description())
        } else {
            keep.description().to_owned()
        };
        let labels = Choice::KeepWhen.labels();
        rows.push(
            Setting::new(
                (
                    "settings-row-worktree-keep-when",
                    "settings-row-worktree-keep-when-detail",
                ),
                Choice::KeepWhen.name(),
                &description,
            )
            .view(
                Some(choice_button(
                    Choice::KeepWhen,
                    caption(&labels, Choice::KeepWhen.selected(settings)),
                    s,
                )),
                (CONTROL_WIDTH, SELECT_HEIGHT),
                s,
            ),
        );
        self.push_options(&mut rows, Choice::KeepWhen);
        rows
    }
}
