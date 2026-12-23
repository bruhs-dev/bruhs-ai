use super::{
    phone::{display, scaled},
    *,
};
use crate::appearance::{overlay, small_action_width, theme_for};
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
        let mobile_search = self.search_open && cfg!(target_os = "ios");
        let stacked = display(10) >= 15 && bounds.height >= if mobile_search { 400. } else { 480. };
        let text = |index| TextStyle {
            size: if stacked {
                display(p.body.size)
            } else {
                scaled(p.body.size).min(18)
            },
            foreground: Some(Rgb::from_hex(p.palette.text[index])),
            ..p.body
        };
        let mut views = vec![spacer().height(4)];
        if let Some(notice) = self.commands.notice {
            views.push(inset(label("command-notice", notice)).height(48));
        }
        if self.pages.tab == Tab::Usage && cfg!(target_os = "ios") {
            views.push(inset(self.usage_page(bounds)));
        } else if self.pages.tab == Tab::Settings && cfg!(target_os = "ios") {
            views.push(inset(self.settings_page(bounds)));
        } else if self.pages.tab != Tab::Threads {
            views.push(inset(
                self.pages
                    .view(!self.commands.busy(), self.capture.active()),
            ));
        } else {
            let height = if mobile_search {
                display(28).max(46)
            } else {
                44
            };
            let mut top = Vec::new();
            if self.search_open {
                let field = input(
                    "search",
                    "Search threads or projects",
                    &self.query,
                    Action::Search,
                )
                .navigates("results")
                .on_cancel(Action::SearchOpen(false));
                let clear = (!self.query.is_empty()).then(|| {
                    button("clear-search", "×", Action::Search(String::new()))
                        .width(44)
                        .control_style(ControlStyle {
                            text: text(2),
                            image: mobile_search.then(|| asset!("x")),
                            icon_only: mobile_search,
                            svg_size: Some(display(16)),
                            accessibility_label: Some("Clear search".into()),
                            ..Default::default()
                        })
                });
                let size = if mobile_search {
                    let theme = theme_for(self.mode);
                    let radius = display(8);
                    let ink = if theme.dark {
                        Rgb(255, 255, 255)
                    } else {
                        Rgb(0, 0, 0)
                    };
                    let field = field.control_style(ControlStyle {
                        text: TextStyle {
                            size: display(16).min(24),
                            ..text(0)
                        },
                        placeholder: Some(Rgb::from_hex(p.palette.text[3])),
                        ..Default::default()
                    });
                    let icon = label("search-icon", "")
                        .width(16)
                        .control_style(ControlStyle {
                            text: text(3),
                            image: Some(asset!("search")),
                            ..Default::default()
                        });
                    let bar = row([
                        spacer().width(11),
                        icon.height(height - 2),
                        spacer().width(12),
                        field.height(height - 2),
                        clear
                            .unwrap_or_else(|| spacer().width(12))
                            .height(height - 2),
                    ])
                    .height(height - 2)
                    .gap(0)
                    .background(overlay(theme.window, ink, 4))
                    .corner_radius(radius);
                    top.push(
                        column([bar])
                            .padding(1)
                            .background(overlay(theme.window, ink, 17))
                            .corner_radius(radius + 1),
                    );
                    display(p.body.size).min(21)
                } else {
                    top.push(field);
                    top.extend(clear);
                    p.body.size
                };
                top.push(
                    button("cancel-search", "Cancel", Action::SearchOpen(false))
                        .width(if mobile_search {
                            small_action_width("Cancel", size) + 10
                        } else {
                            64
                        })
                        .control_style(ControlStyle {
                            text: TextStyle {
                                size,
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
                        size: scaled(22).min(32),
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
                            svg_size: Some(display(16)),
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
                            svg_size: Some(display(16)),
                            icon_only: true,
                            radius: 22,
                            fill: Some(Rgb::from_hex(p.palette.accent[4])),
                            ..Default::default()
                        }),
                    );
                }
            }
            views.push(inset(row(top.into_iter().map(|v| v.height(height))).gap(8)).height(height));
            views.push(spacer().height(4));
            let face = text(2);
            let selector_height = if stacked {
                (face.size * 2 + 10).max(44)
            } else {
                44
            };
            let mut filters = vec![];
            if self.read_only {
                let host = self
                    .pages
                    .connection
                    .as_ref()
                    .map_or("Computer", |c| paired::display_name(&c.host));
                let status = self.access_status(false);
                let visible = if status == "Read only" { status } else { host };
                let glyph = cfg!(target_os = "ios");
                let title = if glyph {
                    format!("\u{fffc} {visible}")
                } else {
                    visible.to_owned()
                };
                let connection = button(
                    "disconnect",
                    title,
                    Action::Connection(paired::Event::Disconnect),
                )
                .button_binding(&self.pages.computer_selector)
                .height(selector_height)
                .enabled(!self.commands.busy())
                .control_style(ControlStyle {
                    image: Some(if glyph {
                        asset!("chevron-down")
                    } else {
                        asset!("monitor")
                    }),
                    accessory: glyph.then_some((asset!("monitor").png, 16)),
                    trailing: glyph,
                    leading: !glyph,
                    text: face,
                    accessibility_label: Some(format!("{host}, {status}")),
                    ..Default::default()
                });
                let spacing = small_action_width("  ", face.size);
                let width = small_action_width(visible, face.size).saturating_add(32 + spacing);
                filters.push(if stacked {
                    row([connection.width(width), spacer()])
                        .gap(0)
                        .height(selector_height)
                } else if glyph {
                    connection.width(width)
                } else {
                    connection
                });
            }
            let project = self.project.as_deref().map_or("All projects", project_name);
            let width = small_action_width(project, face.size)
                .saturating_add(22)
                .max(44);
            let filter = button("filter", project, Action::ChooseProject)
                .expanded(self.choosing_project)
                .height(selector_height)
                .control_style(ControlStyle {
                    text: face,
                    image: Some(if self.choosing_project {
                        asset!("chevron-right")
                    } else {
                        asset!("chevron-down")
                    }),
                    trailing: true,
                    accessibility_label: Some(format!("Filter projects, {project}")),
                    ..Default::default()
                });
            if stacked {
                filters.push(
                    row([filter.width(width), spacer()])
                        .gap(0)
                        .height(selector_height),
                );
                let height = u16::try_from(filters.len()).unwrap_or(2) * selector_height;
                views.push(inset(column(filters).gap(0)).height(height));
            } else {
                filters.push(spacer());
                filters.push(filter.width(width.min(180)).no_shrink());
                views.push(inset(row(filters).gap(0)).height(selector_height));
            }
            if self.offline() {
                views.push(self.offline_line(bounds));
            }
            views.extend(self.queue_summary().map(|view| inset(view).height(44)));
            if self.choosing_project {
                views.push(inset(self.choices(bounds)));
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

    fn choices(&self, bounds: Rect) -> View<Action> {
        let theme = self.theme().expect("companion theme");
        let mobile = cfg!(target_os = "ios");
        let size = display(13);
        let text = TextStyle { size, ..theme.body };
        let highlight = SelectionStyle {
            fill: theme.selection,
            radius: display(8),
        };
        let mark = TextStyle {
            foreground: Some(Rgb::from_hex(
                crate::appearance::prose_for(self.mode).palette.accent[1],
            )),
            ..text
        };
        let section = |key, title: &str| {
            let view = heading(
                key,
                if mobile {
                    title.to_uppercase()
                } else {
                    title.to_owned()
                },
            )
            .height(display(24).max(22));
            if !mobile {
                return view.height(32);
            }
            view.control_style(ControlStyle {
                text: TextStyle {
                    size: display(11),
                    ..theme.secondary
                },
                accessibility_label: Some(title.to_owned()),
                ..Default::default()
            })
        };
        let mut choices = vec![section("view-section", "Thread view")];
        let icon_size = display(16);
        let selection = |key, name: &str, action, icon, selected: bool, spoken: String| {
            let wrap = f64::from(small_action_width(name, size) + 2 * icon_size + 78)
                > bounds.width.min(760.);
            let height = if mobile {
                if name.contains('\n') {
                    (size * 3 + 16).max(56)
                } else {
                    (size * if wrap { 3 } else { 2 } + 16).max(44)
                }
            } else {
                44
            };
            let caption = if mobile && wrap && !name.contains('\n') {
                name.rsplit_once(' ')
                    .map(|(first, last)| format!("{first}\n {last}"))
            } else {
                None
            };
            let button = button(key, caption.unwrap_or_else(|| name.to_owned()), action)
                .toggled(selected)
                .height(height);
            let check = asset!("check");
            if !mobile {
                return button.control_style(ControlStyle {
                    text,
                    leading: true,
                    image: selected.then_some(check),
                    accessibility_label: Some(spoken),
                    ..Default::default()
                });
            }
            let item = button.control_style(ControlStyle {
                text,
                leading: true,
                wrap_label: true,
                image: Some(icon),
                svg_size: Some(icon_size),
                trailing_caption: selected.then_some((String::new(), mark)),
                accessory: selected.then_some((check.png, icon_size)),
                accessibility_label: Some(spoken),
                ..Default::default()
            });
            let item = row([spacer().width(8), item, spacer().width(8)])
                .gap(0)
                .height(height);
            if selected {
                item.background(highlight.fill)
                    .corner_radius(highlight.radius)
            } else {
                item
            }
        };
        for (key, name, filter, icon) in [
            ("recent", "Recent", Filter::Recent, asset!("clock")),
            ("active", "Active", Filter::Active, asset!("activity")),
            ("context", "Context", Filter::Context, asset!("gauge")),
            (
                "projects",
                "Group by project",
                Filter::Projects,
                asset!("folder-tree"),
            ),
        ] {
            choices.push(selection(
                key,
                name,
                Action::Filter(filter),
                icon,
                self.filter == filter,
                name.to_owned(),
            ));
        }
        choices.push(section("project-section", "Projects"));
        let count = |n| {
            if n == 1 {
                "1 thread".to_owned()
            } else {
                format!("{n} threads")
            }
        };
        let total = count(self.threads.len());
        let all = if mobile {
            format!("All projects\n {total}")
        } else {
            "All projects".to_owned()
        };
        choices.push(selection(
            "all",
            &all,
            Action::AllProjects,
            asset!("folder"),
            self.project.is_none(),
            "Show All projects".to_owned(),
        ));
        let mut counts = HashMap::new();
        for thread in &self.threads {
            *counts.entry(thread.project.as_str()).or_insert(0usize) += 1;
        }
        let selected = self
            .project
            .as_ref()
            .and_then(|project| self.projects.iter().position(|p| p == project))
            .and_then(|index| u64::try_from(index).ok());
        let rows = Rows::new((0u64..).zip(&self.projects).map(|(id, name)| {
            let mut item = Item::new(id, format!("Show {}", project_name(name)));
            if mobile {
                item = item.detail(count(
                    counts.get(name.as_str()).copied().unwrap_or_default(),
                ));
            }
            item
        }))
        .expect("unique project choices")
        .with_cells(if mobile { 56 } else { 48 }, move |item, theme| {
            let name = item.label.trim_start_matches("Show ");
            if !mobile {
                return label("project", name)
                    .height(48)
                    .control_style(ControlStyle {
                        text: theme.body,
                        ..Default::default()
                    });
            }
            let icon = |name, asset, text| {
                label(name, "")
                    .height(icon_size)
                    .width(icon_size)
                    .control_style(ControlStyle {
                        image: Some(asset),
                        text,
                        ..Default::default()
                    })
            };
            let labels = column([
                label("project", name)
                    .height(display(20))
                    .control_style(ControlStyle {
                        text,
                        ..Default::default()
                    }),
                label("count", item.detail.as_deref().unwrap_or(""))
                    .height(display(18))
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: display(12),
                            ..theme.secondary
                        },
                        ..Default::default()
                    }),
            ])
            .gap(0)
            .height(display(38));
            let mut content = vec![icon("folder", asset!("folder"), text), labels];
            if Some(item.id) == selected {
                content.push(icon("check", asset!("check"), mark));
            }
            row(content)
                .gap(display(8))
                .center_items()
                .padding_xy(display(8), 0)
        });
        let rows = if mobile {
            rows.with_selection(highlight).with_dynamic_type_limit(220)
        } else {
            rows
        };
        let projects = list_box("project-list", "Projects", rows, Action::Project);
        let projects = match selected {
            Some(id) => projects.active_row(id),
            None => projects.without_default_selection(),
        };
        if !mobile {
            choices.push(projects);
            return column(choices).gap(0);
        }
        let visible = u16::try_from(self.projects.len().min(8)).unwrap_or(8);
        if visible > 0 {
            choices.push(projects.height(visible * (display(56) + 1)));
        }
        column(choices)
            .gap(4)
            .scroll_y_fit("project-choices")
            .scroll_label("Thread view and projects")
    }

    fn thread_list(&self, bounds: Rect) -> View<Action> {
        if self.inline_working() {
            return self.combined_threads();
        }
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
            views.push(if cfg!(target_os = "ios") {
                let empty = heading("empty", message)
                    .height(display(48))
                    .padding_xy(24, 0)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            size: display(13),
                            ..crate::appearance::prose_for(self.mode).body
                        },
                        centered: true,
                        ..Default::default()
                    });
                column([spacer(), empty, spacer()]).gap(0)
            } else {
                label("empty", message).height(44)
            });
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
                .expanded(!self.working_collapsed)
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
                let row_height = display(73);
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

impl Inbox {
    pub(super) fn access_status(&self, sharing: bool) -> &'static str {
        if self.offline() {
            "Offline"
        } else if !sharing
            && self.pages.connection.as_ref().is_some_and(|c| {
                c.device.scopes.len() == 1
                    && c.device
                        .scopes
                        .contains(&bruhs_models::mobile::MobileScope::Read)
            })
        {
            "Read only"
        } else {
            "Connected"
        }
    }

    pub(super) fn offline(&self) -> bool {
        self.pages.connection.is_some()
            && (self.thread_offline() || self.opened.is_none() && self.catalog.offline)
    }

    pub(super) fn thread_offline(&self) -> bool {
        self.outbox
            .as_ref()
            .map_or(self.read_offline, |queue| queue.offline)
    }

    fn can_reconnect(&self) -> bool {
        self.foreground
            && self.offline()
            && !self.commands.busy()
            && self.reconnecting.is_none()
            && self.opened.is_none()
            && self.pages.tab == Tab::Threads
    }

    pub(super) fn cancel_reconnect(&mut self, cx: &mut Context<Action>) {
        if self.reconnecting.take().is_some() {
            cx.cancel("directory-reconnect");
        }
    }

    pub(super) fn check_connection(&mut self, key: &Arc<()>, cx: &mut Context<Action>) {
        if !Arc::ptr_eq(key, &self.connection_key) || !self.can_reconnect() {
            return;
        }
        let Some(connection) = self.pages.connection.as_ref() else {
            return;
        };
        let read = connection.read.clone();
        self.reconnecting = Some(std::time::Instant::now());
        cx.latest("directory-reconnect", move || {
            Action::ConnectionChecked(match read(pages::Request::CheckConnection) {
                Ok(pages::Data::Connected) => Ok(()),
                Ok(_) => Err(paired::Failure::Access),
                Err(e) => Err(e),
            })
        });
    }

    pub(super) fn connection_checked(
        &mut self,
        result: Result<(), paired::Failure>,
        cx: &mut Context<Action>,
    ) {
        let Some(start) = self.reconnecting else {
            return;
        };
        match result {
            Ok(()) => {
                self.read_offline = false;
                if let Some(queue) = &mut self.outbox {
                    queue.set_offline(false);
                }
                self.catalog.offline = false;
                cx.announce(self.access_status(false));
            }
            Err(paired::Failure::Unavailable) => {
                cx.announce("Computer offline");
                if let Some(delay) = std::time::Duration::from_secs(1).checked_sub(start.elapsed())
                {
                    cx.after("directory-reconnect", delay, Action::RetryAvailable);
                    return;
                }
            }
            Err(reason) => cx.emit(Action::Connection(paired::Event::Failed(reason))),
        }
        self.reconnecting = None;
        if result.is_ok() {
            self.sync_catalog(true, cx);
        }
    }

    fn offline_line(&self, bounds: Rect) -> View<Action> {
        let p = crate::appearance::prose_for(self.mode);
        let stacked = display(10) >= 15 && bounds.height >= 520.;
        let size = display(14).min(if stacked {
            28
        } else if bounds.width < 340. {
            14
        } else {
            18
        });
        let style = |ink| TextStyle {
            size,
            foreground: Some(Rgb::from_hex(ink)),
            ..p.body
        };
        let status = label("offline", "Offline")
            .height(if stacked { size + 10 } else { 44 })
            .control_style(ControlStyle {
                text: style(p.palette.text[3]),
                ..Default::default()
            });
        let caption = if self.reconnecting.is_some() {
            "Reconnecting…"
        } else {
            "Reconnect"
        };
        let edge = 16;
        let width = small_action_width(caption, size).saturating_add(edge + 12);
        let height = if stacked { size * 2 + 10 } else { 44 };
        let retry = button(
            "reconnect",
            caption,
            Action::CheckConnection(self.connection_key.clone()),
        )
        .enabled(self.can_reconnect())
        .width(width)
        .height(height)
        .control_style(ControlStyle {
            text: style(p.palette.accent[4]),
            image: Some(asset!("refresh-cw")),
            svg_size: Some(edge),
            leading: true,
            ..Default::default()
        });
        if stacked {
            let panel = column([status, row([retry, spacer()]).gap(0).height(height)]).gap(0);
            inset(panel.padding_xy(0, 6)).height(size + 22 + height)
        } else {
            inset(row([status, retry]).gap(4)).height(height)
        }
    }
}
