use super::*;

fn floor_to_pixel(points: f64) -> f64 {
    (points * 2.).floor() / 2.
}

fn line_height(item: &Item) -> u16 {
    SHORTCUT_ROW_HEIGHT
        + if item.detail.is_some() {
            CONDITION_CAPTION_HEIGHT
        } else {
            0
        }
}

pub(super) fn row_height(item: &Item) -> u16 {
    line_height(item)
        + CARD_RULE
        + if item.leading.is_some() {
            SECTION_TITLE_HEIGHT + CARD_RULE
        } else {
            0
        }
}

fn options_mark(color: Rgb, theme: peel::Theme, item: &Item) -> View<()> {
    if item.commands.is_none() {
        return spacer().width(OPTIONS_WIDTH).height(OPTIONS_WIDTH);
    }
    label("keyboard-options", "")
        .control_style(ControlStyle {
            svg: Some(appearance::icon(icons::ELLIPSIS, "").bytes),
            svg_size: Some(OPTIONS_ICON),
            text: TextStyle {
                foreground: Some(color),
                ..theme.body
            },
            ..Default::default()
        })
        .width(OPTIONS_WIDTH)
        .height(OPTIONS_WIDTH)
}

pub(in crate::dock) fn section_cards() -> CardStyle {
    let palette = appearance::prose().palette;
    let fill = Rgb::from_hex(palette.surface[1]);
    let ink = if appearance::theme().dark {
        Rgb(255, 255, 255)
    } else {
        Rgb(0, 0, 0)
    };
    CardStyle {
        fill,
        ring: overlay(fill, ink, 5),
        divider: overlay(fill, Rgb::from_hex(palette.surface[2]), 70),
        radius: CARD_RADIUS,
        max_width: if WIDE_CARDS { PAGE_WIDTH } else { 0 },
        margin: if WIDE_CARDS { CARD_MARGIN } else { 0 },
    }
}

pub(super) fn command_shortcuts_cell(
    item: &Item,
    theme: peel::Theme,
    rules: &[Keybinding],
) -> View<()> {
    let controls = appearance::controls();
    let captioned = item.detail.is_some();
    let caption = TextStyle {
        size: CAPTION_TEXT,
        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[3])),
        ..theme.body
    };
    let command = usize::try_from(item.id)
        .ok()
        .and_then(|i| rules.get(i))
        .map(|rule| rule.command.as_str());
    let mut keys = Vec::new();
    let mut widths = Vec::new();
    let mut overhang = 0;
    for (n, rule) in rules
        .iter()
        .filter(|rule| Some(rule.command.as_str()) == command)
        .enumerate()
    {
        if n > 0 {
            let or = label("keyboard-or", "or").control_style(ControlStyle {
                text: caption,
                centered: true,
                ..Default::default()
            });
            let width = OR_SEPARATOR_WIDTH - overhang;
            keys.push(
                row([
                    column([spacer().height(OR_TOP_INSET), or.height(24 - OR_TOP_INSET)])
                        .gap(0)
                        .width(width - overhang),
                    spacer(),
                ])
                .gap(0)
                .width(width),
            );
            widths.push(width);
        }
        let capture = item
            .cell_commands
            .as_deref()
            .and_then(|all| all.get(n))
            .map(|cmd| cmd.key);
        let (group, group_width) = match caps(&rule.key) {
            Some((caps, _)) => {
                let w = caps
                    .iter()
                    .map(|cap| bruhs_ui::controls::Controls::keycap_width(cap) + 4)
                    .sum::<u16>()
                    - 4;
                let caps = caps
                    .iter()
                    .map(|cap| controls.keycap(capture.unwrap_or("keyboard-cap"), cap));
                (row(caps).gap(4), w)
            }
            None => {
                let text = if rule.key.is_empty() {
                    UNSET
                } else {
                    &rule.key
                };
                let w = u16::try_from(text.chars().take(48).count()).unwrap_or(48) * 8 + 8;
                (
                    row([column([
                        spacer().height((24 - LABEL_LINE) / 2),
                        label(capture.unwrap_or("keyboard-unset"), text)
                            .control_style(ControlStyle {
                                text: theme.secondary,
                                trailing: true,
                                ..Default::default()
                            })
                            .height(LABEL_LINE),
                    ])
                    .gap(0)]),
                    w,
                )
            }
        };
        let group = group.width(group_width).height(24);
        widths.push(if captioned {
            let scope = rule
                .when
                .as_deref()
                .filter(|w| !w.is_empty())
                .map(condition_label);
            let scope_width = scope.map_or(0, |s| {
                u16::try_from(s.chars().take(48).count()).unwrap_or(48) * CAPTION_CHAR_WIDTH + 4
            });
            overhang = if scope.is_some() { CAPTION_OVERHANG } else { 0 };
            let w = group_width.max(scope_width) + overhang;
            let under = match scope {
                Some(scope) => label("keyboard-when", scope).control_style(ControlStyle {
                    text: caption,
                    line_height: Some(CONDITION_CAPTION_HEIGHT.into()),
                    trailing: true,
                    ..Default::default()
                }),
                None => spacer(),
            };
            keys.push(
                column([
                    row([spacer(), group, spacer().width(overhang)])
                        .gap(0)
                        .height(24),
                    spacer().height(CAPTION_DROP),
                    under.height(CONDITION_CAPTION_HEIGHT),
                ])
                .gap(0)
                .width(w),
            );
            w
        } else {
            overhang = 0;
            keys.push(group);
            group_width
        });
    }
    let total = widths.into_iter().fold(0u16, u16::saturating_add);
    let width = if total > 404 && keys.len() > 1 {
        let count = keys.len().div_ceil(2);
        keys = vec![label("keyboard-more", format!("{count} shortcuts"))
            .control_style(ControlStyle {
                text: theme.secondary,
                trailing: true,
                ..Default::default()
            })
            .height(24)];
        overhang = 0;
        118
    } else {
        total.min(404)
    };
    let height = line_height(item);
    let (title_line, title_box) = if cfg!(target_os = "macos") {
        (TITLE_LINE, TITLE_LINE)
    } else {
        (f64::from(LABEL_LINE), 24.)
    };
    let title_top = floor_to_pixel((f64::from(height) - title_line) / 2.);
    let options = options_mark(
        Rgb::from_hex(appearance::prose().palette.text[3]),
        theme,
        item,
    );
    let line = row([
        spacer().width(ROW_LEADING_INSET),
        column([
            spacer().exact_height(title_top),
            label("action", item.label.as_ref())
                .control_style(ControlStyle {
                    text: theme.body,
                    line_height: cfg!(target_os = "macos").then_some(TITLE_LINE),
                    ..Default::default()
                })
                .exact_height(title_box),
        ])
        .gap(0),
        column([
            spacer().height(KEYCAP_TOP),
            row(keys).gap(0).height(height - KEYCAP_TOP),
        ])
        .gap(0)
        .width(width),
        spacer().width(OPTIONS_GAP - overhang),
        column([spacer().height((height - 24) / 2), options])
            .gap(0)
            .width(OPTIONS_WIDTH),
        spacer().width(ROW_TRAILING_INSET),
    ])
    .gap(0)
    .height(height);
    let edge = || spacer().height(CARD_RULE);
    match item.leading.as_deref() {
        Some(title) => column([
            spacer().height(SECTION_GAP),
            label("keyboard-section", title)
                .control_style(ControlStyle {
                    text: TextStyle {
                        foreground: Some(Rgb::from_hex(appearance::prose().palette.text[0])),
                        ..theme.body
                    },
                    ..Default::default()
                })
                .height(SECTION_TITLE_LINE)
                .padding_xy(SECTION_TITLE_INSET, 0),
            spacer().height(SECTION_TITLE_GAP),
            edge(),
            line,
            edge(),
        ])
        .gap(0),
        None => column([line, edge()]).gap(0),
    }
}
