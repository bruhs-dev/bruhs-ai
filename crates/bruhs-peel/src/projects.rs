pub(super) mod art;
mod browser;
mod hero;
pub mod links;
mod sources;
use super::{appearance, icons, tokens, Action, Sidebar, Thread};
pub(super) use browser::{Event, READ};
use peel::{
    button, column, heading, input, label, list_box, row, spacer, Context, ControlStyle, Dialog,
    Item, Rect, Rows, View,
};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub(super) struct Project {
    pub name: String,
    pub path: String,
}

pub(super) struct Picker {
    query: String,
    choice: Option<sources::Choice>,
    hero: Option<Box<hero::Menu>>,
    rows: Rows,
    browser: Option<browser::Browser>,
    links: Option<Box<links::Page>>,
}

impl Picker {
    pub fn new(
        projects: &[Project],
        marks: &art::Marks,
        query: String,
        folders_only: bool,
    ) -> Self {
        let needle = query.trim().to_lowercase();
        let rows = Rows::new((0u64..).zip(projects).filter_map(|(id, project)| {
            if folders_only && project.path.is_empty() {
                return None;
            }
            if !needle.is_empty()
                && !project.name.to_lowercase().contains(&needle)
                && !project.path.to_lowercase().contains(&needle)
            {
                return None;
            }
            let row = Item::new(id, project.name.as_str()).detail(project.path.as_str());
            Some(match marks.folder(&project.path) {
                Some(mark) => row.detail_mark(mark, None),
                None => row,
            })
        }))
        .expect("project IDs are unique");
        Self {
            query,
            rows,
            choice: None,
            hero: None,
            browser: None,
            links: None,
        }
    }

    fn view(&self, can_clear: bool, tasks: bool, linked: bool, can_clone: bool) -> View<Action> {
        if let Some(browser) = &self.browser {
            return browser.view(can_clone);
        }
        let list = if self.rows.items().is_empty() {
            let empty = if self.query.trim().is_empty() {
                "No projects yet"
            } else {
                "No matching projects"
            };
            label("empty-projects", empty)
        } else {
            list_box("projects", "Projects", self.rows.clone(), |id| {
                Action::SetProject(Some(id))
            })
            .wrap_navigation()
        };
        let mut buttons = vec![button(
            "browse-project",
            "Browse folders…",
            Action::Folder(Event::Browse),
        )
        .width(146)];
        if linked && !tasks {
            buttons.push(button("linked-projects", "Linked projects", links::start()).width(138));
        }
        if can_clear {
            buttons.push(
                button(
                    "clear-project",
                    if tasks { "General" } else { "Remove project" },
                    Action::SetProject(None),
                )
                .width(138),
            );
        }
        let mut controls = vec![
            input(
                "project-filter",
                "Search projects",
                &self.query,
                Action::FilterProjects,
            )
            .on_cancel(Action::CloseProjects)
            .navigates("projects")
            .height(32),
            list,
            row(buttons).height(32),
        ];
        if can_clone {
            controls.insert(1, browser::clone::open());
        }
        column(controls)
    }
}

impl Sidebar {
    pub(super) fn allows_general_chat(&self) -> bool {
        self.live
            .as_ref()
            .is_none_or(|live| live.general_home.is_some())
    }

    pub(super) fn working_directory(&self, project: Option<usize>) -> Option<String> {
        match project {
            Some(i) => Some(self.projects[i].path.clone()),
            None => self.live.as_ref()?.general_home.clone(),
        }
    }

    pub(super) fn can_choose_project(&self) -> bool {
        self.live
            .as_ref()
            .is_none_or(|live| live.can_change_project(self.threads[&self.current].key))
    }

    pub(super) fn project_dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        let picker = self.picker.as_ref()?;
        if let Some(menu) = &picker.hero {
            return Some(menu.dialog(picker, bounds));
        }
        if let Some(dialog) = picker.links.as_deref().and_then(|page| {
            page.scheduled_workspace(bounds)
                .or_else(|| page.workspace(bounds, self))
        }) {
            return Some(dialog);
        }
        let form = picker.browser.as_ref().and_then(|b| b.clone_form.as_ref());
        let tasks = self.uses_workspace_picker();
        let sources = (cfg!(target_os = "macos")
            && !tasks
            && picker.browser.is_none()
            && picker.links.is_none())
        .then(|| self.sources());
        let width = (bounds.width - 24.).clamp(
            0.,
            if form.is_some() || sources.is_some() {
                576.
            } else {
                640.
            },
        );
        let desired = if let Some(options) = &sources {
            Self::sources_height(picker, options.len())
        } else {
            form.map_or(460., browser::clone::Form::height)
        };
        let height = (bounds.height - 36.).clamp(0., desired);
        let can_clear =
            tasks || self.allows_general_chat() && self.threads[&self.current].project.is_some();
        Some(Dialog {
            bounds: Rect {
                x: (bounds.width - width) / 2.,
                y: (bounds.height - height) / 2.,
                width,
                height,
            },
            body: if form.is_some() {
                column([
                    heading("project-title", "Clone repository").height(28),
                    picker.view(false, false, false, false),
                ])
                .gap(10)
            } else if let Some(options) = sources {
                Self::project_sources(picker, options, height, desired)
            } else if let Some(page) = &picker.links {
                page.view(self.linked_send_shortcut())
            } else {
                column([
                    row([
                        label("project-title", "Choose project folder"),
                        button("cancel-project", "Cancel", Action::CloseProjects).width(80),
                    ])
                    .height(32)
                    .center_items(),
                    picker.view(
                        can_clear,
                        tasks,
                        self.has_linked_projects(),
                        self.offers_clone(),
                    ),
                ])
            }
            .padding(12)
            .background(appearance::theme().surface)
            .corner_radius(12),
            dismiss: if form.is_some() {
                browser::clone::cancel()
            } else if picker.links.is_some() {
                links::back()
            } else {
                Action::CloseProjects
            },
        })
    }

    pub(super) fn close_picker(&mut self, cx: &mut Context<Action>) {
        cx.cancel(READ);
        self.picker = None;
        cx.focus(match self.dock.page {
            crate::dock::Page::Tasks => "task-folder",
            crate::dock::Page::Knowledge if cfg!(target_os = "macos") => "knowledge-folder",
            _ => "draft",
        });
    }

    pub(super) fn set_project(&mut self, index: Option<usize>, cx: &mut Context<Action>) {
        if self.uses_workspace_picker() {
            let knowledge = self.dock.page == crate::dock::Page::Knowledge;
            if knowledge && (self.picker.is_none() || !self.knowledge_picker_available()) {
                return;
            }
            self.choose_task_folder(index, cx);
            if knowledge {
                self.refresh_knowledge_project();
            }
            return;
        }
        if !self.can_choose_project()
            || (!self.allows_general_chat() && index.is_none())
            || index.is_some_and(|i| i >= self.projects.len())
        {
            return;
        }
        let directory = self.working_directory(index);
        let thread = self
            .threads
            .get_mut(&self.current)
            .expect("current conversation");
        if thread.project != index {
            if let Some(live) = &mut self.live {
                live.change_project(thread.key);
            }
            thread.reply.place_mut().reset();
            thread.project = index;
            thread.chips.clear();
            thread.reply.set_project_path(directory);
            self.resolve_roles();
            self.save_thread_project(cx);
            self.panel_project_changed(cx);
            self.check_account(cx);
            self.refresh();
        }
        self.close_picker(cx);
    }

    pub(super) fn project_icon_only(pane_width: f64) -> bool {
        cfg!(target_os = "macos") && pane_width < 480.
    }

    pub(super) fn project_crumb(&self, current: &Thread, pane_width: f64) -> View<Action> {
        let project = self.project_label(current);
        let title = if project.is_empty() {
            "Add project"
        } else {
            project
        };
        let name = if project.is_empty() {
            title.to_owned()
        } else {
            format!("{project}, choose project folder")
        };
        let icon = appearance::icon(icons::FOLDER, "").bytes;
        let can_choose = self.can_choose_project();
        let enabled_name = if can_choose {
            name
        } else {
            format!("{title} (project locked)")
        };
        let ink = peel::TextStyle {
            foreground: if cfg!(target_os = "macos") {
                Some(peel::Rgb::from_hex(appearance::prose().palette.text[3]))
            } else {
                appearance::theme().secondary.foreground
            },
            ..appearance::theme().body
        };
        if Self::project_icon_only(pane_width) {
            return button("project-crumb", enabled_name, Action::Projects)
                .enabled(can_choose)
                .height(32)
                .control_style(ControlStyle {
                    text: ink,
                    ..Default::default()
                })
                .icon(icon);
        }
        let width = if cfg!(target_os = "macos") {
            25 + 8 * u16::try_from(title.width().min(20)).expect("bounded")
        } else if pane_width < 620. {
            104
        } else {
            138
        };
        button("project-crumb", title, Action::Projects)
            .enabled(can_choose)
            .width(width)
            .height(32)
            .control_style(ControlStyle {
                text: ink,
                svg: Some(icon),
                svg_spacing: 2,
                accessibility_label: Some(enabled_name),
                ..Default::default()
            })
    }

    pub(crate) fn checkout_label<'a>(&'a self, project: &'a Project) -> &'a str {
        self.dock
            .board
            .checkout_title(&project.path)
            .unwrap_or(&project.name)
    }

    pub(super) fn project_label(&self, thread: &Thread) -> &str {
        if thread.is_scratch() {
            "Scratch"
        } else {
            thread
                .project
                .map_or("", |index| self.checkout_label(&self.projects[index]))
        }
    }

    pub(super) fn project_name(&self, thread: &Thread) -> &str {
        thread
            .project
            .map_or("", |index| self.projects[index].name.as_str())
    }

    fn live_heading(&self, thread: &Thread, name: &str, pane_width: f64) -> View<Action> {
        let available = (pane_width - 24.).min(f64::from(tokens::TRANSCRIPT_MAX_WIDTH));
        let stacked = available < 360. || (available < 440. && name.width() > 8);
        let text = peel::TextStyle {
            size: if stacked { 18 } else { tokens::CHAT_HERO_SIZE },
            ..appearance::theme().heading
        };
        let project = button("hero-project", name, self.hero_trigger(thread))
            .control_style(ControlStyle {
                text,
                accessibility_label: Some(format!("Change project, {name}")),
                ..Default::default()
            })
            .height(30);
        let suffix = heading("hero-suffix", tokens::CHAT_HERO_PROJECT_SUFFIX)
            .control_style(ControlStyle {
                text,
                ..Default::default()
            })
            .width(16)
            .height(26);
        let text_width = |label: &str| {
            let chars = u32::try_from(label.width().min(64)).expect("bounded");
            u16::try_from((chars * u32::from(text.size) * 62).div_ceil(100))
                .expect("bounded heading width")
        };
        let width = (text_width(name) + 4).max(44);
        let prefix_width = if stacked {
            0
        } else {
            text_width(tokens::CHAT_HERO_PROJECT_PREFIX)
        };
        let fits = f64::from(width + prefix_width + 16) <= available;
        let mut parts = Vec::new();
        if fits {
            parts.push(spacer());
        }
        if !stacked {
            parts.push(
                heading("hero", tokens::CHAT_HERO_PROJECT_PREFIX)
                    .width(prefix_width)
                    .height(26),
            );
        }
        let trigger = column([
            project,
            spacer()
                .height(1)
                .background(peel::Rgb::from_hex(appearance::prose().palette.text[4])),
        ])
        .gap(0)
        .height(31);
        parts.push(if fits { trigger.width(width) } else { trigger });
        parts.push(suffix);
        if fits {
            parts.push(spacer());
        }
        let line = row(parts).gap(0).center_items().height(32);
        let title = if stacked {
            let prefix = heading("hero", tokens::CHAT_HERO_PROJECT_PREFIX.trim_end())
                .control_style(ControlStyle {
                    text,
                    centered: true,
                    ..Default::default()
                })
                .height(26);
            column([prefix, line]).gap(2).height(60)
        } else {
            line
        };
        if !self.allows_general_chat()
            || self
                .live
                .as_ref()
                .is_some_and(|live| live.read_only_store())
        {
            return title;
        }
        let clear = button(
            "hero-clear-project",
            "or start without a project",
            Action::HeroClear(thread.key),
        )
        .control_style(ControlStyle {
            accessibility_label: Some("Start without a project".to_owned()),
            text: peel::TextStyle {
                foreground: appearance::theme().secondary.foreground,
                ..appearance::theme().body
            },
            ..Default::default()
        })
        .width(228);
        column([title, row([spacer(), clear, spacer()]).gap(0).height(32)])
            .gap(0)
            .height(if stacked { 107 } else { 79 })
    }

    pub(super) fn hero(&self, thread: &Thread, pane_width: f64) -> View<Action> {
        if let Some(index) = thread.project {
            let project = &self.projects[index];
            if self.live.is_some() && self.can_choose_project() {
                return self.live_heading(thread, self.checkout_label(project), pane_width);
            }
            let title = format!(
                "{}{}{}",
                tokens::CHAT_HERO_PROJECT_PREFIX,
                project.name,
                tokens::CHAT_HERO_PROJECT_SUFFIX
            );
            if self.live.is_some() {
                return heading("hero", title).height(32);
            }
            let controls = row([
                spacer(),
                button("choose", "Change project", Action::Projects).width(150),
                button(
                    "clear-project",
                    "Start without a project",
                    Action::SetProject(None),
                )
                .width(218),
                spacer(),
            ]);
            column([heading("hero", title), controls.height(32)]).height(76)
        } else {
            let choose = button(
                "choose",
                tokens::CHAT_CHOOSE_PROJECT,
                self.hero_trigger(thread),
            )
            .enabled(self.can_choose_project())
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: appearance::theme().secondary.foreground,
                    ..appearance::theme().body
                },
                ..Default::default()
            });
            let title = heading("hero", tokens::CHAT_HERO_GENERAL).control_style(ControlStyle {
                text: peel::TextStyle {
                    size: tokens::CHAT_HERO_SIZE,
                    ..appearance::theme().heading
                },
                centered: true,
                ..Default::default()
            });
            let (leading, height) = if cfg!(target_os = "macos") {
                (4, 79)
            } else {
                (1, 76)
            };
            column([
                spacer().height(leading),
                title.height(29),
                row([spacer(), choose.width(147), spacer()])
                    .gap(0)
                    .height(32),
            ])
            .gap(0)
            .height(height)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{snapshot, EpochMs};
    use peel::{Input, Session, Shortcut};

    #[test]
    fn sidebar_project_header_changes_the_open_chat_without_losing_history_or_draft() {
        let data = br#"{"idle_settle_days":0,
            "recent_projects":[{"name":"Chosen","path":"/fixture/chosen"}],
            "threads":[{"id":"t","title":"Architecture discussion","project_name":"",
                "messages":[{"role":"user","content":"Keep this decision"}]}]}"#;
        let mut ui = Session::new(snapshot::decode(data, EpochMs::now()).unwrap(), 1280., 740.);
        assert!(ui.input("draft", Input::Edit("Build this design".into())));
        assert!(ui.input("project-crumb", Input::Activate));
        assert!(ui.dialog_bounds().is_some());
        assert!(!ui.input("new", Input::Activate));
        assert_eq!(ui.take_focus(), Some("project-filter"));
        assert!(ui.input("project-filter", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert_eq!(ui.model().current, "t");
        assert_eq!(ui.model().threads.len(), 1);
        let thread = &ui.model().threads["t"];
        assert_eq!(thread.draft, "Build this design");
        assert_eq!(ui.model().project_name(thread), "Chosen");
        assert!(thread
            .reply
            .snapshot(Some(thread.key))
            .text()
            .contains("Keep this decision"));
        assert!(ui.input("project-crumb", Input::Activate));
        assert!(ui.input("clear-project", Input::Activate));
        assert!(ui.model().threads["t"].project.is_none());
        assert!(ui.model().scope.is_empty());
        assert_eq!(ui.model().threads["t"].draft, "Build this design");
    }

    #[test]
    fn sidebar_project_picker_does_not_read_imported_paths_or_leak_input() {
        let data = br#"{"threads":[{"id":"t","title":"Title","project_name":"Repo",
            "project_path":"/untrusted","messages":[]}]}"#;
        let mut ui = Session::new(snapshot::decode(data, EpochMs::now()).unwrap(), 1280., 740.);
        assert!(ui.input("choose", Input::Activate));
        assert!(ui.take_requests().is_empty());
        assert!(!ui.input("draft", Input::Edit("behind the picker".into())));
        assert!(!ui.shortcut(
            Shortcut::character('n', false, false),
            Some("project-filter")
        ));
        assert!(ui.input("project-filter", Input::Cancel));
        assert_eq!(ui.model().current, "t");
        assert!(ui.model().threads["t"].draft.is_empty());
    }

    #[test]
    fn sidebar_project_picker_distinguishes_no_projects_from_no_matches() {
        let data = br#"{"threads":[{"id":"t","title":"Title","project_name":"","messages":[]}]}"#;
        let mut ui = Session::new(snapshot::decode(data, EpochMs::now()).unwrap(), 1280., 740.);
        assert!(ui.model().projects.is_empty());
        assert!(ui.input("choose", Input::Activate));
        let empty = |ui: &Session<_>| ui.node("empty-projects").unwrap().control.name().to_owned();
        assert_eq!(empty(&ui), "No projects yet");
        assert!(ui.node("browse-project").is_some());
        assert!(ui.input("project-filter", Input::Edit("  ".into())));
        assert_eq!(empty(&ui), "No projects yet");
        assert!(ui.input("project-filter", Input::Edit("repo".into())));
        assert_eq!(empty(&ui), "No matching projects");
        assert!(ui.input("project-filter", Input::Edit(String::new())));
        assert_eq!(empty(&ui), "No projects yet");
    }

    #[test]
    fn sidebar_project_picker_uses_stable_locations_and_keeps_the_draft() {
        let json = serde_json::json!({"idle_settle_days":0,
            "recent_projects":[{"name":"Peel", "path":"/one"}, {"name":"Peel", "path":"/two"}, {"name":"Other", "path":"/three"}],
            "threads":[
            {"id":"a","title":"General","project_name":"","messages":[]},
            {"id":"b","title":"First","project_name":"Previous","project_path":"/one","messages":[]},
            {"id":"c","title":"Second","project_name":"Peel","project_path":"/two","messages":[]},
            {"id":"d","title":"Third","project_name":"Peel","project_path":"/two","messages":[]}
        ]});
        let model = snapshot::decode(&serde_json::to_vec(&json).unwrap(), EpochMs::now()).unwrap();
        let mut ui = Session::new(model, 1280., 740.);
        assert_eq!(ui.model().projects.len(), 3);
        assert_eq!(ui.model().project_name(&ui.model().threads["b"]), "Peel");
        assert!(ui.input("draft", Input::Edit("keep me".into())));
        assert!(ui.input("choose", Input::Activate));
        assert_eq!(ui.take_focus(), Some("project-filter"));
        assert!(ui.input("project-filter", Input::Edit("missing".into())));
        assert!(ui.node("empty-projects").is_some());
        assert!(!ui.input("project-filter", Input::Activate));
        assert!(ui.input("project-filter", Input::Edit("TWO".into())));
        assert!(!ui.input("projects", Input::Open(0)));
        assert!(ui.input("project-filter", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert_eq!(ui.model().threads["a"].project, Some(1));
        assert_eq!(
            ui.node("hero").unwrap().control.name(),
            format!("{}Peel?", bruhs_ui::tokens::CHAT_HERO_PROJECT_PREFIX)
        );
        assert!(ui.input("choose", Input::Activate));
        assert!(ui.input("project-filter", Input::Cancel));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(ui.shortcut(Shortcut::character('n', false, false), Some("draft")));
        assert_eq!(ui.model().threads[&ui.model().current].project, Some(1));
        assert!(ui.input("clear-project", Input::Activate));
        assert!(ui.model().threads[&ui.model().current].project.is_none());
        assert_eq!(ui.model().threads["a"].draft, "keep me");
        assert_eq!(ui.model().threads["a"].project, Some(1));
        assert!(ui.input("choose", Input::Activate));
        assert!(!ui.input("threads", Input::Open(0)));
        assert!(ui.dismiss_dialog());
        assert!(ui.input("threads", Input::Open(0)));
        assert!(ui.node("projects").is_none());
        assert!(!ui.input("projects", Input::Open(0)));
    }
}
