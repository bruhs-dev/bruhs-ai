use super::*;
use bruhs_models::num::ToIntSaturating;

const BESIDE_WIDTH: f64 = 540.;
const CHECK_SIZE: u16 = 16;
const COLUMN_GAP: u16 = 12;
const BOARD_INSET: u16 = 16;
const SEARCH_HEIGHT: u16 = 30;
const SEARCH_GAP: u16 = 6;
const SEARCH_WIDTH: u16 = 148;
const SEARCH_HINT_WIDTH: u16 = 120;
const HEADING_ADVANCE: f64 = 9.3;
const BAR_MARGINS: u16 = 28;
const BAR_BACK: u16 = 32;
const BAR_GAP: u16 = 4;
const HEADING_MARGINS: u16 = 6;

struct Strip {
    columns: u16,
    minimum: u16,
    shared: u16,
    title_width: u16,
}

impl Board {
    fn visible_columns(&self) -> usize {
        if self.hide_done {
            Status::board_columns().len() - 1
        } else {
            Status::board_columns().len()
        }
    }

    fn strip(&self, width: f64, narrow: bool) -> Option<Strip> {
        let detail = if self.selected.is_none() || narrow {
            0.
        } else {
            f64::from(panel::WIDTH) + if self.docked { 0. } else { 10. }
        };
        let room = width - detail - f64::from(2 * BOARD_INSET);
        let visible = &self.columns.as_ref()?[..self.visible_columns()];
        let columns = u16::try_from(visible.len()).expect("at most four columns");
        let scrolls = cfg!(target_os = "macos");
        let column = if scrolls && !self.compact_mode {
            let widest = room.to_u16_saturating().max(cards::COLUMN_MIN);
            cards::column_width(visible).min(widest)
        } else {
            cards::COLUMN_MIN
        };
        let gaps = |count: u16| (count - 1) * COLUMN_GAP;
        let minimum = columns * column + gaps(columns);
        let shared = if !scrolls && (narrow || room < f64::from(minimum)) {
            2
        } else {
            columns
        };
        let share = (room - f64::from(gaps(shared))) / f64::from(shared);
        Some(Strip {
            columns,
            minimum,
            shared,
            title_width: cards::title_width(share.max(f64::from(column))),
        })
    }
}

fn search_row(field: View<Action>, split: bool) -> View<Action> {
    if split {
        return column([field]).padding_xy(8, 0).height(SEARCH_HEIGHT);
    }
    column([spacer().height(SEARCH_GAP), field.height(SEARCH_HEIGHT)])
        .gap(0)
        .padding_xy(BOARD_INSET, 0)
        .height(SEARCH_GAP + SEARCH_HEIGHT)
}

impl Sidebar {
    fn task_pane_width(&self, bounds: Rect) -> f64 {
        if self.visible && bounds.width >= bruhs_models::logic::layout::SM_BREAKPOINT {
            bounds.width - f64::from(bruhs_ui::tokens::SIDEBAR_WIDTH)
        } else {
            bounds.width
        }
    }

    pub(crate) fn prepare_tasks(&mut self, bounds: Rect) {
        if cfg!(target_os = "macos") {
            self.update_task_day(self.dock.agenda.planning_now().as_millis());
        }
        let width = self.task_pane_width(bounds);
        let wide = width >= 820.;
        let beside = cfg!(target_os = "macos") && width >= BESIDE_WIDTH;
        let embedded =
            !wide && (beside || self.workbench_available()) && self.dock.board.selected.is_some();
        let height = bounds.height.to_bits();
        let selected = self.dock.board.selected;
        let section = match (selected, self.dock.board.handoff_fit) {
            (Some(key), Some((fit, fit_height, section))) if key == fit && height == fit_height => {
                section
            }
            _ => selected
                .and_then(|key| self.handoff_section(key, panel::CONTENT))
                .map_or(0., |(_, height)| f64::from(height + panel::SECTION_GAP)),
        };
        let board = &mut self.dock.board;
        board.handoff_fit = selected.map(|key| (key, height, section));
        let source_height = if board.source_task().is_some() {
            76.
        } else {
            0.
        };
        let fit = panel::fit(
            panel::SCROLLS,
            wide || embedded,
            bounds.height - source_height,
            section,
        );
        let compact_mode = cfg!(target_os = "macos") && width < 480.;
        board.compact_mode = compact_mode;
        board.docked = fit.docked;
        board.detail_only = !wide
            && if embedded {
                width < BESIDE_WIDTH || board.columns.is_some()
            } else {
                bounds.height < 560.
            };
        board.panel_width = match width.to_u16_saturating() {
            _ if !board.detail_only => panel::WIDTH,
            pane if cfg!(target_os = "macos") => pane,
            pane => panel::WIDTH.min(pane.saturating_sub(32)),
        };
        board.handoff_room = fit.handoff;
        board.inline_planning =
            fit.inline_planning || (cfg!(target_os = "macos") && board.detail_only);
        if let Some(strip) = board.strip(width, !wide) {
            if board.title_width != strip.title_width {
                board.title_width = strip.title_width;
                if let Some(columns) = board.columns.take() {
                    let day = board.today();
                    board.columns =
                        Some(columns.map(|rows| cards::fit_column(rows, strip.title_width, day)));
                }
            }
        }
    }

    pub(crate) fn tasks_view(&self, compact: bool, bounds: Rect) -> View<Action> {
        let board = &self.dock.board;
        let width = self.task_pane_width(bounds);
        let narrow = width < 820.;
        let split = narrow && board.docked && !board.detail_only && board.selected.is_some();
        let edge = split
            || (cfg!(target_os = "macos") && narrow && (board.selected.is_none() || board.docked));
        let tasks = &self.components(narrow, board.hide_done).tasks;
        let mac_bar = cfg!(target_os = "macos") && narrow;
        let icons_only = board.compact_mode;
        let modes = if icons_only {
            board.mode_trigger()
        } else if width < 435. {
            let (key, mode) = if board.columns.is_some() {
                ("task-mode-list", TaskViewMode::List)
            } else {
                ("task-mode-board", TaskViewMode::Board)
            };
            button(key, mode.label(), edit(Edit::Mode(mode))).width(64)
        } else {
            appearance::controls()
                .segmented_fit(
                    "task-modes",
                    appearance::theme().window,
                    [
                        ("task-mode-list", TaskViewMode::List),
                        ("task-mode-board", TaskViewMode::Board),
                    ]
                    .map(|(key, mode)| {
                        (
                            key,
                            mode.label(),
                            edit(Edit::Mode(mode)),
                            board.mode() == mode,
                        )
                    }),
                )
                .width(MODES_WIDTH)
        };
        let theme = appearance::theme();
        let components = appearance::controls();
        use bruhs_ui::controls::ButtonStyle;
        let create = |key: Key, status: Status, ink: peel::Rgb| {
            button(key, "Create task", edit(Edit::New(status, key))).control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(ink),
                    ..appearance::small_action()
                },
                accessibility_label: Some(format!("Create {} task", status.label())),
                ..Default::default()
            })
        };
        let hide = button("task-hide", &tasks.filter, edit(Edit::HideDone))
            .width(if width < 350. { 84 } else { 92 })
            .control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: theme.heading.foreground,
                    ..appearance::small_action()
                },
                accessibility_label: Some(format!(
                    "{}, {}",
                    tasks.filter,
                    if board.hide_done { "on" } else { "off" }
                )),
                ..Default::default()
            });
        let hide = if board.hide_done {
            hide.background(theme.selection).corner_radius(6)
        } else {
            hide
        };
        let back = if mac_bar && compact {
            let threads = button("back", "Threads", Action::Back)
                .icon(appearance::icon(icons::PANEL_LEFT, "").bytes)
                .width(28);
            row([spacer().width(self.title_inset), threads])
                .gap(0)
                .width(self.title_inset + 28)
        } else {
            self.dock_back(compact)
        };
        let mut bar = vec![
            back,
            column([
                spacer().height(9),
                heading("tasks-heading", board.title()).control_style(ControlStyle {
                    truncate_tail: mac_bar,
                    text: peel::TextStyle {
                        font: components.prose.heading,
                        size: 15,
                        foreground: Some(peel::Rgb::from_hex(components.prose.palette.text[0])),
                        ..theme.body
                    },
                    ..Default::default()
                }),
            ])
            .gap(0)
            .padding_xy(if narrow && !edge { 1 } else { 0 }, 0),
        ];
        let inline_project = !self.visible || compact;
        let new_icon = mac_bar && width < 600.;
        let available = if mac_bar && inline_project {
            let back = self.title_inset + if compact { 28 } else { 32 };
            let margins = if edge { 28 } else { 32 };
            let heading = 92 + 2;
            let mode = if icons_only { 72 } else { MODES_WIDTH };
            let create = if new_icon { 28 } else { tasks.new_width };
            let gaps = 5 * 4;
            width - f64::from(back + margins + heading + mode + create + gaps)
        } else {
            f64::INFINITY
        };
        let project_below = available < 28. + 28.;
        let mode_below = available < 28. - 4.;
        let roomy = mac_bar && available >= 92. + 28. && (!split || width >= 500.);
        let hide = if available < 79. + 28. {
            hide.icon(appearance::icon(icons::EYE, "").bytes).width(28)
        } else if mac_bar {
            hide.width(if roomy { HIDE_WIDTH } else { 79 })
        } else {
            hide
        };
        let wide_controls = width >= 700. && !split && !mac_bar;
        let grouped = roomy && !icons_only && !mode_below;
        let mut controls = if wide_controls || grouped {
            vec![row([modes, hide.width(HIDE_WIDTH)])
                .gap(0)
                .width(MODES_WIDTH + HIDE_WIDTH)]
        } else if split && !mac_bar {
            vec![modes, hide.width(76)]
        } else {
            vec![modes, hide]
        };
        let mut filters = Vec::new();
        if inline_project {
            let project = button(
                "task-project-menu",
                "Projects",
                edit(Edit::PickProject(Picker::Scope)),
            )
            .width(78);
            if mac_bar {
                let target = if project_below {
                    &mut filters
                } else {
                    &mut bar
                };
                target.push(if icons_only || available < 79. + 78. {
                    project
                        .icon(appearance::icon(icons::FOLDER, "").bytes)
                        .width(28)
                } else {
                    project
                });
            } else {
                let controls = if split { &mut bar } else { &mut controls };
                controls.push(project);
                controls.push(
                    button("tasks-chat", "Chat", action(Event::Chat)).width(if width < 350. {
                        48
                    } else {
                        58
                    }),
                );
            }
        }
        let mut body = Vec::new();
        let search = || {
            input("task-search", &tasks.search, &board.filter, |s| {
                edit(Edit::Filter(s))
            })
            .navigates(board.target())
        };
        let toolbar_room = width
            - f64::from(
                BAR_MARGINS + BAR_BACK + HEADING_MARGINS + MODES_WIDTH + HIDE_WIDTH + 4 * BAR_GAP,
            )
            - f64::from(if new_icon { 28 } else { tasks.new_width })
            - HEADING_ADVANCE
                * f64::from(u16::try_from(board.title().chars().count()).unwrap_or(u16::MAX));
        let bar_search = mac_bar
            && !inline_project
            && roomy
            && !icons_only
            && toolbar_room >= f64::from(SEARCH_HINT_WIDTH);
        let inline_search = !narrow || bar_search;
        if inline_search && !board.items.is_empty() {
            let room = toolbar_room.max(0.).to_u16_saturating();
            bar.push(
                search()
                    .width(if bar_search {
                        room.min(SEARCH_WIDTH)
                    } else {
                        SEARCH_WIDTH
                    })
                    .height(28),
            );
        }
        if mode_below {
            filters.push(controls.remove(0));
        }
        if wide_controls || mac_bar {
            bar.append(&mut controls);
        }
        let palette = components.prose.palette;
        let tint = appearance::overlay(
            theme.window,
            peel::Rgb::from_hex(palette.accent[4]),
            if theme.dark { 16 } else { 14 },
        );
        let plus = tasks.new_task.strip_prefix("+ ");
        let caption = plus
            .filter(|_| cfg!(target_os = "macos"))
            .unwrap_or(&tasks.new_task);
        let new_mark = new_icon || caption != tasks.new_task;
        let new = button(
            "task-new",
            caption,
            edit(Edit::New(Status::Backlog, "task-new")),
        )
        .background(tint)
        .corner_radius(8)
        .control_style(ControlStyle {
            text: peel::TextStyle {
                foreground: Some(peel::Rgb::from_hex(palette.accent[1])),
                ..appearance::small_action()
            },
            border: Some(appearance::overlay(
                tint,
                peel::Rgb::from_hex(palette.accent[3]),
                20,
            )),
            radius: 8,
            svg: new_mark.then(|| appearance::icon(icons::PLUS, "").bytes),
            svg_size: new_mark.then_some(12),
            svg_spacing: 4,
            centered: true,
            icon_only: new_icon,
            ..Default::default()
        })
        .width(tasks.new_width)
        .height(28);
        bar.push(if new_icon { new.width(28) } else { new });
        body.push(
            row(bar)
                .gap(if mac_bar { 4 } else { tasks.gap })
                .height(32)
                .center_items(),
        );
        if !controls.is_empty() {
            let controls = row(controls).gap(2).height(32).center_items();
            body.push(if split {
                column([controls]).padding_xy(4, 0).height(32)
            } else {
                controls
            });
        }
        if mac_bar && inline_project {
            let field = if board.items.is_empty() {
                spacer()
            } else {
                search()
            };
            let chat = button("tasks-chat", "Chat", action(Event::Chat));
            let chat = if mode_below && width < 350. {
                chat.icon(appearance::icon(icons::MESSAGE_SQUARE, "").bytes)
                    .width(28)
            } else {
                chat.width(52)
            };
            let row = row([field].into_iter().chain(filters).chain([chat]))
                .center_items()
                .gap(6);
            body.push(if edge {
                search_row(row, split)
            } else {
                row.height(34)
            });
        } else if !board.items.is_empty() && !inline_search {
            body.push(if edge {
                search_row(search(), split)
            } else {
                search().height(34)
            });
        }
        let checks = |rows: &Rows| match theme.checks {
            Some(style) if cfg!(target_os = "macos") => {
                rows.clone().with_check_style(peel::CheckStyle {
                    size: CHECK_SIZE,
                    ..style
                })
            }
            _ => rows.clone(),
        };
        let list = |key, name: &str, rows: &Rows| {
            let list = list_box(key, name, checks(rows), |key| edit(Edit::Select(key)))
                .without_default_selection();
            let list = if board.columns.is_some() {
                list
            } else {
                list.on_check(|key, done| {
                    edit(Edit::Set(
                        key,
                        if done { Status::Done } else { Status::Todo },
                    ))
                })
            };
            if let Some(id) = board.selected {
                list.active_row(id)
            } else {
                list
            }
        };
        let list = if let Some(columns) = &board.columns {
            let short = narrow && !edge;
            let Strip {
                columns: count,
                minimum,
                shared,
                ..
            } = board.strip(width, narrow).expect("a board has columns");
            let mut cards = Status::board_columns()
                .iter()
                .enumerate()
                .filter(|(_, status)| !board.hide_done || !status.is_completed())
                .map(|(i, status)| {
                    let rows = &columns[i];
                    let name = status.label();
                    let heading = cards::heading(i, *status, rows.items().len());
                    let mut card =
                        vec![heading.height(if short { 24 } else { cards::HEADING_HEIGHT })];
                    if rows.items().is_empty() {
                        if !short {
                            card.push(spacer().height(EMPTY_COLUMN_DROP));
                        }
                        let ink = cards::column_ink(*status, palette.text[0]);
                        let note = label(EMPTY_KEYS[i], "No tasks").control_style(ControlStyle {
                            centered: true,
                            text: peel::TextStyle {
                                font: components.prose.strong,
                                foreground: Some(ink),
                                ..components.prose.body
                            },
                            ..Default::default()
                        });
                        let action = create(NEW_KEYS[i], *status, ink).height(28);
                        card.push(
                            column([note.height(20), action])
                                .gap(EMPTY_COLUMN_GAP)
                                .center_items()
                                .height(20 + EMPTY_COLUMN_GAP + 28),
                        );
                    } else if !short {
                        card.push(spacer().height(CARDS_DROP));
                    }
                    card.push(list(COLUMN_KEYS[i], name, rows).on_row_drop(
                        "tasks",
                        |id, target| {
                            let index = COLUMN_KEYS
                                .iter()
                                .position(|key| *key == target)
                                .expect("mounted board column");
                            edit(Edit::Drop(id, Status::board_columns()[index]))
                        },
                    ));
                    column(card)
                        .drop_zone(COLUMN_KEYS[i])
                        .padding(cards::COLUMN_PADDING)
                        .gap(4)
                        .background(cards::column_fill(*status))
                        .corner_radius(8)
                });
            if cfg!(target_os = "macos") {
                let inset = if short { 0 } else { BOARD_INSET };
                row(cards)
                    .gap(COLUMN_GAP)
                    .padding(inset)
                    .scroll_x_or_wrap("task-columns", minimum + 2 * inset, 2)
                    .scroll_label("Task board columns")
            } else if narrow {
                column([row(cards.by_ref().take(2)), row(cards)])
            } else {
                let grid = if shared < count {
                    column([
                        row(cards.by_ref().take(2)).gap(COLUMN_GAP),
                        row(cards).gap(COLUMN_GAP),
                    ])
                    .gap(COLUMN_GAP)
                } else {
                    row(cards).gap(COLUMN_GAP)
                };
                column([spacer().height(16), grid, spacer().height(10)]).gap(0)
            }
        } else if board.rows.items().is_empty() {
            let message = if !board.filter.trim().is_empty() || board.hide_done {
                "No matching tasks"
            } else {
                match board.view {
                    Filter::Overdue => bruhs_models::planning_copy::OVERDUE_EMPTY,
                    Filter::Waiting => bruhs_models::planning_copy::WAITING_ON_EMPTY,
                    Filter::All => "No tasks yet",
                }
            };
            let invite = board.items.is_empty() && board.view == Filter::All;
            let empty = components.empty_state(
                ("task-empty", message),
                invite.then_some((
                    "tasks-empty-description",
                    "Tasks you or your agents create show here.",
                )),
                None,
            );
            let mut parts = vec![
                spacer().height(bruhs_ui::tokens::EMPTY_STATE_PADDING_Y + u16::from(!narrow) * 3),
                empty.height(if invite { 48 } else { 20 }),
            ];
            if invite {
                parts.push(spacer().height(EMPTY_ACTION_GAP));
                parts.push(
                    row([
                        spacer(),
                        components
                            .button(
                                "task-empty-new",
                                "Create task",
                                edit(Edit::New(Status::Backlog, "task-empty-new")),
                                ButtonStyle::Outline,
                                theme.window,
                            )
                            .width(102)
                            .height(28),
                        spacer(),
                    ])
                    .gap(0)
                    .height(28),
                );
            }
            parts.push(spacer());
            column(parts).gap(0)
        } else {
            list(
                "task-list",
                board.title(),
                if split {
                    &board.title_rows
                } else {
                    &board.rows
                },
            )
            .background(theme.window)
        };
        let list = if cfg!(target_os = "macos") && board.columns.is_none() && (!narrow || edge) {
            column([cards::list_header(split), list]).gap(4)
        } else {
            list
        };
        let docked = board
            .selected
            .filter(|_| (!narrow || split) && board.docked);
        body.push(match board.selected {
            Some(key) if narrow && board.docked && board.detail_only => {
                let section_width =
                    (board.panel_width + panel::CONTENT).saturating_sub(panel::WIDTH);
                let detail = board.panel(
                    key,
                    board.panel_width,
                    self.handoff_section(key, section_width),
                );
                if edge {
                    detail
                } else {
                    row([spacer(), detail, spacer()]).gap(0)
                }
            }
            Some(key) if narrow && !board.docked => {
                let detail = board.details(key, width - 32.);
                if board.detail_only {
                    detail
                } else {
                    column([list, detail.height(350)])
                }
            }
            Some(key) if docked.is_none() => {
                row([list, board.details(key, 384.).width(384)]).gap(10)
            }
            _ => list,
        });
        let bleed = cfg!(target_os = "macos") && (!narrow || edge);
        if let Some(copy) = &self.workspace_copy {
            let notice = copy.notice().height(32);
            body.push(if bleed {
                column([notice]).padding_xy(16, 0).height(32)
            } else {
                notice
            });
        }
        let pane = if narrow && !edge {
            column(body).padding_xy(16, 6)
        } else {
            let mut body = body.into_iter();
            let bar = body.next().expect("tasks bar");
            let top = column([
                spacer().height(6),
                row([spacer().width(10), bar, spacer().width(18)]).gap(0),
                spacer().height(5),
                spacer()
                    .height(1)
                    .background(appearance::pane_border(theme.window)),
            ])
            .gap(0)
            .height(44);
            let content = column(body).padding_xy(if bleed { 0 } else { 16 }, 0);
            column([
                top,
                match docked {
                    Some(key) => row([
                        content,
                        board.panel(
                            key,
                            panel::WIDTH,
                            board
                                .handoff_room
                                .then(|| self.handoff_section(key, panel::CONTENT))
                                .flatten(),
                        ),
                    ])
                    .gap(0),
                    None if bleed && (board.columns.is_some() || board.selected.is_some()) => {
                        content
                    }
                    None => column([content, spacer().height(6)]).gap(0),
                },
            ])
            .gap(0)
        };
        row((self.visible && !compact)
            .then(|| self.sidebar(false))
            .into_iter()
            .chain([pane]))
        .gap(0)
    }
}
