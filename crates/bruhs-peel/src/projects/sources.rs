use super::*;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Choice {
    Source(peel::Key),
    Recent(u64),
}

pub(super) struct Source {
    key: peel::Key,
    label: &'static str,
    icon: &'static str,
    action: Action,
}

impl Sidebar {
    pub(super) fn sources(&self) -> Vec<Source> {
        if self
            .picker
            .as_ref()
            .is_some_and(|picker| !picker.query.trim().is_empty())
        {
            return Vec::new();
        }
        let mut entries = vec![Source {
            key: "browse-project",
            label: "Local folder",
            icon: icons::FOLDER,
            action: Action::Folder(Event::Browse),
        }];
        if self.offers_clone() {
            entries.push(Source {
                key: "project-clone-show",
                label: "Clone repository…",
                icon: icons::GIT_BRANCH,
                action: browser::clone::open_action(),
            });
        }
        if self.allows_general_chat() {
            entries.push(Source {
                key: "clear-project",
                label: "No project",
                icon: icons::MESSAGE_SQUARE,
                action: Action::SetProject(None),
            });
        }
        if self.picker_scratch() {
            entries.push(Source {
                key: "new-scratch-chat",
                label: "New scratch chat",
                icon: icons::SQUARE_PEN,
                action: Action::Folder(Event::Scratch),
            });
        }
        if self.has_linked_projects() {
            entries.push(Source {
                key: "linked-projects",
                label: "Linked projects",
                icon: icons::EXTERNAL_LINK,
                action: links::start(),
            });
        }
        entries
    }

    pub(super) fn sources_height(picker: &Picker, count: usize) -> f64 {
        let count = u16::try_from(count).expect("bounded sources");
        let rows = u16::try_from(picker.rows.items().len().min(4)).expect("bounded rows");
        f64::from(150 + 38 * count + (68 * rows).max(40)).min(460.)
    }

    pub(super) fn move_source(&mut self, down: bool, cx: &mut Context<Action>) {
        let sources = self.sources();
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        if picker.hero.is_some()
            || picker.links.is_some()
            || picker.browser.is_some()
            || self.dock.page == crate::dock::Page::Tasks
        {
            return;
        }
        let rows = picker.rows.items();
        let len = sources.len() + rows.len();
        if len == 0 {
            return;
        }
        let current = match picker.choice {
            Some(Choice::Source(key)) => sources.iter().position(|item| item.key == key),
            Some(Choice::Recent(id)) => picker.rows.position(id).map(|index| sources.len() + index),
            None => (!rows.is_empty()).then_some(sources.len()),
        };
        let next = if down {
            current.map_or(0, |index| (index + 1) % len)
        } else {
            (current.unwrap_or(0) + len - 1) % len
        };
        if let Some(entry) = sources.get(next) {
            picker.choice = Some(Choice::Source(entry.key));
            cx.select("projects", u64::MAX);
            cx.announce(entry.label);
        } else {
            let item = &rows[next - sources.len()];
            picker.choice = Some(Choice::Recent(item.id));
            cx.select("projects", item.id);
            cx.announce(&item.label);
        }
    }

    pub(super) fn picker_scratch(&self) -> bool {
        cfg!(target_os = "macos")
            && self.dock.page == crate::dock::Page::Chat
            && self.supports_scratch()
            && self.can_choose_project()
    }

    pub(super) fn project_sources(
        picker: &Picker,
        sources: Vec<Source>,
        height: f64,
        desired: f64,
    ) -> View<Action> {
        let muted = || ControlStyle {
            text: appearance::small_label(),
            ..Default::default()
        };
        let theme = appearance::theme();
        let mut choices = Vec::new();
        if !sources.is_empty() {
            choices.push(
                label("project-title", "Sources")
                    .control_style(muted())
                    .height(22),
            );
        }
        let selected = picker.choice.or_else(|| {
            picker
                .rows
                .items()
                .first()
                .map(|item| Choice::Recent(item.id))
        });
        let mut submit = None;
        for item in sources {
            let active = selected == Some(Choice::Source(item.key));
            if active {
                submit = Some(item.action.clone());
            }
            let button = button(item.key, item.label, item.action)
                .height(32)
                .focus_group("project-sources")
                .control_style(ControlStyle {
                    text: theme.body,
                    svg: Some(appearance::icon(item.icon, "").bytes),
                    svg_spacing: 8,
                    svg_size: Some(14),
                    leading: true,
                    ..Default::default()
                });
            choices.push(if active {
                button
                    .background(appearance::surface_ring(theme.surface, 10))
                    .corner_radius(6)
            } else {
                button
            });
        }
        choices.push(
            label("project-recent-title", "Projects")
                .control_style(muted())
                .height(22),
        );
        let recent = if picker.rows.items().is_empty() {
            let message = if picker.query.trim().is_empty() {
                "No projects yet"
            } else {
                "No matching projects"
            };
            label("empty-projects", message)
                .control_style(muted())
                .height(32)
        } else {
            let active = if let Some(Choice::Recent(id)) = selected {
                submit = Some(Action::SetProject(Some(id)));
                id
            } else {
                u64::MAX
            };
            list_box("projects", "Projects", picker.rows.clone(), |id| {
                Action::SetProject(Some(id))
            })
            .active_row(active)
            .wrap_navigation()
        };
        let search = input(
            "project-filter",
            "Search projects",
            &picker.query,
            Action::FilterProjects,
        )
        .on_cancel(Action::CloseProjects)
        .on_arrows(
            Action::Folder(Event::MoveSource(false)),
            Action::Folder(Event::MoveSource(true)),
        )
        .plain_field();
        let search = if let Some(action) = submit {
            search.on_submit(action)
        } else {
            search
        };
        let bar = row([
            label("project-search-icon", "")
                .control_style(ControlStyle {
                    svg: Some(appearance::icon(icons::SEARCH, "").bytes),
                    text: theme.secondary,
                    svg_size: Some(16),
                    ..Default::default()
                })
                .width(20),
            search,
            button("cancel-project", "Cancel", Action::CloseProjects).width(66),
        ])
        .center_items()
        .height(32);
        let mut controls = vec![bar];
        if height < desired.min(380.) {
            choices.push(recent.height(126));
            controls.push(
                column(choices)
                    .gap(2)
                    .scroll_y_fit("project-source-scroll")
                    .scroll_label("Choose project folder"),
            );
        } else {
            controls.extend(choices);
            controls.push(recent);
            controls.push(
                label(
                    "project-keyboard-hint",
                    "↑  ↓   Navigate     Return   Select     Esc   Close",
                )
                .control_style(muted())
                .height(22),
            );
        }
        column(controls).gap(6)
    }
}
