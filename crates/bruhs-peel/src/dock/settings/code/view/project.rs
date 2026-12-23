use super::super::projects::{action, Detail, Event, ACTIONS, ADD, BACK, GROUP, PROJECT_NAME};
use super::super::projects::{OPTIONS as RULE_LIST, RULES};
use super::*;
mod commands;
mod icon;

impl Setting<'_> {
    fn project(
        self,
        control: View<Action>,
        dimensions: (u16, u16),
        s: &Style,
        narrow: bool,
    ) -> (View<Action>, u16) {
        if !narrow {
            return self.view(Some(control), dimensions, s);
        }
        let (width, height) = dimensions;
        let mut parts = vec![text(self.keys.0, self.title, s.title, 1)];
        if !self.description.is_empty() {
            parts.push(text(self.keys.1, self.description, s.muted, 2));
        }
        parts.push(row([control.width(width), spacer()]).gap(0).height(height));
        let view = column(parts).padding_xy(ROW_INSET, ROW_PADDING).gap(8);
        let h = bruhs_models::num::ToIntSaturating::to_u16_saturating(view.natural_height());
        (view, h)
    }
}

impl Sidebar {
    pub(super) fn checkout_page(&self, d: &Detail, s: &Style, width: f64) -> View<Action> {
        let narrow = cfg!(target_os = "macos") && width < 624.;
        let enabled =
            d.writable(self) && !d.busy() && !d.icon.as_ref().is_some_and(|icon| icon.loading);
        let scripts = enabled && d.scripts_ready(self);
        let button = |key, title: &str, event, active, primary| {
            appearance::controls()
                .small_button(
                    key,
                    title,
                    None,
                    action(event),
                    if primary {
                        ButtonStyle::Primary
                    } else {
                        ButtonStyle::Outline
                    },
                    s.fill,
                )
                .enabled(active)
        };
        let back = if cfg!(target_os = "macos") {
            appearance::controls().small_button(
                BACK,
                "All projects",
                Some(appearance::icon(icons::CHEVRON_LEFT, "").bytes),
                action(Event::Back),
                ButtonStyle::Ghost,
                s.fill,
            )
        } else {
            button(BACK, "All projects", Event::Back, true, false).width(114)
        };
        let title = if d.title.is_empty() {
            &d.name
        } else {
            &d.title
        };
        let head = if cfg!(target_os = "macos") {
            let mark = self.project_marks.folder(&d.path);
            let title = label("settings-project-heading", title.as_str())
                .height(32)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: 21,
                        ..s.title
                    },
                    truncate_tail: true,
                    ..Default::default()
                });
            (
                column([
                    row([back, spacer()]).height(SMALL),
                    row([icon::tile("project-heading-icon", mark, 34), title])
                        .gap(12)
                        .center_items()
                        .height(34),
                ])
                .gap(8),
                SMALL + 8 + 34,
            )
        } else {
            (
                row([back, text("settings-project-heading", title, s.title, 1)])
                    .center_items()
                    .gap(12),
                34,
            )
        };
        let mut parts = vec![unnamed(head)];
        if let Some(error) = d.error.as_deref().or_else(|| {
            if d.icon.as_ref().is_some_and(|icon| icon.loading) {
                None
            } else if d.busy() {
                Some("Checking checkout trust…")
            } else if !d.current(self) {
                Some("Checkout changed. Return to All projects and try again.")
            } else if !enabled {
                Some("These project settings are read only.")
            } else if !scripts {
                Some("Project actions are unavailable. Check the saved actions before editing.")
            } else {
                None
            }
        }) {
            let lines = lines(error, CONTENT).max(1);
            parts.push((
                text("settings-project-error", error, s.muted, lines),
                f64::from(lines.saturating_mul(LINE)),
            ));
        }
        let name = field(
            PROJECT_NAME,
            (&d.name, "Project name"),
            &d.draft,
            |v| action(Event::Name(v)),
            s,
        )
        .on_submit(action(Event::Rename(d.first)))
        .enabled(enabled && !d.choosing);
        let controls = row([
            name,
            button(
                "settings-project-name-save",
                "Save",
                Event::Rename(d.first),
                enabled && d.draft != d.title,
                true,
            )
            .width(72),
        ])
        .gap(8);
        let mut project_rows = vec![Setting::new(
            (
                "settings-project-name-title",
                "settings-project-name-detail",
            ),
            "Project name",
            "Clear the name to use the folder name.",
        )
        .project(controls, (348, FIELD_HEIGHT), s, narrow)];
        if cfg!(target_os = "macos") {
            project_rows.push(icon::picker(self, d, s, narrow));
            parts.push(section(
                "settings-project-title",
                "Project",
                card(project_rows, s),
                s,
            ));
        } else {
            parts.push(unnamed(card(project_rows, s)));
        }

        let mut commands = vec![];
        let count = d.all().count();
        if d.keys(0).is_some() {
            commands = commands::direct(self, d, s, width, scripts && !d.choosing);
        } else if count > 0 {
            let local = d.local().len();
            let rows = Rows::new(d.all().enumerate().map(|(i, item)| {
                let title = if i < local {
                    item.name.clone()
                } else {
                    format!("{} · Environment", item.name)
                };
                let line = Item::new(d.first + i as u64, title).detail(item.command.as_str());
                if let Some(key) = &item.shortcut {
                    line.trailing(key.as_str())
                } else {
                    line
                }
            }))
            .expect("distinct action rows")
            .with_cells(52, project_row);
            let h = PROJECT_ROW * u16::try_from(count.min(4)).expect("bounded actions");
            let list = list_box(ACTIONS, "Project actions", rows, |key| {
                action(Event::Pick(key))
            })
            .initial_selection(d.key())
            .active_row(d.key())
            .height(h);
            commands.push((list, h));
            let heading = d.all().nth(d.selected).map_or("", |a| a.name.as_str());
            let command_button = |key, title: &str, event, active, primary| {
                let view = button(key, title, event, active, primary);
                if cfg!(target_os = "macos") {
                    view.accessibility(format!("{title} {heading}"))
                } else {
                    view
                }
            };
            let mut buttons = vec![command_button(
                "settings-project-run",
                "Run",
                Event::Run(d.key()),
                scripts && d.can_run(self),
                false,
            )];
            if d.can_preview(self) {
                buttons.push(command_button(
                    "settings-project-preview",
                    "Preview",
                    Event::Preview(d.key()),
                    scripts,
                    false,
                ));
            }
            if d.selected < local {
                buttons.push(command_button(
                    "settings-project-edit",
                    "Edit",
                    Event::Edit(d.key()),
                    scripts,
                    false,
                ));
            }
            let width = 88 * u16::try_from(buttons.len()).expect("at most three commands");
            if cfg!(target_os = "macos") {
                commands.push((
                    row([row(buttons).gap(6).width(width), spacer()])
                        .padding_xy(ROW_INSET, ROW_PADDING),
                    SMALL + 2 * ROW_PADDING,
                ));
            } else {
                commands.push(
                    Setting::new(
                        (
                            "settings-project-selected",
                            "settings-project-selected-detail",
                        ),
                        heading,
                        if d.selected >= local {
                            "Inherited environment action"
                        } else {
                            ""
                        },
                    )
                    .view(Some(row(buttons).gap(6)), (width, SMALL), s),
                );
            }
        }
        commands.push(
            Setting::new(
                (
                    "settings-project-commands",
                    "settings-project-commands-detail",
                ),
                "Project commands",
                if count == 0 {
                    "Run saved commands in a checkout or worktree."
                } else {
                    ""
                },
            )
            .project(
                button(
                    ADD,
                    "Add action",
                    Event::Add(d.first),
                    scripts && !d.choosing,
                    !cfg!(target_os = "macos"),
                ),
                (
                    if cfg!(target_os = "macos") {
                        Controls::small_width("Add action", false)
                    } else {
                        114
                    },
                    SMALL,
                ),
                s,
                narrow,
            ),
        );
        parts.push(section(
            "settings-project-actions-title",
            "Actions",
            card(commands, s),
            s,
        ));
        let checkouts = self.dock.board.checkouts();
        let mode = checkouts.grouping.overrides.get(&d.path).copied();
        let selected = RULES
            .iter()
            .position(|(value, _)| *value == mode)
            .unwrap_or(0);
        let rule = if mode.is_some() {
            RULES[selected].1.to_owned()
        } else {
            let current = checkouts.grouping.mode(&d.path);
            let label = RULES
                .iter()
                .find(|(v, _)| *v == Some(current))
                .expect("known grouping rule")
                .1;
            format!("Default ({label})")
        };
        let folder = self
            .settings_checkout(&d.path)
            .map_or_else(|_| d.path.clone(), |(cwd, _)| cwd);
        let mut checkout_rows = vec![
            Setting::new(
                ("settings-project-folder-title", "settings-project-folder"),
                "Checkout folder",
                &folder,
            )
            .view(
                Some(button(
                    "settings-project-terminal",
                    "Open terminal",
                    Event::Terminal(d.first),
                    enabled && d.can_run(self),
                    false,
                )),
                (135, SMALL),
                s,
            ),
            Setting::new(
                (
                    "settings-project-grouping",
                    "settings-project-grouping-detail",
                ),
                "Project grouping",
                "",
            )
            .view(
                Some(
                    button(GROUP, &rule, Event::Group(d.first), enabled, false)
                        .expanded(d.choosing),
                ),
                (316, SMALL),
                s,
            ),
        ];
        if d.choosing {
            let current = d.first + selected as u64;
            let options = Rows::new(
                RULES
                    .iter()
                    .enumerate()
                    .map(|(i, (_, label))| Item::new(d.first + i as u64, *label)),
            )
            .expect("four choices");
            checkout_rows.push((
                list_box(RULE_LIST, "Project grouping", options, |id| {
                    action(Event::Rule(id))
                })
                .initial_selection(current)
                .active_row(current)
                .wrap_navigation(),
                128,
            ));
        }
        let checkout = card(checkout_rows, s);
        parts.push(section(
            "settings-project-checkout",
            "Checkout",
            checkout,
            s,
        ));
        page(parts)
    }
}

pub(super) fn project_row(item: &Item, theme: peel::Theme) -> View<()> {
    let mut head = vec![label("checkout-name", item.label.to_string())];
    if let Some(key) = &item.trailing {
        head.push(label("checkout-extra", key.to_string()).width(135));
    }
    let info = column([
        row(head).height(18),
        label(
            "checkout-detail",
            item.detail.as_deref().unwrap_or_default().to_string(),
        )
        .control_style(ControlStyle {
            text: theme.secondary,
            ..Default::default()
        })
        .height(16),
    ])
    .gap(3);
    if let Some(mark) = &item.detail_mark {
        row([icon::tile("checkout-icon", Some(mark.clone()), 27), info])
            .gap(12)
            .center_items()
            .padding_xy(12, 6)
    } else {
        info.padding_xy(12, 6)
    }
}
