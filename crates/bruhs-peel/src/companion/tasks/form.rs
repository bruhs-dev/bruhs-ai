use super::{action, style::Style, Action, Edit};
use crate::companion::phone::display;
use bruhs_models::{
    agent::PermissionMode,
    coordination::{Isolation, NewTask},
    mobile::tasks::Task,
};
use peel::{button, column, editor, heading, input, label, row, ControlStyle, Key, View};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct Form {
    title: String,
    path: String,
    model: String,
    prompt: String,
    document: u64,
    permission: PermissionMode,
    isolated: bool,
    base: String,
}

#[derive(Clone)]
pub enum Field {
    Title(String),
    Path(String),
    Model(String),
    Prompt(String),
    Permission(PermissionMode),
    Isolated(bool),
    Base(String),
}

fn change(field: Field) -> Action {
    action(Edit::Field(field))
}

impl Form {
    pub(super) fn new(first: Option<&Task>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            title: String::new(),
            path: first
                .map_or("", |task| task.project_path.as_str())
                .to_owned(),
            model: first
                .map_or("codex/default", |task| task.model.as_str())
                .to_owned(),
            prompt: String::new(),
            document: NEXT.fetch_add(1, Ordering::Relaxed),
            permission: PermissionMode::Default,
            isolated: true,
            base: "main".into(),
        }
    }

    pub(super) fn edit(&mut self, field: Field) {
        match field {
            Field::Title(value) => self.title = value,
            Field::Path(value) => self.path = value,
            Field::Model(value) => self.model = value,
            Field::Prompt(value) => self.prompt = value,
            Field::Permission(mode) => self.permission = mode,
            Field::Isolated(value) => self.isolated = value,
            Field::Base(value) => self.base = value,
        }
    }

    pub(super) fn task(&self) -> Result<NewTask, &'static str> {
        if self.isolated && self.base.trim().is_empty() {
            return Err("Enter a base branch for the new worktree.");
        }
        if [&self.title, &self.path, &self.model, &self.prompt]
            .iter()
            .any(|value| value.trim().is_empty())
        {
            return Err("Enter a title, host path, model and instructions.");
        }
        Ok(NewTask {
            title: self.title.trim().to_owned(),
            project_path: self.path.trim().to_owned(),
            model: self.model.trim().to_owned(),
            prompt: self.prompt.trim().to_owned(),
            effort: None,
            execution_timeout_seconds: None,
            permission_mode: self.permission,
            isolation: if self.isolated {
                Isolation::Worktree {
                    base_branch: self.base.trim().to_owned(),
                }
            } else {
                Isolation::Shared
            },
            spec_id: None,
        })
    }

    pub(super) fn view(&self, enabled: bool) -> View<Action> {
        self.styled_view(enabled, None)
    }

    pub(super) fn styled_view(&self, enabled: bool, style: Option<&Style>) -> View<Action> {
        let field_height = display(32).max(44);
        let caption_height = display(22).max(24);
        let caption = |key, name: &'static str| match style {
            None => heading(key, name),
            Some(s) => heading(key, name.to_uppercase()).control_style(ControlStyle {
                text: peel::TextStyle {
                    size: display(12).min(20),
                    ..s.muted
                },
                accessibility_label: Some(name.into()),
                ..Default::default()
            }),
        };
        let field = |key, name: &'static str, value: &str, edit: fn(String) -> Action| {
            if !enabled {
                return label(key, value);
            }
            let field = input(key, name, value, edit);
            let Some(s) = style else {
                return field;
            };
            let mut skin = s.field();
            let fill = skin.fill.unwrap_or(s.theme.surface);
            let radius = skin.radius;
            skin.border = None;
            skin.radius = 0;
            row([field.control_style(skin).fill_height()])
                .padding_xy(10, 0)
                .background(fill)
                .corner_radius(radius)
        };
        let choice = |key: Key, name: &'static str, group: Key, selected: bool, value| {
            let (mark, status) = if selected {
                ("◉", "selected")
            } else {
                ("◯", "not selected")
            };
            let mut text = style.map_or_else(Default::default, |s| s.body);
            if let Some(s) = style {
                text.size = text.size.min(24);
                if selected {
                    text.foreground = Some(s.accent);
                }
            }
            button(key, format!("{mark}  {name}"), change(value))
                .enabled(enabled)
                .toggled(selected)
                .focus_group(group)
                .control_style(ControlStyle {
                    text,
                    leading: true,
                    accessibility_label: Some(format!("{name}, radio button, {status}")),
                    ..Default::default()
                })
        };
        let mut parts = Vec::new();
        let mut height = 0;
        let mut add = |view: View<Action>, size: u16| {
            parts.push(view.height(size));
            height += size + 6;
        };
        if style.is_none() {
            add(caption("task-title-label", "Title"), caption_height);
        }
        add(
            field("task-title", "Title", &self.title, |text| {
                change(Field::Title(text))
            }),
            field_height,
        );
        add(
            caption("task-path-label", "Project path on host"),
            caption_height,
        );
        add(
            field("task-path", "Project path on host", &self.path, |text| {
                change(Field::Path(text))
            }),
            field_height,
        );
        add(caption("task-model-label", "Model"), caption_height);
        add(
            field("task-model", "Model", &self.model, |text| {
                change(Field::Model(text))
            }),
            field_height,
        );
        if style.is_none() {
            add(
                caption("task-prompt-label", "Task instructions"),
                caption_height,
            );
        }
        add(
            if enabled {
                let prompt = editor(
                    "task-prompt",
                    "Task instructions",
                    self.document,
                    &self.prompt,
                    |text| change(Field::Prompt(text)),
                );
                if let Some(s) = style {
                    prompt.control_style(s.field())
                } else {
                    prompt
                }
            } else {
                label("task-prompt", self.prompt.as_str()).control_style(ControlStyle {
                    wrap_label: true,
                    ..Default::default()
                })
            },
            if style.is_some() { field_height } else { 96 },
        );
        add(
            caption("task-permissions", "Permission mode"),
            caption_height,
        );
        for (key, name, mode) in [
            ("task-plan", "Plan", PermissionMode::Plan),
            ("task-ask", "Ask first", PermissionMode::Default),
            ("task-edits", "Accept edits", PermissionMode::AcceptEdits),
            (
                "task-full",
                "Full access",
                PermissionMode::BypassPermissions,
            ),
        ] {
            add(
                choice(
                    key,
                    name,
                    "task-modes",
                    self.permission == mode,
                    Field::Permission(mode),
                ),
                field_height,
            );
        }
        add(caption("task-folder", "Task folder"), caption_height);
        for (key, name, isolated) in [
            ("task-worktree", "New worktree", true),
            ("task-shared", "Current folder", false),
        ] {
            add(
                choice(
                    key,
                    name,
                    "task-locations",
                    self.isolated == isolated,
                    Field::Isolated(isolated),
                ),
                field_height,
            );
        }
        if self.isolated {
            add(caption("task-base-label", "Base branch"), caption_height);
            add(
                field("task-base", "Worktree base branch", &self.base, |text| {
                    change(Field::Base(text))
                }),
                field_height,
            );
        } else {
            add(
                label(
                    "task-folder-warning",
                    "Changes affect the current folder. Pause other edits before starting.",
                )
                .control_style(ControlStyle {
                    wrap_label: true,
                    cell_lines: Some(u8::MAX),
                    text: style.map_or_else(Default::default, |s| s.muted),
                    ..Default::default()
                }),
                display(74).max(if style.is_some() { display(20) * 6 } else { 0 }),
            );
        }
        if let Some(s) = style {
            parts.push(s.action(
                button("task-create", "Start on host", action(Edit::Create)).enabled(enabled),
                "Start on host",
                true,
                enabled,
                s.width,
            ));
            parts.push(s.action(
                button("task-cancel", "Cancel", action(Edit::Back)),
                "Cancel",
                false,
                true,
                s.width,
            ));
            return column(parts)
                .gap(10)
                .scroll_y_fit("task-form")
                .scroll_label("New task");
        }
        column([
            column(parts).gap(6).scroll_y("task-form", height),
            row([
                button("task-cancel", "Cancel", action(Edit::Back)).height(44),
                button("task-create", "Start on host", action(Edit::Create))
                    .enabled(enabled)
                    .height(44),
            ])
            .height(44)
            .gap(8),
        ])
        .gap(8)
        .padding_xy(12, 6)
    }
}

#[cfg(test)]
mod tests;
