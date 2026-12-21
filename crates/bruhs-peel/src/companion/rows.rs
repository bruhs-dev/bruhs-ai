use super::{
    phone::{display, scaled},
    *,
};
use bruhs_models::{
    agent::AgentProvider,
    logic::{
        mobile_directory::{elapsed, thread_age},
        text::project_initials,
    },
    mobile::MobileTurn,
    EpochMs,
};
use bruhs_ui::text::Prose;

pub(super) type Group = (u8, String);
pub(super) struct Snapshot {
    pub rows: Rows,
    pub groups: HashMap<u64, Group>,
}

struct Thread {
    location: String,
    show_mark: bool,
    pinned: bool,
    preview: Option<String>,
    separator: bool,
    provider: Option<AgentProvider>,
    status: Status,
    turn: Option<MobileTurn>,
    updated: i64,
    context: Option<String>,
    context_detail: Option<String>,
}

enum Cell {
    Group {
        title: String,
        count: usize,
        order: u8,
    },
    Thread(Thread),
}

pub(super) fn sidebar_width(width: f64) -> u16 {
    use bruhs_models::num::ToIntSaturating;
    scaled(252).min(width.to_u16_saturating().saturating_sub(420).max(252))
}

fn sidebar_lines(item: &Item) -> u8 {
    if item.label.chars().nth(18).is_some() {
        2
    } else {
        1
    }
}

impl Inbox {
    pub(super) fn inline_working(&self) -> bool {
        !self.working.items().is_empty() && display(10) >= 15
    }

    pub(super) fn combined_threads(&self) -> View<Action> {
        const WORKING_HEADER: u64 = u64::MAX / 2;
        let rows = self.combined.get_or_init(|| {
            let recent = self.results.clone();
            let working = self.working.clone();
            let count = working.items().len();
            let expanded = !self.working_collapsed;
            let mut items = recent.items().to_vec();
            items.push(Item::new(WORKING_HEADER, format!("Working, {count}")).disclosure(expanded));
            if expanded {
                items.extend_from_slice(working.items());
            }
            Rows::new(items)
                .expect("recent and working are disjoint")
                .with_variable_cells(
                    73,
                    |item| if item.id == WORKING_HEADER { 30 } else { 73 },
                    move |item, theme| {
                        if item.id == WORKING_HEADER {
                            return working_header(count, expanded, theme);
                        }
                        recent
                            .position(item.id)
                            .and_then(|i| recent.cell(i, theme))
                            .or_else(|| {
                                working
                                    .position(item.id)
                                    .and_then(|i| working.cell(i, theme))
                            })
                            .expect("mounted thread has a row template")
                    },
                )
                .with_dynamic_type_limit(220)
        });
        list_box("results", "Threads", rows.clone(), |id| {
            if id == WORKING_HEADER {
                Action::ToggleWorking
            } else {
                Action::Open(id)
            }
        })
    }

    pub(super) fn thread_sidebar(&self, key: u64, width: u16) -> View<Action> {
        let rows = self.sidebar.get_or_init(|| {
            self.snapshot_for(
                vec![bruhs_models::logic::mobile_directory::Section {
                    order: 0,
                    name: "Threads",
                    rows: self.threads.iter().collect(),
                }],
                None,
            )
            .rows
        });
        let p = crate::appearance::prose_for(self.mode);
        column([
            heading("thread-sidebar-title", "Threads")
                .height(scaled(24))
                .control_style(ControlStyle {
                    text: TextStyle {
                        font: p.heading,
                        size: display(15),
                        foreground: Some(Rgb::from_hex(p.palette.text[0])),
                        ..p.body
                    },
                    ..Default::default()
                }),
            list_box(
                "thread-sidebar",
                "Threads",
                rows.clone(),
                Action::SwitchThread,
            )
            .active_row(key),
        ])
        .gap(0)
        .padding(16)
        .width(width)
    }

    pub(super) fn snapshot(
        &self,
        sections: Vec<bruhs_models::logic::mobile_directory::Section<'_>>,
    ) -> Snapshot {
        self.snapshot_for(sections, Some(self.filter))
    }

    fn snapshot_for(
        &self,
        sections: Vec<bruhs_models::logic::mobile_directory::Section<'_>>,
        directory: Option<Filter>,
    ) -> Snapshot {
        let sidebar = directory.is_none();
        let filter = directory.unwrap_or(Filter::Recent);
        let mut items = Vec::new();
        let mut cells = HashMap::new();
        let mut groups = HashMap::new();
        for section in sections {
            if filter == Filter::Projects {
                let key = (section.order, section.name.to_owned());
                let id = u64::MAX - self.keys[&section.rows[0].id];
                let searching = !self.query.trim().is_empty();
                let collapsed = !searching && self.collapsed.contains(&key);
                groups.insert(id, key);
                let count = section.rows.len();
                let noun = if count == 1 { "thread" } else { "threads" };
                let header = Item::new(id, format!("{}, {count} {noun}", section.name));
                items.push(if searching {
                    header.heading()
                } else {
                    header.disclosure(!collapsed)
                });
                cells.insert(
                    id,
                    Cell::Group {
                        title: section.name.to_owned(),
                        count,
                        order: section.order,
                    },
                );
                if collapsed {
                    continue;
                }
            }
            for (index, t) in section.rows.into_iter().enumerate() {
                let id = self.keys[&t.id];
                let status = Status::of(t);
                let context = (filter == Filter::Context).then(|| {
                    t.context.filter(|r| r.window > 0).map_or_else(
                        || "No reading yet".into(),
                        |reading| format!("{:.0}%", reading.percent()),
                    )
                });
                let state = context.as_deref().unwrap_or_else(|| status.label());
                let pinned = self.pinned.contains(&t.id);
                let pin = if pinned { "Pinned, " } else { "" };
                let project = directory::project_name(&t.project);
                let show_mark = filter != Filter::Projects || section.order == 0;
                let preview = self
                    .pages
                    .connection
                    .as_ref()
                    .and_then(|c| c.drafts.as_ref())
                    .and_then(|d| d.values.get(&t.id))
                    .filter(|v| !v.trim().is_empty() && filter != Filter::Context)
                    .map(|value| {
                        format!(
                            "Draft: {}",
                            value
                                .trim_start()
                                .lines()
                                .next()
                                .unwrap_or_default()
                                .chars()
                                .take(90)
                                .collect::<String>()
                        )
                    });
                let mut description = format!("{pin}{project}");
                if !t.branch.is_empty() {
                    description.push_str(", ");
                    description.push_str(&t.branch);
                }
                if !t.model.is_empty() {
                    description.push_str(", ");
                    description.push_str(&phone::model_name(&t.model));
                }
                description.push_str(", ");
                description.push_str(state);
                if preview.is_some() {
                    description.push_str(", draft");
                }
                items.push(Item::new(id, t.title.as_str()).detail(description));
                cells.insert(
                    id,
                    Cell::Thread(Thread {
                        location: if !show_mark && !t.branch.is_empty() {
                            t.branch.clone()
                        } else {
                            t.project.clone()
                        },
                        show_mark,
                        pinned,
                        separator: index > 0,
                        preview,
                        status,
                        context,
                        context_detail: t
                            .context
                            .filter(|r| filter == Filter::Context && r.window > 0)
                            .map(|r| {
                                use bruhs_models::logic::context_meter::format_tokens;
                                format!(
                                    "{} of {} tokens",
                                    format_tokens(r.used),
                                    format_tokens(r.window)
                                )
                            }),
                        provider: (filter != Filter::Context && !t.model.is_empty())
                            .then(|| AgentProvider::for_model(&t.model)),
                        turn: t.last_turn.clone(),
                        updated: t.updated_at_ms,
                    }),
                );
            }
        }
        let rows = Rows::new(items).expect("unique catalog");
        let layout = move |item: &Item, theme: Theme| {
            let style = crate::appearance::prose_for(if theme.dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            });
            match &cells[&item.id] {
                Cell::Thread(t) => t.layout(
                    item,
                    theme,
                    &style,
                    if sidebar { sidebar_lines(item) } else { 1 },
                ),
                Cell::Group {
                    title,
                    count,
                    order,
                } => group_row(title, *count, *order, item.disclosure, &style),
            }
        };
        let rows = if sidebar {
            rows.with_variable_cells(
                73,
                |item| 73 + u16::from(sidebar_lines(item) - 1) * 20,
                layout,
            )
        } else if filter == Filter::Projects {
            rows.with_variable_cells(73, |item| if item.is_header() { 44 } else { 73 }, layout)
        } else {
            rows.with_cells(73, layout)
        };
        let rows = if sidebar {
            rows
        } else {
            rows.with_dynamic_type_limit(220)
        };
        Snapshot { rows, groups }
    }
}

fn working_header(count: usize, expanded: bool, theme: Theme) -> View<()> {
    let p = crate::appearance::prose_for(if theme.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    });
    let text = TextStyle {
        size: display(13),
        foreground: Some(Rgb::from_hex(p.palette.text[3])),
        ..p.body
    };
    let caption = |key, name: &str| {
        label(key, name)
            .height(display(20))
            .control_style(ControlStyle {
                text,
                ..Default::default()
            })
    };
    let count = count.to_string();
    let chevron = if expanded {
        asset!("chevron-down")
    } else {
        asset!("chevron-right")
    };
    row([
        caption("working", "Working"),
        caption("count", &count).width(crate::appearance::small_action_width(&count, text.size)),
        icon("arrow", chevron, text, 16),
    ])
    .gap(8)
    .center_items()
}

fn group_row(title: &str, count: usize, order: u8, expanded: Option<bool>, p: &Prose) -> View<()> {
    let muted = TextStyle {
        size: display(12),
        foreground: Some(Rgb::from_hex(p.palette.text[3])),
        ..p.body
    };
    let image = match order {
        0 => asset!("pin"),
        1 => asset!("folder"),
        _ => asset!("message-square"),
    };
    let count = count.to_string();
    let mut line = vec![
        icon("folder", image, muted, 16),
        label("group", title)
            .height(display(20))
            .control_style(ControlStyle {
                text: TextStyle {
                    size: display(p.body.size),
                    font: p.strong,
                    ..p.body
                },
                ..Default::default()
            }),
        label("count", &count)
            .height(display(20))
            .width(crate::appearance::small_action_width(&count, muted.size))
            .control_style(ControlStyle {
                text: muted,
                ..Default::default()
            }),
    ];
    if let Some(open) = expanded {
        line.push(icon(
            "arrow",
            if open {
                asset!("chevron-down")
            } else {
                asset!("chevron-right")
            },
            muted,
            15,
        ));
    }
    row(line)
        .gap(display(8))
        .center_items()
        .padding_xy(display(4), 0)
}

fn middle(child: View<()>, width: u16) -> View<()> {
    column([spacer(), child, spacer()]).gap(0).width(width)
}

fn icon(key: Key, raster: Raster, text: TextStyle, size: u16) -> View<()> {
    middle(
        label(key, "").height(size).control_style(ControlStyle {
            text,
            image: Some(raster),
            ..Default::default()
        }),
        size,
    )
}

fn wash(Rgb(r, g, b): Rgb, Rgb(x, y, z): Rgb) -> Rgb {
    let blend = |base: u8, accent: u8| {
        u8::try_from((85 * u16::from(base) + 15 * u16::from(accent) + 50) / 100)
            .expect("weighted average")
    };
    Rgb(blend(r, x), blend(g, y), blend(b, z))
}

impl Thread {
    fn layout(&self, item: &Item, theme: Theme, p: &Prose, lines: u8) -> View<()> {
        let color = |dark, light| Rgb::from_hex(if theme.dark { dark } else { light });
        let green = color(0x7fcc6e, 0x245521);
        let blue = color(0xa1cbff, 0x214d7c);
        let gold = color(0xf0c450, 0x705009);
        let red = color(0xf8a09c, 0x8f2930);
        let colors = [Rgb::from_hex(p.palette.accent[3]), green, blue, gold, red];
        let muted = TextStyle {
            size: display(12),
            foreground: Some(Rgb::from_hex(p.palette.text[3])),
            ..p.body
        };
        let mark = if !self.show_mark || display(10) >= 15 {
            None
        } else if self.location.is_empty() {
            Some(middle(
                row([
                    spacer(),
                    icon("mark", asset!("message-square"), muted, 16),
                    spacer(),
                ])
                .height(32)
                .gap(0)
                .background(theme.surface)
                .corner_radius(8),
                32,
            ))
        } else {
            let hash = self.location.bytes().fold(0usize, |n, b| {
                n.wrapping_mul(31).wrapping_add(usize::from(b))
            });
            let ink = colors[hash % colors.len()];
            Some(middle(
                label("mark", project_initials("", &self.location))
                    .height(32)
                    .control_style(ControlStyle {
                        text: TextStyle {
                            font: p.strong,
                            foreground: Some(ink),
                            ..p.body
                        },
                        centered: true,
                        radius: 8,
                        fill: Some(wash(theme.window, ink)),
                        ..Default::default()
                    }),
                32,
            ))
        };
        let mut detail = Vec::new();
        if self.pinned {
            detail.push(icon(
                "pin",
                asset!("pin"),
                TextStyle {
                    foreground: Some(Rgb::from_hex(p.palette.accent[3])),
                    ..muted
                },
                14,
            ));
        }
        if let Some(logo) = self.provider.and_then(logo) {
            detail.push(icon(
                "provider",
                logo,
                TextStyle {
                    foreground: Some(Rgb::from_hex(p.palette.text[2])),
                    ..muted
                },
                14,
            ));
        }
        detail.push(
            label(
                "project",
                self.context_detail
                    .as_deref()
                    .or(self.preview.as_deref())
                    .unwrap_or_else(|| directory::project_name(&self.location)),
            )
            .height(scaled(18))
            .control_style(ControlStyle {
                text: if self.preview.is_some() {
                    TextStyle {
                        foreground: Some(Rgb::from_hex(p.palette.accent[3])),
                        ..muted
                    }
                } else {
                    muted
                },
                ..Default::default()
            }),
        );
        let stacked = scaled(20) >= 25;
        let title = label("title", item.label.as_ref())
            .height(scaled(if stacked { 22 } else { 20 }) * u16::from(lines))
            .control_style(ControlStyle {
                cell_lines: Some(lines),
                text: TextStyle {
                    size: display(15),
                    font: p.strong,
                    foreground: Some(Rgb::from_hex(p.palette.text[0])),
                    ..p.body
                },
                ..Default::default()
            });
        let now = EpochMs::now().as_millis();
        let age = thread_age(self.updated, now);
        let (message, badge, tint) = if let Some(context) = &self.context {
            (context.clone(), None, muted.foreground)
        } else {
            match self.status {
                Status::Done => (age, Some(asset!("check")), Some(green)),
                Status::Idle => (age, None, muted.foreground),
                Status::Approval => ("Approve".into(), Some(asset!("shield-check")), Some(gold)),
                Status::Reply => (
                    "Reply".into(),
                    Some(asset!("message-circle-question")),
                    Some(gold),
                ),
                Status::Desktop => ("Desktop".into(), Some(asset!("monitor")), Some(gold)),
                Status::Working => {
                    let text = match self.turn {
                        Some(MobileTurn::Running { started_at_ms })
                            if started_at_ms > 0 && started_at_ms <= now =>
                        {
                            format!("Working {}", elapsed(started_at_ms, now))
                        }
                        _ => "Working".into(),
                    };
                    (text, Some(asset!("loader")), Some(blue))
                }
                Status::Failed => ("Failed".into(), Some(asset!("circle-alert")), Some(red)),
                Status::Stopped => (
                    "Stopped".into(),
                    Some(asset!("circle-alert")),
                    muted.foreground,
                ),
            }
        };
        let active = self.context.is_none() && !matches!(self.status, Status::Idle | Status::Done);
        let height = scaled(if active { 21 } else { 17 });
        let mut details = Vec::new();
        let mut line = if stacked {
            details.push(
                row(detail)
                    .gap(display(6))
                    .height(scaled(18))
                    .center_items(),
            );
            Vec::new()
        } else {
            vec![row(detail).gap(8).center_items(), spacer().width(8)]
        };
        if let Some(icon_image) = badge {
            line.push(icon(
                "status-icon",
                icon_image,
                TextStyle {
                    foreground: tint,
                    ..muted
                },
                if active { 16 } else { 14 },
            ));
            line.push(spacer().width(if active { 5 } else { 4 }));
        }
        let size = if active {
            display(p.body.size)
        } else {
            muted.size
        };
        let width = crate::appearance::small_action_width(&message, size);
        let foreground = if self.status == Status::Done {
            muted.foreground
        } else {
            tint
        };
        line.push(
            label("state", message)
                .height(height)
                .width(width)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground,
                        font: if active { p.strong } else { muted.font },
                        size,
                        ..muted
                    },
                    ..Default::default()
                }),
        );
        if stacked {
            line.push(spacer());
        }
        let main = column(
            [spacer(), title, spacer().height(display(4))]
                .into_iter()
                .chain(details)
                .chain([row(line).gap(0).height(height), spacer()]),
        )
        .gap(0);
        let body = if let Some(mark) = mark {
            row([mark, main]).gap(12)
        } else {
            main
        };
        if self.separator {
            column([
                label("separator", "")
                    .height(1)
                    .control_style(ControlStyle {
                        fill: Some(Rgb::from_hex(p.palette.surface[2])),
                        ..Default::default()
                    }),
                body,
            ])
            .gap(0)
        } else {
            body
        }
    }
}

pub(super) fn logo(provider: AgentProvider) -> Option<Raster> {
    Some(match provider {
        AgentProvider::Codex => asset!("openai"),
        AgentProvider::Claude => asset!("claude"),
        AgentProvider::Cursor => asset!("cursor"),
        AgentProvider::Antigravity => asset!("antigravity"),
        AgentProvider::Grok => asset!("grok"),
        AgentProvider::OpenCode => asset!("opencode"),
        AgentProvider::Acp => return None,
    })
}
