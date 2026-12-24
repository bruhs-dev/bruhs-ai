use super::*;

impl Tool {
    fn close_key(self) -> &'static str {
        match self {
            Self::Diff => "panel-remove-diff",
            Self::Files => "panel-remove-files",
            Self::Terminal => "panel-remove-terminal",
            Self::Preview => "panel-remove-preview",
            Self::Tasks => "panel-remove-tasks",
            Self::File => "panel-remove-file",
            Self::Pull => "panel-remove-pull",
            Self::Launcher => unreachable!(),
        }
    }

    fn strip_key(self) -> &'static str {
        match self {
            Self::Diff => "panel-tabs-diff",
            Self::Files => "panel-tabs-files",
            Self::Terminal => "panel-tabs-terminal",
            Self::Preview => "panel-tabs-preview",
            Self::Tasks => "panel-tabs-tasks",
            Self::File => "panel-tabs-file",
            Self::Pull => "panel-tabs-pull",
            Self::Launcher => unreachable!(),
        }
    }

    fn group_width(self) -> u16 {
        match self {
            Self::File | Self::Pull => 144,
            Self::Terminal => 116,
            Self::Preview => 109,
            Self::Tasks => 93,
            Self::Files => 93,
            Self::Diff => 85,
            Self::Launcher => unreachable!(),
        }
    }
}

fn strip_icon() -> ControlStyle {
    ControlStyle {
        text: TextStyle {
            foreground: Some(Rgb::from_hex(appearance::prose().palette.text[3])),
            ..appearance::small_label()
        },
        return_activates: true,
        ..Default::default()
    }
}

const BUTTON: u16 = 24;
const GAP: u16 = 4;

impl Panel {
    fn tab(&self, tool: Tool, width: u16) -> View<Action> {
        let active = self.active == tool;
        let title = self.tab_title(tool);
        let name = if active {
            format!("{title} panel, selected")
        } else {
            format!("{title} panel")
        };
        let palette = appearance::prose().palette;
        let compact = width < tool.group_width();
        let close = if active {
            "panel-remove"
        } else {
            tool.close_key()
        };
        let group = row([
            panel_button(tool.key(), title, Event::Open(tool))
                .focus_group("panel-tab-strip")
                .height(BUTTON)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(palette.text[if active { 0 } else { 3 }])),
                        ..appearance::small_label()
                    },
                    svg: (!compact).then(|| tool.icon()),
                    svg_size: Some(12),
                    svg_spacing: 2,
                    text_padding: Some((if compact { 4 } else { 9 }, 0)),
                    leading: true,
                    accessibility_label: Some(name),
                    return_activates: true,
                    ..Default::default()
                }),
            panel_button(close, &format!("Close {title} tab"), Event::Remove(tool))
                .height(BUTTON)
                .control_style(ControlStyle {
                    return_activates: true,
                    ..Default::default()
                })
                .icon(appearance::icon(icons::CLOSE, "").bytes)
                .width(20),
        ])
        .width(width)
        .height(BUTTON)
        .gap(0)
        .center_items();
        if active {
            group.background(selection()).corner_radius(4)
        } else {
            group
        }
    }

    fn tab_padding(&self) -> u16 {
        if self.width < 270 {
            4
        } else {
            8
        }
    }

    fn strip_width(&self, add: bool) -> u16 {
        let divider = 1;
        self.width.saturating_sub(
            divider
                + 2 * self.tab_padding()
                + BUTTON
                + 2 * GAP
                + if add { BUTTON + GAP } else { 0 },
        )
    }

    fn tabs_width(&self) -> u16 {
        self.tabs
            .iter()
            .map(|tool| tool.group_width() + GAP)
            .sum::<u16>()
            .saturating_sub(GAP)
    }

    pub(super) fn add_right_edge(&self) -> u16 {
        let padding = self.tab_padding();
        let start = 1;
        let tabs = if self.active == Tool::Launcher {
            0
        } else {
            self.tabs_width().min(self.strip_width(true)) + GAP
        };
        start + padding + tabs + BUTTON
    }

    pub(super) fn header(&self, terminal: bool) -> View<Action> {
        let add = self.additional_tools(terminal).next().is_some();
        let mut bar = Vec::new();
        if self.active != Tool::Launcher {
            let room = self.strip_width(add);
            let mut tools = self.tabs.clone();
            if self.tabs_width() > room {
                tools.sort_by_key(|tool| *tool != self.active);
            }
            let mut total = 0_u16;
            let groups = tools
                .iter()
                .map(|&tool| {
                    let width = tool.group_width().min(room);
                    total += width + GAP;
                    self.tab(tool, width)
                })
                .collect::<Vec<_>>();
            total = total.saturating_sub(GAP);
            bar.push(
                row(groups)
                    .width(room.min(total))
                    .gap(GAP)
                    .center_items()
                    .scroll_x_or_wrap(self.active.strip_key(), total, tools.len().max(1))
                    .scroll_label("Panel tabs"),
            );
        }
        if add {
            bar.push(
                panel_button("panel-add", "Add panel tab", Event::Add)
                    .height(BUTTON)
                    .control_style(strip_icon())
                    .icon(appearance::icon(icons::PLUS, "").bytes)
                    .width(BUTTON),
            );
        }
        bar.push(spacer());
        bar.push(
            panel_button("panel-close", "Close panel", Event::Close)
                .height(BUTTON)
                .control_style(strip_icon())
                .icon(appearance::icon(icons::CLOSE, "").bytes)
                .width(BUTTON),
        );
        row(bar)
            .height(43)
            .padding_xy(self.tab_padding(), 4)
            .gap(GAP)
            .center_items()
    }
}
