use super::{phone::scaled, *};
use pages::{Event, Tab};

fn inset(view: View<Action>) -> View<Action> {
    row([spacer().width(17), view, spacer().width(17)]).gap(0)
}

impl Inbox {
    pub(super) fn directory(&self, bounds: Rect) -> View<Action> {
        #[cfg(target_os = "ios")]
        if self.pages.tab == Tab::Create && self.phone_layout() {
            return self.new_thread(bounds);
        }
        let p = crate::appearance::prose_for(self.mode);
        let text = |index| TextStyle {
            size: scaled(p.body.size).min(18),
            foreground: Some(Rgb::from_hex(p.palette.text[index])),
            ..p.body
        };
        let mut views = vec![spacer().height(4)];
        if let Some(notice) = self.commands.notice {
            views.push(inset(label("command-notice", notice)).height(48));
        }
        if self.pages.tab != Tab::Threads {
            views.push(inset(
                self.pages
                    .view(!self.commands.busy(), self.capture.active()),
            ));
        } else {
            let mut top = Vec::new();
            if self.search_open {
                top.push(
                    input(
                        "search",
                        "Search threads or projects",
                        &self.query,
                        Action::Search,
                    )
                    .navigates("results")
                    .on_cancel(Action::SearchOpen(false)),
                );
                if !self.query.is_empty() {
                    top.push(
                        button("clear-search", "×", Action::Search(String::new()))
                            .width(44)
                            .control_style(ControlStyle {
                                text: text(2),
                                accessibility_label: Some("Clear search".into()),
                                ..Default::default()
                            }),
                    );
                }
                top.push(
                    button("cancel-search", "Cancel", Action::SearchOpen(false))
                        .width(64)
                        .control_style(ControlStyle {
                            text: TextStyle {
                                foreground: Some(Rgb::from_hex(p.palette.accent[3])),
                                ..p.body
                            },
                            accessibility_label: Some("Cancel search".into()),
                            ..Default::default()
                        }),
                );
            } else {
                let title = match self.filter {
                    Filter::Recent => "Threads",
                    Filter::Projects => "Projects",
                    Filter::Context => "Context",
                    Filter::Active => "Active",
                    Filter::Usage => "Usage",
                };
                top.push(heading("directory", title).control_style(ControlStyle {
                    text: TextStyle {
                        size: scaled(22).min(34),
                        font: p.strong,
                        ..text(0)
                    },
                    ..Default::default()
                }));
                top.push(
                    button("search-inbox", "Search threads", Action::SearchOpen(true))
                        .width(44)
                        .control_style(ControlStyle {
                            text: text(2),
                            image: Some(asset!("search")),
                            icon_only: true,
                            ..Default::default()
                        }),
                );
                if self.pages.can_create() {
                    top.push(
                        button(
                            "new-thread",
                            "New thread",
                            Action::Page(Event::Switch(Tab::Create)),
                        )
                        .width(44)
                        .control_style(ControlStyle {
                            text: TextStyle {
                                foreground: Some(Rgb::from_hex(p.palette.surface[0])),
                                ..p.body
                            },
                            image: Some(asset!("square-pen")),
                            icon_only: true,
                            radius: 22,
                            fill: Some(Rgb::from_hex(p.palette.accent[4])),
                            ..Default::default()
                        }),
                    );
                }
            }
            views.push(inset(row(top.into_iter().map(|v| v.height(44))).gap(8)).height(44));
            views.push(spacer().height(4));
            let mut filters = vec![];
            if self.read_only {
                let host = self
                    .pages
                    .connection
                    .as_ref()
                    .map_or("Computer", |c| c.host.as_str());
                filters.push(
                    button(
                        "disconnect",
                        host,
                        Action::Connection(paired::Event::Disconnect),
                    )
                    .enabled(!self.commands.busy())
                    .control_style(ControlStyle {
                        text: text(2),
                        image: Some(asset!("monitor")),
                        leading: true,
                        accessibility_label: Some(format!("{host}, Connected")),
                        ..Default::default()
                    }),
                );
            } else {
                filters.push(spacer());
            }
            let project = self.project.as_deref().map_or("All projects", project_name);
            let width = u16::try_from(project.chars().count()).unwrap_or(18).min(18)
                * scaled(8).min(12)
                + 24;
            filters.push(
                button("filter", project, Action::ChooseProject)
                    .width(width)
                    .control_style(ControlStyle {
                        text: text(2),
                        image: Some(if self.choosing_project {
                            asset!("chevron-right")
                        } else {
                            asset!("chevron-down")
                        }),
                        trailing: true,
                        accessibility_label: Some(format!("Filter projects, {project}")),
                        ..Default::default()
                    }),
            );
            views.push(inset(row(filters.into_iter().map(|v| v.height(44))).gap(16)).height(44));
            views.extend(self.queue_summary().map(|view| inset(view).height(44)));
            if self.choosing_project {
                views.push(inset(self.choices()));
            } else {
                views.push(inset(self.thread_list(bounds)));
            }
        }
        self.with_navigation(views)
    }

    pub(super) fn with_navigation(&self, mut views: Vec<View<Action>>) -> View<Action> {
        let p = crate::appearance::prose_for(self.mode);
        let mut tabs = vec![];
        for (key, title, icon, tab) in [
            ("threads", "Threads", asset!("message-square"), Tab::Threads),
            ("usage", "Usage", asset!("gauge"), Tab::Usage),
            ("settings", "Settings", asset!("settings"), Tab::Settings),
        ] {
            let active =
                self.pages.tab == tab || (tab == Tab::Threads && self.pages.tab == Tab::Create);
            tabs.push(
                button(key, title, Action::Page(Event::Switch(tab)))
                    .toggled(active)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(Rgb::from_hex(
                                p.palette.text[if active { 0 } else { 3 }],
                            )),
                            ..p.body
                        },
                        image: Some(icon),
                        icon_only: true,
                        radius: 22,
                        fill: active.then(|| Rgb::from_hex(p.palette.surface[2])),
                        ..Default::default()
                    }),
            );
        }
        views.push(spacer().height(10));
        views.push(
            row([
                spacer(),
                row(tabs.into_iter().map(|v| v.height(44)))
                    .gap(18)
                    .width(240),
                spacer(),
            ])
            .gap(0)
            .height(44),
        );
        views.push(spacer().height(12));
        row([spacer(), column(views).gap(0).width(760), spacer()]).gap(0)
    }

    fn choices(&self) -> View<Action> {
        let mut choices = vec![heading("view-section", "Thread view").height(32)];
        for (key, name, filter) in [
            ("recent", "Recent", Filter::Recent),
            ("active", "Active", Filter::Active),
            ("context", "Context", Filter::Context),
            ("projects", "Group by project", Filter::Projects),
        ] {
            choices.push(
                button(key, name, Action::Filter(filter))
                    .height(44)
                    .control_style(ControlStyle {
                        text: crate::appearance::prose_for(self.mode).body,
                        leading: true,
                        image: (self.filter == filter).then_some(asset!("check")),
                        ..Default::default()
                    }),
            );
        }
        choices.push(heading("project-section", "Projects").height(32));
        choices.push(
            button("all", "All projects", Action::AllProjects)
                .height(44)
                .control_style(ControlStyle {
                    text: crate::appearance::prose_for(self.mode).body,
                    leading: true,
                    accessibility_label: Some("Show All projects".into()),
                    ..Default::default()
                }),
        );
        let rows = Rows::new(
            (0u64..)
                .zip(&self.projects)
                .map(|(id, name)| Item::new(id, format!("Show {}", project_name(name)))),
        )
        .expect("unique project choices")
        .with_cells(48, |item, theme| {
            label("project", item.label.trim_start_matches("Show "))
                .height(48)
                .control_style(ControlStyle {
                    text: theme.body,
                    ..Default::default()
                })
        });
        choices.push(list_box("project-list", "Projects", rows, Action::Project));
        column(choices).gap(0)
    }

    fn thread_list(&self, bounds: Rect) -> View<Action> {
        let mut views = vec![];
        let working = self.working.items().len();
        if self.filter == Filter::Context {
            views.push(heading("context-section", "Context window").height(36));
        }
        if !self.results.items().is_empty() {
            let list = list_box("results", "Threads", self.results.clone(), Action::Open);
            views.push(
                match self.results.edge_row(false).filter(|_| self.search_open) {
                    Some(first) => list.active_row(first),
                    None => list,
                },
            );
        } else if working > 0 {
            views.push(spacer());
        } else {
            let message = if self.project.is_some() || !self.query.trim().is_empty() {
                "No matching threads."
            } else if self.filter == Filter::Active {
                "No active threads."
            } else {
                "No threads yet."
            };
            views.push(label("empty", message).height(44));
        }
        if working > 0 {
            views.push(
                button(
                    "working-toggle",
                    if cfg!(target_os = "ios") {
                        working.to_string()
                    } else {
                        format!("Working, {working}")
                    },
                    Action::ToggleWorking,
                )
                .height(44)
                .control_style(ControlStyle {
                    text: TextStyle {
                        size: scaled(13),
                        ..crate::appearance::prose_for(self.mode).body
                    },
                    leading: true,
                    trailing: true,
                    leading_caption: Some("Working".into()),
                    accessibility_label: Some(format!("Working, {working}")),
                    image: Some(if self.working_collapsed {
                        asset!("chevron-right")
                    } else {
                        asset!("chevron-down")
                    }),
                    ..Default::default()
                }),
            );
            if !self.working_collapsed {
                let row_height = scaled(73);
                let max = if bounds.height < 520. || (row_height > 100 && bounds.height < 700.) {
                    row_height
                } else if bounds.height < 700. || (row_height > 100 && bounds.height < 980.) {
                    row_height * 2
                } else {
                    row_height * 3
                };
                let height = u16::try_from(working)
                    .unwrap_or(u16::MAX)
                    .saturating_mul(row_height)
                    .min(max);
                views.push(
                    list_box("working", "Working", self.working.clone(), Action::Open)
                        .height(height),
                );
            }
        }
        column(views).gap(0)
    }
}

pub(super) fn project_name(name: &str) -> &str {
    if name.is_empty() {
        "Without project"
    } else {
        name
    }
}
