use super::*;
use bruhs_models::logic::palette::text_matches_query;
use std::collections::{HashMap, HashSet};

const ADD: u64 = u64::MAX;
const GROUP: u64 = 1 << 63;
const HEIGHT: u16 = 32;

pub(super) struct Menu {
    anchor: Rect,
    thread: u64,
    expanded: HashSet<String>,
}

impl Menu {
    pub(super) fn dialog(&self, picker: &Picker, window: Rect) -> Dialog<Action> {
        let count = u16::try_from(picker.rows.items().len()).unwrap_or(u16::MAX);
        let width = (window.width - 16.).clamp(0., 264.);
        let list_height = f64::from(count.max(1).saturating_mul(HEIGHT))
            .min(280.)
            .min(window.height / 2.);
        let height = (window.height - 16.).clamp(0., 50. + list_height);
        let left = self.anchor.x.clamp(8., (window.width - width - 8.).max(8.));
        let top = (self.anchor.y + self.anchor.height + 4.)
            .clamp(8., (window.height - height - 8.).max(8.));
        let rows = if count == 0 {
            label("empty-projects", "No matching projects")
        } else {
            list_box(
                "projects",
                "Projects",
                picker.rows.clone(),
                Action::HeroChoice,
            )
            .wrap_navigation()
        };
        let fill = appearance::theme().surface;
        let style = appearance::field_style(false, Some(fill));
        let query = input(
            "project-filter",
            "Search projects",
            &picker.query,
            Action::FilterProjects,
        )
        .on_cancel(Action::CloseProjects)
        .navigates("projects")
        .control_style(ControlStyle {
            border: Some(appearance::focus_ring(fill)),
            ..style
        })
        .height(32);
        let body = column([query, rows])
            .padding(6)
            .gap(4)
            .background(fill)
            .corner_radius(7);
        Dialog {
            body: column([body])
                .padding(1)
                .background(appearance::modal_ring(fill))
                .corner_radius(8),
            bounds: Rect {
                x: left,
                y: top,
                width,
                height,
            },
            dismiss: Action::CloseProjects,
        }
    }

    fn rows(&self, sidebar: &Sidebar, query: &str) -> Rows {
        let current = sidebar.threads[&sidebar.current].project;
        let mut choices = Vec::new();
        let query = query.trim();
        if query.is_empty() {
            choices.push(Item::new(ADD, "Add project"));
        }
        let checkouts = sidebar.dock.board.checkouts();
        let ranks = checkouts.ranks();
        let mut ordered: Vec<_> = sidebar
            .projects
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.path.is_empty() && !p.path.starts_with("linked:"))
            .collect();
        ordered.sort_by_key(|(_, p)| ranks.get(p.path.as_str()).copied().unwrap_or(usize::MAX));
        let mut groups: Vec<Vec<(usize, &Project)>> = Vec::new();
        let mut indices = HashMap::new();
        for (index, project) in ordered {
            let key = sidebar.folders.group(&project.path);
            let i = *indices.entry(key).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[i].push((index, project));
        }
        for members in groups {
            let (first, root) = members[0];
            let group = sidebar.folders.group(&root.path);
            let title = members
                .iter()
                .find_map(|(_, p)| sidebar.dock.board.checkout_title(&p.path))
                .unwrap_or(&root.name);
            if members.len() > 1 && query.is_empty() {
                let expanded = self.expanded.contains(group);
                choices.push(
                    Item::new(GROUP | first as u64, title)
                        .disclosure(expanded)
                        .trailing(members.len().to_string()),
                );
                if !expanded {
                    continue;
                }
            }
            for (index, project) in members {
                let name = sidebar.checkout_label(project);
                if !query.is_empty()
                    && !text_matches_query(
                        &format!("{title} {name} {} {}", project.name, project.path),
                        query,
                    )
                {
                    continue;
                }
                let mut item = Item::new(index as u64, name).tooltip(project.path.as_str());
                if let Some(mark) = sidebar.project_marks.at(index) {
                    item = item.detail_mark(mark, None);
                }
                if Some(index) == current {
                    item = item.trailing("✓");
                }
                choices.push(item);
            }
        }
        let fill = appearance::surface_ring(appearance::theme().surface, 10);
        Rows::new(choices)
            .expect("unique checkout and group IDs")
            .with_cells(HEIGHT - 2, cell)
            .with_full_width_cells()
            .with_selection(peel::SelectionStyle { fill, radius: 6 })
            .with_tooltips()
    }
}

fn cell(item: &Item, theme: peel::Theme) -> View<()> {
    let icon = |path| {
        label("project-mark", "")
            .control_style(ControlStyle {
                svg: Some(appearance::icon(path, "").bytes),
                svg_size: Some(16),
                text: theme.secondary,
                ..Default::default()
            })
            .width(16)
            .height(16)
    };
    let mark = if item.id == ADD {
        icon(icons::FOLDER_PLUS)
    } else if let Some(expanded) = item.disclosure {
        icon(if expanded {
            icons::CHEVRON_DOWN
        } else {
            icons::CHEVRON_RIGHT
        })
    } else {
        label("project-mark", "")
            .control_style(ControlStyle {
                svg: Some(appearance::icon(icons::FOLDER, "").bytes),
                row_mark: item.detail_mark.clone(),
                svg_size: Some(14),
                text: theme.secondary,
                ..Default::default()
            })
            .width(14)
            .height(16)
    };
    let mut parts = vec![
        mark,
        label("project-name", item.label.as_ref()).control_style(ControlStyle {
            text: theme.body,
            ..Default::default()
        }),
    ];
    if let Some(end) = item.trailing.as_deref() {
        parts.push(if item.is_disclosure() {
            label("project-status", end)
                .control_style(ControlStyle {
                    text: theme.secondary,
                    ..Default::default()
                })
                .width(25)
        } else {
            label("project-status", "")
                .control_style(ControlStyle {
                    svg: Some(appearance::icon(icons::CHECK, "").bytes),
                    svg_size: Some(16),
                    text: theme.secondary,
                    ..Default::default()
                })
                .width(16)
                .height(16)
        });
    }
    row(parts).gap(8).padding_xy(8, 6).center_items()
}

impl Sidebar {
    pub(crate) fn hero_picker_open(&self) -> bool {
        self.picker
            .as_ref()
            .is_some_and(|picker| picker.hero.is_some())
    }

    fn hero_allowed(&self, key: u64) -> bool {
        !self.dock.page.away()
            && self.threads[&self.current].key == key
            && !self.threads[&self.current].reply.has_messages()
            && self.can_choose_project()
            && self
                .live
                .as_ref()
                .is_some_and(|live| !live.read_only_store())
    }

    pub(super) fn hero_trigger(&self, thread: &Thread) -> Action {
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.has_saved_projects() && !live.read_only_store())
        {
            Action::HeroProjects(thread.key)
        } else {
            Action::Projects
        }
    }

    pub(crate) fn clear_hero_project(&mut self, key: u64, cx: &mut Context<Action>) {
        if self.hero_allowed(key) && self.allows_general_chat() && self.picker.is_none() {
            self.set_project(None, cx);
        }
    }

    pub(crate) fn open_hero_picker(&mut self, key: u64, cx: &mut Context<Action>) {
        if !self.hero_allowed(key) {
            return;
        }
        let Some(anchor) = cx.button_anchor() else {
            return;
        };
        cx.cancel(READ);
        self.prompts.close();
        let menu = Menu {
            anchor,
            thread: key,
            expanded: HashSet::new(),
        };
        self.picker = Some(Picker {
            query: String::new(),
            choice: None,
            rows: menu.rows(self, ""),
            browser: None,
            links: None,
            hero: Some(Box::new(menu)),
        });
        cx.focus("project-filter");
    }

    pub(crate) fn filter_projects(&mut self, query: String) {
        let Some(mut picker) = self.picker.take() else {
            return;
        };
        if let Some(menu) = picker.hero.as_ref() {
            picker.rows = menu.rows(self, &query);
            picker.query = query;
        } else if picker.browser.is_none() && picker.links.is_none() {
            picker = Picker::new(
                &self.projects,
                &self.project_marks,
                query,
                self.dock.page == crate::dock::Page::Tasks,
            );
        }
        self.picker = Some(picker);
    }

    pub(crate) fn pick_hero_choice(&mut self, id: u64, cx: &mut Context<Action>) {
        let Some(picker) = self.picker.as_ref() else {
            return;
        };
        let Some(menu) = picker.hero.as_ref() else {
            return;
        };
        if !self.hero_allowed(menu.thread) {
            return self.close_picker(cx);
        }
        let Some(row) = picker.rows.position(id) else {
            return;
        };
        if id == ADD {
            cx.emit(Action::Projects);
            return;
        }
        let Ok(index) = usize::try_from(id & !GROUP) else {
            return;
        };
        let Some(project) = self.projects.get(index) else {
            return;
        };
        if id & GROUP == 0 {
            if picker.rows.items()[row].tooltip.as_deref() == Some(project.path.as_str()) {
                self.set_project(Some(index), cx);
            }
            return;
        }
        let key = self.folders.group(&project.path);
        let menu = self
            .picker
            .as_mut()
            .and_then(|picker| picker.hero.as_mut())
            .expect("checked menu");
        if !menu.expanded.remove(key) {
            menu.expanded.insert(key.to_owned());
        }
        self.filter_projects(String::new());
        cx.focus("project-filter");
    }
}
