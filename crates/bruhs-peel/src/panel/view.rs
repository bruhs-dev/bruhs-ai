pub(super) mod patch;
#[cfg(target_os = "macos")]
mod tabs;
use super::{review::Find, Action, Event, Panel, Sidebar, Tool};
use crate::{appearance, icons};
use bruhs_models::{
    logic::layout,
    num::{ToFloatLossy, ToIntSaturating},
};
use peel::{
    button, column, document, label, list_box, row, spacer, ControlStyle, Dialog, Rect, Rgb,
    TextStyle, View,
};

impl Tool {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Launcher => "panel-launcher",
            Self::Terminal => "panel-terminal",
            Self::Diff => "panel-diff",
            Self::Preview => "panel-preview",
            Self::Tasks => "panel-tasks",
            Self::Files => "panel-files",
            Self::File => "panel-file",
            Self::Pull => "panel-pull",
        }
    }
    #[cfg(not(target_os = "macos"))]
    fn tab_width(self) -> u16 {
        match self {
            Self::Terminal => 96,
            Self::File => 136,
            Self::Diff => 66,
            _ => 73,
        }
    }

    fn icon(self) -> &'static [u8] {
        let path = match self {
            Self::Terminal => icons::TERMINAL,
            Self::Diff => icons::FILE_DIFF,
            Self::Preview => icons::GLOBE,
            Self::Tasks => icons::ACTIVITY,
            Self::Files => icons::FOLDER,
            Self::File => icons::FILE,
            Self::Pull => icons::GIT_PULL_REQUEST,
            Self::Launcher => unreachable!("launcher has no tab"),
        };
        appearance::icon(path, "").bytes
    }

    fn letter(self) -> char {
        match self {
            Tool::Terminal => 'S',
            Tool::Diff => 'D',
            Tool::Preview => 'P',
            Tool::Tasks => 'T',
            Tool::Files => 'F',
            Tool::File => 'O',
            Tool::Pull => 'R',
            Tool::Launcher => unreachable!(),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Launcher => "Open a surface",
            Self::Terminal => "Terminal",
            Self::Diff => "Diff",
            Self::Preview => "Preview",
            Self::Tasks => "Tasks",
            Self::Files => "Files",
            Self::File => "Open file",
            Self::Pull => "Pull request",
        }
    }
}
fn panel_button(key: &'static str, text: &str, event: Event) -> View<Action> {
    button(key, text, Action::Panel(event)).height(28)
}
impl Panel {
    pub(super) fn resize(&mut self, event: peel::DividerEvent) -> bool {
        use peel::DividerEvent::*;
        if self.docked() == 0 {
            return false;
        }
        match event {
            Hover(inside) => self.hovered = inside,
            Press(x) => {
                self.drag = Some(super::Drag {
                    origin: x,
                    width: self.width,
                    proposed: None,
                })
            }
            Move(x) => {
                if let Some(drag) = &mut self.drag {
                    let delta = f64::from(x) - f64::from(drag.origin);
                    if delta != 0. || drag.proposed.is_some() {
                        drag.proposed = Some(f64::from(drag.width) - delta);
                    }
                }
            }
            Release => {
                if self.drag.take().is_some_and(|drag| drag.proposed.is_some()) {
                    let width = f64::from(self.width)
                        .max(bruhs_models::logic::layout::RIGHT_PANEL_MIN_WIDTH);
                    if self.preferred_width != Some(width) {
                        self.preferred_width = Some(width);
                        return true;
                    }
                }
            }
            Cancel => {
                self.drag = None;
                self.hovered = false;
            }
        }
        false
    }

    pub fn prepare(&mut self, bounds: Rect, sidebar: f64) {
        self.bounds = bounds;
        self.overlay = self.open && bounds.width < layout::MD_BREAKPOINT;
        if !self.open || self.overlay {
            self.drag = None;
            self.hovered = false;
        }
        let desired = self
            .drag
            .as_ref()
            .and_then(|drag| drag.proposed)
            .or(self.preferred_width)
            .unwrap_or(layout::RIGHT_PANEL_DEFAULT_WIDTH);
        self.width = if !self.open {
            0
        } else if self.overlay {
            (bounds.width * 0.88).min(384.).round().to_u16_saturating()
        } else {
            layout::docked_panel_width(desired, bounds.width, sidebar)
                .round()
                .to_u16_saturating()
        };
    }

    #[cfg(not(target_os = "macos"))]
    fn visible_tabs(&self) -> &[Tool] {
        let room = usize::from(self.width.saturating_sub(138) / 86).max(1);
        let end = self
            .tabs
            .iter()
            .position(|&t| t == self.active)
            .map_or(0, |i| i + 1);
        let start = end.saturating_sub(room);
        &self.tabs[start..(start + room).min(self.tabs.len())]
    }

    fn tab_title(&self, tool: Tool) -> &str {
        if tool == Tool::Pull {
            self.pull
                .as_ref()
                .map_or(tool.name(), |pull| pull.tab.as_str())
        } else if tool == Tool::File {
            self.file
                .as_ref()
                .and_then(|file| file.label().rsplit('/').next())
                .unwrap_or("File")
        } else {
            tool.name()
        }
    }

    fn tools(&self, terminal: bool) -> impl Iterator<Item = Tool> + '_ {
        [
            Tool::Terminal,
            Tool::Diff,
            Tool::Tasks,
            Tool::Preview,
            Tool::Files,
            Tool::File,
            Tool::Pull,
        ]
        .into_iter()
        .filter(move |tool| match tool {
            Tool::Terminal => terminal,
            Tool::File => self.file.is_some(),
            Tool::Pull => self.pull.is_some(),
            _ => true,
        })
    }

    pub(super) fn additional_tools(&self, terminal: bool) -> impl Iterator<Item = Tool> + '_ {
        #[cfg(target_os = "macos")]
        let visible = &self.tabs;
        #[cfg(not(target_os = "macos"))]
        let visible = self.visible_tabs();
        self.tools(terminal)
            .filter(move |tool| !visible.contains(tool))
    }

    #[cfg(not(target_os = "macos"))]
    fn header(&self, terminal: bool) -> View<Action> {
        let theme = appearance::theme();
        let mut tabs = Vec::new();
        if self.active != Tool::Launcher {
            for &tool in self.visible_tabs() {
                let title = self.tab_title(tool);
                let active = tool == self.active;
                let palette = appearance::prose().palette;
                let mut tab = panel_button(tool.key(), title, Event::Open(tool))
                    .height(24)
                    .width(tool.tab_width())
                    .control_style(ControlStyle {
                        text: TextStyle {
                            foreground: Some(Rgb::from_hex(
                                palette.text[if active { 0 } else { 3 }],
                            )),
                            ..appearance::small_label()
                        },
                        svg: Some(tool.icon()),
                        svg_size: Some(12),
                        svg_spacing: 2,
                        text_padding: Some((9, 0)),
                        leading: true,
                        ..Default::default()
                    });
                if active {
                    tab = tab.background(theme.selection).corner_radius(4);
                }
                tabs.push(tab);
            }
            if self.width >= 270 {
                tabs.push(
                    panel_button("panel-remove", "Close tab", Event::Remove(self.active))
                        .width(70)
                        .height(24)
                        .icon(appearance::icon(icons::CLOSE, "").bytes),
                );
            }
        }
        if self.additional_tools(terminal).next().is_some() {
            tabs.push(
                panel_button("panel-add", "Add tool", Event::Add)
                    .width(62)
                    .height(24)
                    .icon(appearance::icon(icons::PLUS, "").bytes),
            );
        }
        tabs.push(spacer());
        tabs.push(
            panel_button("panel-close", "Close panel", Event::Close)
                .width(82)
                .height(24)
                .icon(appearance::icon(icons::CLOSE, "").bytes),
        );
        row(tabs).height(43).padding(8).gap(4).center_items()
    }

    fn launcher(&self, terminal: bool) -> View<Action> {
        let theme = appearance::theme();
        let palette = appearance::prose().palette;
        let narrow = cfg!(target_os = "macos") && self.width < 178;
        let heading = if narrow { 44 } else { 24 };
        let mut tools = vec![
            label(
                "panel-launcher",
                if narrow {
                    "Open a\nsurface"
                } else {
                    "Open a surface"
                },
            )
            .height(heading)
            .control_style(ControlStyle {
                centered: true,
                wrap_label: narrow,
                accessibility_label: narrow.then(|| "Open a surface".to_owned()),
                text: TextStyle {
                    size: 14,
                    ..theme.body
                },
                ..Default::default()
            }),
            spacer().height(4),
        ];
        for tool in self.tools(terminal) {
            let key = tool.letter();
            let hint = match tool {
                Tool::Terminal => "hint-terminal",
                Tool::Diff => "hint-diff",
                Tool::Preview => "hint-preview",
                Tool::Tasks => "hint-tasks",
                Tool::Files => "hint-files",
                Tool::File => "hint-file",
                Tool::Pull => "hint-pull",
                Tool::Launcher => unreachable!(),
            };
            tools.push(
                row([
                    spacer().width(if narrow { 14 } else { 4 }),
                    panel_button(tool.key(), tool.name(), Event::Open(tool))
                        .height(32)
                        .access_key("panel-launcher", key)
                        .focus_group("panel-launcher-options")
                        .control_style(ControlStyle {
                            #[cfg(target_os = "macos")]
                            return_activates: true,
                            text: TextStyle {
                                foreground: Some(Rgb::from_hex(palette.text[2])),
                                size: 14,
                                ..theme.body
                            },
                            svg: Some(tool.icon()),
                            svg_spacing: 8,
                            leading: true,
                            accessibility_label: Some(format!("Open {} ({key})", tool.name())),
                            ..Default::default()
                        }),
                    label(hint, key.to_string())
                        .width(20)
                        .height(18)
                        .background(Rgb::from_hex(palette.surface[2]))
                        .corner_radius(4)
                        .control_style(ControlStyle {
                            text: TextStyle {
                                size: 11,
                                ..theme.body
                            },
                            centered: true,
                            ..Default::default()
                        }),
                    spacer().width(4),
                ])
                .gap(4)
                .height(32)
                .center_items(),
            );
        }
        let count = u16::try_from(tools.len() - 2).expect("bounded panel tools");
        let margin = if cfg!(target_os = "macos") && self.width < 240 {
            12
        } else {
            48
        };
        column([
            spacer(),
            column(tools)
                .width(self.width.saturating_sub(margin).min(320))
                .height(heading + 8 + count * 36)
                .gap(4),
            spacer(),
        ])
        .center_items()
        .gap(0)
    }

    fn task_list(&self) -> View<Action> {
        let Some(snapshot) = &self.tasks else {
            return label("panel-loading", "Loading tasks…");
        };
        if snapshot.tasks.is_empty() {
            let theme = appearance::theme();
            let outline = appearance::outline(&theme, theme.window);
            let action = panel_button("panel-start", "Start conversation", Event::StartChat)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: theme.body.foreground,
                        ..appearance::small_action()
                    },
                    ..Default::default()
                })
                .background(theme.window)
                .corner_radius(7);
            column([
                spacer(),
                label("panel-no-tasks", "No background tasks")
                    .height(18)
                    .control_style(ControlStyle {
                        centered: true,
                        text: TextStyle {
                            font: appearance::prose().strong,
                            ..theme.body
                        },
                        ..Default::default()
                    }),
                column([action])
                    .padding(1)
                    .height(28)
                    .width(156)
                    .background(outline.border.unwrap_or(theme.surface))
                    .corner_radius(8),
                spacer(),
            ])
            .gap(8)
            .center_items()
            .padding(2)
        } else {
            self.task_rows(snapshot)
        }
    }

    fn task_rows(&self, snapshot: &super::Snapshot) -> View<Action> {
        let mut body = vec![list_box(
            "panel-task-list",
            "Background tasks",
            self.rows.clone(),
            |id| Action::Panel(Event::Expand(id)),
        )
        .on_context_menu(|row, key| Action::Panel(Event::TaskCommand(row, key)))];
        if let Some(error) = &self.error {
            body.push(label("panel-error", error).height(36));
        }
        if let Some((log, task)) = self.log.as_ref().zip(
            self.expanded
                .as_ref()
                .and_then(|id| snapshot.tasks.iter().find(|t| &t.id == id)),
        ) {
            body.push(
                document("panel-log", "Task log", log.snapshot().start_at_top(true)).height(128),
            );
            body.push(if task.running {
                panel_button("panel-stop", "Stop", Event::Stop(task.id.clone()))
                    .accessibility(format!("Stop {}", task.label))
            } else {
                panel_button("panel-dismiss", "Dismiss", Event::Dismiss(task.id.clone()))
                    .accessibility(format!("Dismiss {}", task.label))
            });
        }
        column(body).gap(4).padding(8)
    }

    fn review_controls(&self, body: &mut Vec<View<Action>>) {
        use bruhs_models::logic::review::DiffReviewFilter as Filter;
        let theme = appearance::theme();
        let chip = |key, filter: Filter| {
            let view = panel_button(key, filter.label(), Event::Filter(filter))
                .height(24)
                .control_style(ControlStyle {
                    text: appearance::small_action(),
                    ..Default::default()
                });
            if filter == self.changes.filter {
                view.background(theme.selection).corner_radius(5)
            } else {
                view
            }
        };
        let all = chip("panel-all", Filter::All);
        let code = chip("panel-code", Filter::Code);
        let tests = chip("panel-tests", Filter::Tests);
        let docs = chip("panel-docs", Filter::Docs);
        let n = self.rows.items().len();
        let count = label(
            "panel-viewed",
            format!("{} of {n} viewed", self.changes.viewed),
        )
        .control_style(ControlStyle {
            text: appearance::small_label(),
            ..Default::default()
        })
        .height(22);
        let fold = panel_button(
            "panel-fold",
            if self.changes.expand {
                "Expand all"
            } else {
                "Collapse all"
            },
            Event::FoldAll,
        )
        .height(24)
        .control_style(ControlStyle {
            text: appearance::small_action(),
            ..Default::default()
        });
        if self.width >= 496 && n > 0 {
            body.push(
                row([
                    all.width(50),
                    code.width(54),
                    tests.width(58),
                    docs.width(54),
                    spacer(),
                    count.width(118),
                    fold.width(108),
                ])
                .height(28)
                .gap(2)
                .center_items(),
            );
        } else {
            if self.width < 240 {
                body.push(row([all, code]).height(24).gap(2));
                body.push(row([tests, docs]).height(24).gap(2));
            } else {
                body.push(row([all, code, tests, docs]).height(24).gap(2));
            }
            if n == 0 {
                self.find_bar(body);
                return;
            }
            if self.width < 240 {
                body.extend([count, fold]);
            } else {
                body.push(row([count, fold.width(108)]).height(24).center_items());
            }
        }
        self.find_bar(body);
        let row_height = if cfg!(target_os = "macos") { 30 } else { 40 };
        let limit = if self.bounds.height < 520. { 1 } else { 3 };
        let visible = u16::try_from(n.min(limit)).expect("bounded file rows");
        let height = row_height * visible + 2;
        let files = list_box(
            "panel-review",
            "Files. Enter to fold or expand, Space to mark viewed or unviewed",
            self.rows.clone(),
            |id| Action::Panel(Event::Review(id, "toggle-fold")),
        )
        .active_row(self.changes.active)
        .on_check(|id, checked| {
            Action::Panel(Event::Review(id, if checked { "view" } else { "unview" }))
        })
        .on_context_menu(|id, key| Action::Panel(Event::Review(id, key)))
        .height(height);
        let files = if self.changes.find.open() {
            files.preview_row(self.changes.find.path_hit())
        } else {
            files
        };
        use super::editor::Command;
        let (title, command) = if n == 1 {
            ("Open", Command::Open(self.rows.items()[0].id))
        } else {
            ("Open…", Command::Files(self.rows.items()[0].id))
        };
        let open = panel_button("panel-open-editor", title, Event::Editor(command))
            .height(24)
            .control_style(ControlStyle {
                text: appearance::small_action(),
                accessibility_label: Some(if n == 1 {
                    format!("Open {} in editor", self.rows.items()[0].label)
                } else {
                    "Choose a file to open in editor".into()
                }),
                ..Default::default()
            });
        if self.width >= 300 {
            body.push(
                row([files, open.width(56)])
                    .background(theme.surface)
                    .height(height)
                    .gap(0)
                    .center_items(),
            );
            if !cfg!(target_os = "macos") {
                body.push(spacer().height(2));
            }
        } else {
            body.extend([files, open]);
        }
        if let Some(message) = &self.editor.status {
            body.push(label("panel-editor-status", message).height(28));
        }
    }

    fn find_bar(&self, body: &mut Vec<View<Action>>) {
        let search = &self.changes.find;
        if !search.open() {
            return;
        }
        let action = |find| Action::Panel(Event::Find(find));
        let field = peel::input(
            "panel-find",
            "Find in diff",
            search.query.clone(),
            |query| Action::Panel(Event::Find(Find::Query(query))),
        )
        .on_submit(action(Find::Step(true)))
        .on_shift_submit(action(Find::Step(false)))
        .on_cancel(action(Find::Close));
        let button = |key, caption, name: &str, event| {
            panel_button(key, caption, Event::Find(event))
                .height(24)
                .width(24)
                .control_style(ControlStyle {
                    accessibility_label: Some(name.into()),
                    ..Default::default()
                })
        };
        let field = if cfg!(target_os = "macos") && self.width >= 320 {
            field.plain_field().height(20)
        } else {
            field
        };
        let mut bar = Vec::new();
        if self.width < 320 {
            body.push(field);
        } else {
            bar.push(field);
        }
        let count = search.count();
        let count_width = (u16::try_from(count.len()).expect("bounded count") * 8 + 6).min(
            self.width
                .saturating_sub(if self.width < 320 { 112 } else { 212 }),
        );
        bar.extend([
            label("panel-find-count", count)
                .control_style(ControlStyle {
                    text: appearance::small_label(),
                    ..Default::default()
                })
                .width(count_width)
                .height(22),
            button("panel-find-prev", "↑", "Previous match", Find::Step(false)),
            button("panel-find-next", "↓", "Next match", Find::Step(true)),
            button("panel-find-close", "×", "Close find", Find::Close)
                .icon(appearance::icon(icons::CLOSE, "").bytes),
        ]);
        body.push(
            row(bar)
                .gap(8)
                .height(32)
                .center_items()
                .background(appearance::theme().surface),
        );
    }

    pub(super) fn project(&self) -> View<Action> {
        if cfg!(target_os = "macos") && self.active == Tool::Diff && self.width >= 360 {
            return self.wide_diff();
        }
        let mut header = Vec::new();
        let wide = self.active == Tool::Diff && self.width >= 496;
        let totals = wide && self.changes.available() && !self.rows.items().is_empty();
        if wide {
            let width = (u16::try_from(self.review.label.chars().take(60).count())
                .expect("capped title")
                * 8
                + 40)
                .min(self.width - if cfg!(target_os = "macos") { 230 } else { 412 });
            header.push(
                panel_button("panel-scope", &self.review.label, Event::Scopes)
                    .height(24)
                    .width(width),
            );
            if totals {
                header.push(
                    label("panel-note", &self.changes.totals)
                        .height(18)
                        .control_style(ControlStyle {
                            text: appearance::small_label(),
                            ..Default::default()
                        }),
                );
            } else {
                header.push(spacer());
            }
        }
        match self.active {
            Tool::Files => {
                if !self.directory.is_empty() {
                    header.push(panel_button("panel-up", "Up", Event::Up).width(38));
                }
                header.push(label(
                    "panel-path",
                    if self.directory.is_empty() {
                        "Project"
                    } else {
                        &self.directory
                    },
                ));
            }
            Tool::File => header.push(label(
                "panel-path",
                self.file.as_ref().map_or("", super::OpenFile::label),
            )),
            Tool::Diff => {
                let mac = cfg!(target_os = "macos");
                let title = if self.hide_whitespace {
                    "Show whitespace changes"
                } else {
                    "Hide whitespace changes"
                };
                let caption = if mac {
                    "¶"
                } else if self.width < 360 {
                    if self.hide_whitespace {
                        "Show WS"
                    } else {
                        "Hide WS"
                    }
                } else {
                    title
                };
                let mut whitespace = panel_button("panel-whitespace", caption, Event::Whitespace)
                    .height(24)
                    .control_style(ControlStyle {
                        text: appearance::small_action(),
                        accessibility_label: Some(title.into()),
                        ..Default::default()
                    });
                if self.hide_whitespace {
                    whitespace = whitespace
                        .background(appearance::theme().selection)
                        .corner_radius(5);
                }
                header.push(if mac || wide {
                    whitespace.width(if mac { 28 } else { 200 })
                } else {
                    whitespace
                });
                let mut wrap = panel_button(
                    "panel-wrap",
                    if self.unwrapped { "Wrap" } else { "Unwrap" },
                    Event::ToggleWrap,
                )
                .width(if mac { 28 } else { 64 })
                .height(24)
                .icon(appearance::icon(icons::WRAP_TEXT, "").bytes)
                .control_style(ControlStyle {
                    accessibility_label: Some(
                        if self.unwrapped {
                            "Enable line wrap"
                        } else {
                            "Disable line wrap"
                        }
                        .into(),
                    ),
                    ..Default::default()
                });
                if !self.unwrapped {
                    wrap = wrap
                        .background(appearance::theme().selection)
                        .corner_radius(5);
                }
                header.push(wrap);
            }
            _ => unreachable!(),
        }
        header.push(
            panel_button("panel-refresh", "Refresh", Event::Reload)
                .width(if wide && cfg!(target_os = "macos") {
                    28
                } else {
                    62
                })
                .icon(appearance::icon(icons::REFRESH, "").bytes),
        );
        let mut body = vec![row(header)
            .gap(4)
            .height(if wide { 24 } else { 32 })
            .center_items()];
        if self.active == Tool::Diff && !wide {
            body.insert(
                0,
                panel_button("panel-scope", &self.review.label, Event::Scopes),
            );
        }
        if self.active == Tool::Diff && !self.changes.available() {
            self.find_bar(&mut body);
        }
        if self.busy {
            let msg = match self.active {
                Tool::File => "Opening…",
                Tool::Diff => "Loading diff…",
                _ => "Loading files…",
            };
            body.push(label("panel-loading", msg).height(32));
        } else if let Some(error) = &self.error {
            let mut message = label("panel-error", error);
            if cfg!(target_os = "macos") {
                message = message.control_style(ControlStyle {
                    text: appearance::theme().body,
                    wrap_label: true,
                    ..Default::default()
                });
            }
            body.push(message.height(56));
        } else {
            if self.active == Tool::Diff && self.changes.available() {
                self.review_controls(&mut body);
            }
            if !self.note.is_empty() && !totals {
                body.push(label("panel-note", &self.note).height(32));
            }
            if let Some(image) = &self.image {
                body.push(image.view(self));
            } else if let Some(text) = &self.document {
                if self.active == Tool::Diff {
                    let mut full = body
                        .into_iter()
                        .map(|row| row.padding_xy(4, 0))
                        .collect::<Vec<_>>();
                    full.push(self.diff_document(text));
                    return column(full).padding_xy(4, 8).gap(4);
                }
                let document = document("panel-content", self.active.name(), text.clone());
                body.push(document.control_style(ControlStyle {
                    search_match: self.file_match.clone(),
                    horizontal_scroll: self.active == Tool::File
                        && appearance::Desktop::current().wrap_code == Some(false),
                    ..Default::default()
                }));
            } else if !self.entries.is_empty() {
                body.push(list_box(
                    "panel-files-list",
                    "Project files",
                    self.rows.clone(),
                    |id| Action::Panel(Event::Entry(id)),
                ));
            }
        }
        column(body).padding(8).gap(4)
    }
}
impl Sidebar {
    pub(crate) fn prepare_panel(&mut self, bounds: Rect) {
        let sidebar = if self.visible && bounds.width >= bruhs_models::logic::layout::SM_BREAKPOINT
        {
            f64::from(crate::tokens::SIDEBAR_WIDTH)
        } else {
            0.
        };
        if self.panel.drag.is_some() && peel::App::dialog(self, bounds).is_some() {
            self.panel.resize(peel::DividerEvent::Cancel);
        }
        self.panel.prepare(bounds, sidebar);
        let side = self.panel.side_terminal();
        let width = if side {
            f64::from(self.panel.width)
        } else {
            self.pane_width(bounds)
        };
        self.terminal.movable = self.panel.available();
        self.terminal.cancel_resize_if_covered(
            side || !self.terminal.open || self.dock.open() || self.panel.overlay,
        );
        if self.terminal.prepare(bounds, width, side) {
            self.phone_terminal_changed();
        }
    }

    pub(crate) fn panel_view(&self, bounds: Rect) -> View<Action> {
        let p = &self.panel;
        let body = match p.active {
            Tool::Launcher => p.launcher(self.terminal.available()),
            Tool::Terminal => self
                .terminal
                .panel(bounds, f64::from(p.width))
                .unwrap_or_else(spacer),
            Tool::Files => self.files_and_data(),
            Tool::Tasks => p.task_list(),
            Tool::Pull => p.pull.as_ref().expect("opened review").view(p.width),
            Tool::Preview => p.preview.view(p.width),
            _ => p.project(),
        };
        let theme = appearance::theme();
        let divider = appearance::overlay(
            theme.window,
            Rgb::from_hex(appearance::prose().palette.surface[2]),
            50,
        );
        let edge = if p.overlay {
            spacer().width(1).background(divider)
        } else {
            let palette = appearance::prose().palette;
            let color = if p.drag.is_some() {
                appearance::overlay(theme.window, Rgb::from_hex(palette.accent[3]), 60)
            } else if p.hovered {
                Rgb::from_hex(palette.surface[3])
            } else {
                divider
            };
            peel::vertical_divider("panel-resize", "Resize right panel", |event| {
                Action::Panel(Event::Resize(event))
            })
            .background(color)
        };
        row([
            edge,
            column([
                p.header(self.terminal.available()),
                spacer().height(1).background(divider),
                body,
            ])
            .gap(0),
        ])
        .gap(0)
        .background(theme.window)
    }

    pub(crate) fn panel_overlay(&self, bounds: Rect) -> Option<Dialog<Action>> {
        if let Some(dialog) = self.panel.api.dialog(bounds, self.project_data_writable()) {
            return Some(dialog);
        }
        if let Some(dialog) = self.panel.database.dialog(bounds) {
            return Some(dialog);
        }
        if let Some(dialog) = self.panel.editor_dialog(bounds) {
            return Some(dialog);
        }
        if let Some(menu) = &self.panel.review.menu {
            let width = f64::from(self.panel.width).min(300.).min(bounds.width);
            let y = bounds.height.min(78.);
            let row_height = if cfg!(target_os = "macos") { 30. } else { 44. };
            let height = (bounds.height - y)
                .min((menu.items().len().to_f64_lossy() * row_height + 12.).min(360.));
            return Some(Dialog {
                bounds: Rect {
                    x: (bounds.width - f64::from(self.panel.width) + 8.)
                        .clamp(0., bounds.width - width),
                    y,
                    width,
                    height,
                },
                body: column([list_box("panel-scopes", "Diff scope", menu.clone(), |id| {
                    Action::Panel(Event::SelectScope(id))
                })])
                .padding(6)
                .background(appearance::theme().surface)
                .corner_radius(8),
                dismiss: Action::Panel(Event::CancelScope),
            });
        }
        if self.panel.adding {
            let theme = appearance::theme();
            let items: Vec<_> = self
                .panel
                .additional_tools(self.terminal.available())
                .map(|tool| {
                    panel_button(tool.key(), tool.name(), Event::Open(tool))
                        .height(32)
                        .access_key("panel-tools", tool.letter())
                        .focus_group("panel-tool-options")
                        .control_style(ControlStyle {
                            #[cfg(target_os = "macos")]
                            return_activates: true,
                            text: theme.body,
                            svg: Some(tool.icon()),
                            svg_size: Some(12),
                            svg_spacing: 8,
                            leading: true,
                            ..Default::default()
                        })
                })
                .collect();
            let count = u16::try_from(items.len()).expect("bounded menu");
            let width = bounds.width.min(160.);
            let y = bounds.height.min(40.);
            let height = (bounds.height - y).min(f64::from(count * 32 + 12));
            let left = bounds.width - f64::from(self.panel.width);
            #[cfg(target_os = "macos")]
            let edge = left + f64::from(self.panel.add_right_edge());
            #[cfg(not(target_os = "macos"))]
            let edge = {
                let tab_bar = self
                    .panel
                    .visible_tabs()
                    .iter()
                    .map(|tool| tool.tab_width() + 4)
                    .sum::<u16>();
                left + f64::from(tab_bar)
                    + if tab_bar > 0 && self.panel.width >= 270 {
                        69.
                    } else {
                        41.
                    }
            };
            return Some(Dialog {
                bounds: Rect {
                    x: (edge - width)
                        .clamp((left + 4.).min(bounds.width - width), bounds.width - width),
                    y,
                    width,
                    height,
                },
                body: column(items)
                    .gap(0)
                    .padding(6)
                    .background(theme.surface)
                    .corner_radius(8),
                dismiss: Action::Panel(Event::CancelAdd),
            });
        }
        self.panel.overlay.then(|| {
            let width = f64::from(self.panel.width);
            Dialog {
                bounds: Rect {
                    x: bounds.width - width,
                    width,
                    ..bounds
                },
                body: self.panel_view(bounds),
                dismiss: Action::Panel(Event::Close),
            }
        })
    }
}
