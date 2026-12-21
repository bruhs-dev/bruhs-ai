use super::*;
use crate::chat::placement::{self, branches};
use std::path::Path;

#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub(super) environment: bool,
    pub(crate) open_in: bool,
    pub(crate) scripts: bool,
    pub(super) branch: bool,
    git_actions: bool,
    changes: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            environment: true,
            open_in: true,
            scripts: true,
            branch: true,
            git_actions: true,
            changes: true,
        }
    }
}

#[derive(Clone)]
pub(crate) enum Command {
    Environment(u64),
    Changes(u64),
    Branch(u64),
    Pick(u64),
    Dismiss,
}

pub(super) struct Picker {
    path: String,
    options: branches::Options,
}

fn action(command: Command) -> Action {
    Action::Details(Event::Checkout(command))
}

impl Picker {
    pub(super) fn dialog(&self, bounds: Rect) -> Dialog<Action> {
        let (body, height) = self
            .options
            .view("detail-branches", |id| action(Command::Pick(id)));
        let width = 200_f64.min((bounds.width - 16.).max(0.));
        let height = f64::from(height).min((bounds.height - 16.).max(0.));
        Dialog {
            bounds: Rect {
                x: (bounds.width - width - f64::from(RIGHT)).max(0.),
                y: (bounds.height - height - 8.).clamp(8., f64::from(TOOLBAR + TOP)),
                width,
                height,
            },
            body,
            dismiss: action(Command::Dismiss),
        }
    }
}

fn entry(
    key: peel::Key,
    icon: &'static str,
    title: &str,
    caption: Option<&str>,
    name: String,
    command: Command,
) -> View<Action> {
    let palette = appearance::prose().palette;
    let ink = peel::Rgb::from_hex(palette.text[0]);
    let muted = peel::TextStyle {
        foreground: Some(peel::Rgb::from_hex(palette.text[3])),
        ..appearance::small_label()
    };
    let title = match caption {
        Some(suffix) if !cfg!(target_os = "macos") => format!("{title}  {suffix}"),
        _ => title.to_owned(),
    };
    button(key, title, action(command))
        .height(30)
        .control_style(ControlStyle {
            text: peel::TextStyle {
                foreground: Some(ink),
                ..appearance::small_label()
            },
            svg: Some(appearance::icon(icon, "").bytes),
            svg_size: Some(14),
            svg_spacing: 6,
            text_padding: Some((8, 0)),
            trailing_caption: caption.map(|text| (text.to_owned(), muted)),
            accessibility_label: Some(name),
            leading: true,
            accessory: (key == "detail-branch")
                .then(|| (appearance::tinted_icon(icons::CHEVRON_DOWN, ink), 12)),
            radius: 4,
            ..Default::default()
        })
        .corner_radius(4)
        .hover_background(appearance::overlay(
            peel::Rgb::from_hex(palette.surface[2]),
            ink,
            10,
        ))
}

impl Sidebar {
    fn can_choose_workspace(&self) -> bool {
        let current = &self.threads[&self.current];
        current.project.is_some()
            && !current.reply.project_path().is_empty()
            && self
                .live
                .as_ref()
                .is_some_and(|l| l.places.available() && !l.places.placing(current.key))
    }

    pub(super) fn environment(&self, secondary: peel::TextStyle) -> View<Action> {
        let current = &self.threads[&self.current];
        let tree = current.reply.place().worktree.as_deref();
        let kind = if tree.is_some() {
            "Worktree"
        } else {
            "Local checkout"
        };
        let name = current.project.map(|i| {
            tree.and_then(|path| Path::new(path).file_name()?.to_str())
                .unwrap_or(&self.projects[i].name)
        });
        if let Some(name) = name.filter(|_| self.can_choose_workspace()) {
            return entry(
                "detail-environment",
                icons::FOLDER,
                name,
                Some(kind),
                format!("{name}, {kind}"),
                Command::Environment(current.key),
            )
            .height(28);
        }
        let icon = if name.is_some() {
            icons::FOLDER
        } else {
            icons::TERMINAL
        };
        let environment = name.map_or_else(
            || "Local environment".to_owned(),
            |name| format!("{name} ({})", kind.to_lowercase()),
        );
        row([
            spacer().width(8),
            label("detail-location-icon", "")
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    svg: Some(appearance::icon(icon, "").bytes),
                    ..Default::default()
                })
                .width(14)
                .height(14),
            label("detail-environment", environment)
                .control_style(ControlStyle {
                    text: secondary,
                    ..Default::default()
                })
                .height(14),
        ])
        .gap(6)
        .center_items()
    }

    pub(super) fn checkout_rows(
        &self,
        card: &Card,
        items: &mut Vec<View<Action>>,
        height: &mut u16,
    ) {
        let current = &self.threads[&self.current];
        let prefs = self.appearance.detail_rows;
        let places = self.live.as_ref().map(|live| &live.places);
        let chip = places.and_then(|places| places.branch_chip(current));
        let branch = chip
            .as_ref()
            .map(|c| c.branch)
            .or_else(|| current.reply.branch());
        if let Some(name) = branch {
            if prefs.git_actions && chip.as_ref().is_some_and(|c| c.menu) {
                items.push(
                    entry(
                        "detail-branch",
                        icons::GIT_BRANCH,
                        name,
                        None,
                        format!("Choose branch, {name}"),
                        Command::Branch(card.owner),
                    )
                    .expanded(card.picker.is_some()),
                );
                *height += 32;
            } else if prefs.branch {
                items.push(
                    row([
                        spacer().width(8),
                        label("detail-branch-icon", "")
                            .control_style(ControlStyle {
                                svg: Some(appearance::icon(icons::GIT_BRANCH, "").bytes),
                                ..Default::default()
                            })
                            .width(14),
                        label("detail-branch", name).control_style(ControlStyle {
                            text: appearance::small_label(),
                            ..Default::default()
                        }),
                    ])
                    .gap(6)
                    .center_items()
                    .height(30),
                );
                *height += 32;
            }
        }
        let dirty = places
            .and_then(|p| p.git.summary(current))
            .map_or(0, |info| info.dirty);
        if prefs.changes
            && self.panel.available()
            && current.project.is_some()
            && (branch.is_some() || dirty > 0)
        {
            let suffix = if dirty == 1 { "file" } else { "files" };
            items.push(entry(
                "detail-changes",
                icons::FILE_DIFF,
                "Changes",
                Some(&format!("{dirty} {suffix}")),
                format!("{dirty} changed {suffix}"),
                Command::Changes(card.owner),
            ));
            *height += 32;
        }
    }

    pub(super) fn checkout_event(&mut self, command: Command, cx: &mut Context<Action>) {
        let current = &self.threads[&self.current];
        let workspace = self.can_choose_workspace();
        let Some(card) = self
            .details
            .as_mut()
            .filter(|card| card.owner == current.key)
        else {
            return;
        };
        let prefs = self.appearance.detail_rows;
        match command {
            Command::Environment(owner)
                if owner == current.key && prefs.environment && workspace =>
            {
                if !self.layout.inline {
                    self.details = None;
                }
                self.placement_event(placement::Event::Menu, cx);
            }
            Command::Changes(owner)
                if owner == current.key
                    && prefs.changes
                    && self.panel.available()
                    && current.project.is_some() =>
            {
                if !self.layout.inline {
                    self.details = None;
                }
                self.open_working_changes(cx);
            }
            Command::Branch(owner) if owner == current.key && prefs.git_actions => {
                let Some(places) = self.live.as_ref().map(|l| &l.places) else {
                    return;
                };
                if places.branch_chip(current).is_none_or(|chip| !chip.menu) {
                    return;
                }
                card.picker = Some(Picker {
                    path: current.reply.project_path().to_owned(),
                    options: places.branch_options(current),
                });
                cx.focus("detail-branches");
                self.refresh_git(cx);
            }
            Command::Pick(_) | Command::Dismiss => {
                let Some(picker) = card.picker.take() else {
                    return;
                };
                cx.focus("detail-branch");
                if let Command::Pick(id) = command {
                    if prefs.git_actions && picker.path == current.reply.project_path() {
                        if let (Some(live), Some(branch)) =
                            (&mut self.live, picker.options.name(id))
                        {
                            live.places.choose_branch(current, branch, cx);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
