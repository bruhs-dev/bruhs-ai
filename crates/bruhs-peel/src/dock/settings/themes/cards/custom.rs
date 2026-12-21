use super::*;
use crate::appearance::choices::Choices;
use bruhs_models::theme::{self, Mode, Role, Theme};
use std::sync::Arc;

struct Keys {
    pair: Key,
    light: Key,
    dark: Key,
    copy: Key,
    edit: Key,
    export: Key,
    remove: Key,
}

macro_rules! card_keys {
    ($($n:literal),*)=>{[$(Keys{
        pair:concat!("custom-theme-",$n),
        light:concat!("custom-light-",$n),
        dark:concat!("custom-dark-",$n),
        copy:concat!("custom-copy-",$n),
        edit:concat!("custom-edit-",$n),
        export:concat!("custom-export-",$n),
        remove:concat!("custom-remove-",$n),
    }),*]};
}

const KEYS: [Keys; 6] = card_keys!(0, 1, 2, 3, 4, 5);

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Use(Option<Mode>),
    Copy,
    Edit,
    Export,
    Remove,
}

#[derive(Clone)]
pub(crate) struct Choice {
    pub(in crate::dock::settings::themes) file: Arc<Theme>,
    pub(in crate::dock::settings::themes) origin: Key,
    pub(in crate::dock::settings::themes) kind: Kind,
    index: usize,
}

impl Choice {
    pub(in crate::dock::settings::themes) fn current(&self, sidebar: &Sidebar) -> bool {
        let choices = &sidebar.layout.themes;
        let page = sidebar.dock.settings.theme_page.min(last_page(choices));
        self.index / KEYS.len() == page
            && choices.installed().get(self.index) == Some(self.file.as_ref())
    }
}

fn last_page(choices: &Choices) -> usize {
    choices.installed().len().saturating_sub(1) / KEYS.len()
}

fn button_action(event: palette::Event) -> Action {
    act(Change::Palette(event))
}

fn heading_style(label: String) -> ControlStyle {
    ControlStyle {
        text: TextStyle {
            font: appearance::medium(),
            size: 13,
            ..appearance::theme().body
        },
        leading: true,
        text_padding: Some((5, 0)),
        accessibility_label: Some(label),
        ..Default::default()
    }
}

fn swatch(mode: Mode, colors: &theme::Tokens) -> Arc<peel::RowMark> {
    use theme::color::Rgb as Color;
    let base = ThemeFamily::Bruhs.palette(mode.into());
    let color = |role, fallback| {
        let background = Color::hex(fallback);
        colors
            .get(&role)
            .and_then(|s| theme::color::over(background, s))
            .unwrap_or(background)
    };
    let canvas = color(Role::Canvas, base.surface[0]);
    let accent = color(Role::AccentFill, base.accent[4]);
    let mut dots: Vec<_> = (0..24u16)
        .map(|i| {
            let fill = canvas.mix(accent, f64::from(i) / 23.);
            peel::MarkDot {
                x: 576 + 12 * i,
                y: 640 - 15 * i,
                radius: 480 - 20 * i,
                stroke: 0,
                color: Rgb::from_hex(fill.to_hex()),
            }
        })
        .collect();
    dots.push(peel::MarkDot {
        x: 576,
        y: 640,
        radius: 480,
        stroke: 36,
        color: Rgb::from_hex(base.surface[4]),
    });
    Arc::new(peel::RowMark::new(String::new(), Default::default(), 0).with_dots(20, dots.into()))
}

fn card(choices: &Choices, index: usize, compact: bool) -> View<Action> {
    let file = Arc::new(choices.installed()[index].clone());
    let keys = &KEYS[index % KEYS.len()];
    let action = |origin, kind| {
        button_action(palette::Event::Custom(Choice {
            file: file.clone(),
            origin,
            kind,
            index,
        }))
    };
    let active = |mode| choices.palette_selected(mode, &file.id);
    let pair = file.modes.keys().copied().all(active);
    let scope = if file.modes.len() == 2 {
        "light and dark modes"
    } else if file.modes.contains_key(&Mode::Light) {
        "light mode"
    } else {
        "dark mode"
    };
    let name = &file.name;
    let selected = |active| if active { ", selected" } else { "" };
    let theme = appearance::theme();
    let fill = if pair { theme.selection } else { theme.window };
    let mut heading = vec![button(
        keys.pair,
        if pair {
            format!("{name}  ✓")
        } else {
            name.to_owned()
        },
        action(keys.pair, Kind::Use(None)),
    )
    .height(28)
    .background(fill)
    .corner_radius(6)
    .control_style(heading_style(format!(
        "Use {name} for {scope}{}",
        selected(pair)
    )))];
    let mut tools = vec![];
    for (key, kind, title, icon) in [
        (keys.copy, Kind::Copy, "Edit a copy of", icons::FILE_PLUS),
        (keys.edit, Kind::Edit, "Edit", icons::PENCIL),
        (keys.export, Kind::Export, "Export", icons::DOWNLOAD),
        (keys.remove, Kind::Remove, "Remove", icons::CLOSE),
    ] {
        if file.managed && matches!(kind, Kind::Edit | Kind::Remove) {
            continue;
        }
        tools.push(
            button(key, format!("{title} {name}"), action(key, kind))
                .width(26)
                .height(26)
                .background(fill)
                .corner_radius(6)
                .control_style(ControlStyle {
                    icon_only: true,
                    text: theme.secondary,
                    svg: Some(appearance::icon(icon, "").bytes),
                    svg_size: Some(16),
                    ..Default::default()
                }),
        );
    }
    let mut content = vec![];
    if compact {
        content.push(row(heading).height(28));
        content.push(row(tools).gap(4).height(26));
    } else {
        heading.extend(tools);
        content.push(row(heading).gap(3).height(28).center_items());
    }
    let halves = [
        (keys.light, Mode::Light, "Light"),
        (keys.dark, Mode::Dark, "Dark"),
    ]
    .into_iter()
    .filter_map(|(key, mode, label)| {
        let colors = file.modes.get(&mode)?;
        let on = active(mode);
        let fill = if on { theme.selection } else { theme.window };
        Some(
            button(
                key,
                if on {
                    format!("{label} ✓")
                } else {
                    label.to_owned()
                },
                action(key, Kind::Use(Some(mode))),
            )
            .height(30)
            .background(fill)
            .corner_radius(6)
            .control_style(ControlStyle {
                text: TextStyle {
                    size: 12,
                    ..theme.body
                },
                row_mark: Some(swatch(mode, colors)),
                border: Some(appearance::card_ring(fill)),
                radius: 6,
                accessibility_label: Some(format!("Use {name} for {label} mode{}", selected(on))),
                ..Default::default()
            }),
        )
    });
    content.push(row(halves).gap(4).height(30));
    column(content)
        .gap(6)
        .padding(8)
        .height(if compact { 114 } else { 80 })
        .background(fill)
        .corner_radius(8)
}

pub(super) fn append(
    sidebar: &Sidebar,
    cards: &mut Vec<View<Action>>,
    compact: bool,
) -> Option<View<Action>> {
    let choices = &sidebar.layout.themes;
    let last = last_page(choices);
    let page = sidebar.dock.settings.theme_page.min(last);
    let start = page * KEYS.len();
    for index in start..(start + KEYS.len()).min(choices.installed().len()) {
        cards.push(card(choices, index, compact));
    }
    if last == 0 {
        return None;
    }
    let page_button = |key, name, destination: usize| {
        button(
            key,
            name,
            button_action(palette::Event::Page(page, destination)),
        )
        .enabled(destination != page)
        .width(78)
    };
    Some(
        row([
            page_button("theme-prev", "Previous", page.saturating_sub(1)),
            label("theme-page", format!("{} of {}", page + 1, last + 1)),
            page_button("theme-next", "Next", (page + 1).min(last)),
        ])
        .gap(6)
        .height(32)
        .center_items(),
    )
}

impl Sidebar {
    pub(in crate::dock::settings::themes) fn theme_page(
        &mut self,
        from: usize,
        to: usize,
        cx: &mut Context<Action>,
    ) {
        let last = last_page(&self.layout.themes);
        if self.dock.settings.theme_page.min(last) != from || to > last || to.abs_diff(from) != 1 {
            return;
        }
        self.dock.settings.theme_page = to;
        cx.focus(KEYS[0].pair);
        cx.announce(&format!("Custom themes, page {} of {}", to + 1, last + 1));
    }
}
