use super::*;
use crate::appearance::choices::Field;

mod cards;

pub(super) fn sized(view: View<Action>) -> View<Action> {
    use bruhs_models::num::ToIntSaturating;
    let height = view.natural_height().to_u16_saturating();
    view.height(height)
}

pub(super) mod palette;
const FONTS: Key = "appearance-advanced-fonts";
const ROWS: Key = "theme-choices";
#[derive(Clone)]
pub(crate) enum Change {
    Preset(
        bruhs_ui::tokens::ThemeFamily,
        Option<bruhs_ui::tokens::ThemeMode>,
    ),
    Fonts,
    Contrast(Option<bool>),
    Scheme(usize),
    Open(Field),
    Select(Field, u64),
    Close,
    Separate,
    Palette(palette::Event),
}

fn act(change: Change) -> Action {
    edit(Edit::Theme(change))
}

impl Field {
    fn control(self) -> (Key, Key, &'static str) {
        match self {
            Self::Interface => (
                "settings-font-interface",
                "interface-label",
                "Interface font",
            ),
            Self::Code => ("settings-font-code", "code-font-label", "Code font"),
            Self::Terminal => (
                "settings-font-terminal",
                "terminal-font-label",
                "Terminal font",
            ),
            Self::Prompt => ("settings-font-prompt", "prompt-font-label", "Prompt font"),
            Self::Contrast => ("contrast-value", "contrast-label", "Contrast"),
            Self::Scheme => ("theme-scheme", "theme-scheme-label", "Color scheme"),
            Self::Light => ("theme-light-family", "theme-light-label", "Light theme"),
            Self::Dark => ("theme-dark-family", "theme-dark-label", "Dark theme"),
        }
    }
}

impl Sidebar {
    pub(super) fn theme_settings(&self, width: f64) -> View<Action> {
        let theme = appearance::theme();
        let fields = [Field::Light, Field::Dark];
        let inline = width >= 692.
            && !matches!(
                self.dock.settings.choosing_theme,
                Some(Field::Dark | Field::Light | Field::Scheme)
            );
        let selection = if width < 510.
            || self
                .dock
                .settings
                .choosing_theme
                .is_some_and(|f| fields.contains(&f))
        {
            self.pickers(width, &fields)
        } else {
            let choices = &self.layout.themes;
            row(fields.map(|field| {
                let (key, _, name) = field.control();
                let (items, index) = choices.options(field);
                let value = &items[index];
                let short = if inline {
                    name.trim_end_matches(" theme")
                } else {
                    name
                };
                button(key, format!("{short}: {value}"), act(Change::Open(field)))
                    .height(32)
                    .background(theme.surface)
                    .corner_radius(7)
                    .control_style(ControlStyle {
                        leading: true,
                        text_padding: Some((5, 0)),
                        text: if inline {
                            TextStyle {
                                size: 12,
                                ..theme.body
                            }
                        } else {
                            theme.body
                        },
                        accessory: Some((appearance::icon(icons::CHEVRON_DOWN, "").bytes, 12)),
                        accessibility_label: Some(format!("{name}, {value}")),
                        ..Default::default()
                    })
            }))
            .gap(8)
            .height(32)
        };
        let mut selection = Some(selection);
        let ring = keyboard::section_cards().ring;
        let header = if self.dock.settings.choosing_theme == Some(Field::Scheme) {
            sized(column([self.pickers(width - 24., &[Field::Scheme])]).padding_xy(12, 8))
        } else {
            self.scheme_selector(width, if inline { selection.take() } else { None })
        };
        let rule = || spacer().height(1).background(ring);
        let mut sections = vec![
            header,
            rule(),
            cards::preview(width),
            rule(),
            sized(self.cards(width)),
        ];
        if let Some(selection) = selection {
            sections.push(sized(column([selection]).padding_xy(12, 6)));
        }
        parts::framed(
            sized(column(sections).gap(0).background(theme.surface)),
            ring,
            10,
        )
    }

    pub(super) fn font_settings(&self, width: f64) -> View<Action> {
        let theme = appearance::theme();
        let show = self.dock.settings.fonts_open;
        let status = if show { "expanded" } else { "collapsed" };
        let header = button(FONTS, "Fonts", act(Change::Fonts))
            .height(36)
            .background(theme.surface)
            .corner_radius(8)
            .control_style(ControlStyle {
                leading: true,
                text: TextStyle {
                    font: appearance::medium(),
                    ..theme.body
                },
                svg: Some(
                    appearance::icon(
                        if show {
                            icons::CHEVRON_DOWN
                        } else {
                            icons::CHEVRON_RIGHT
                        },
                        "",
                    )
                    .bytes,
                ),
                svg_size: Some(13),
                svg_spacing: 6,
                text_padding: Some((12, 0)),
                accessibility_label: Some(format!("Fonts, {status}")),
                ..Default::default()
            });
        let mut rows = vec![header];
        if show {
            rows.push(
                self.pickers(
                    width - 32.,
                    &[
                        Field::Interface,
                        Field::Prompt,
                        Field::Code,
                        Field::Terminal,
                    ],
                )
                .padding_xy(8, 4),
            );
        }
        let card = column(rows).padding(4).gap(6).background(theme.surface);
        parts::framed(sized(card), keyboard::section_cards().ring, 10)
    }

    pub(super) fn contrast_settings(&self, width: f64) -> View<Action> {
        self.pickers(width - 24., &[Field::Contrast])
    }

    fn contrast_buttons(&self, value: View<Action>) -> View<Action> {
        let theme = appearance::theme();
        let current = self.layout.themes.contrast();
        let step = |key, text, description, increase, enabled| {
            button(key, text, act(Change::Contrast(increase)))
                .enabled(enabled)
                .height(34)
                .width(34)
                .corner_radius(8)
                .background(Rgb::from_hex(appearance::prose().palette.surface[2]))
                .control_style(ControlStyle {
                    text: if enabled { theme.body } else { theme.secondary },
                    accessibility_label: Some(format!("{description}, currently {current}%")),
                    ..Default::default()
                })
        };
        let mut buttons = vec![
            step(
                "contrast-less",
                "−",
                "Decrease contrast",
                Some(false),
                current > 50,
            ),
            value,
            step(
                "contrast-more",
                "+",
                "Increase contrast",
                Some(true),
                current < 200,
            ),
        ];
        if current != 100 {
            buttons.push(step(
                "contrast-reset",
                "↺",
                "Reset contrast to 100%",
                None,
                true,
            ));
        }
        row(buttons).gap(6).height(34)
    }

    fn pickers(&self, width: f64, fields: &[Field]) -> View<Action> {
        let theme = appearance::theme();
        let mut views = Vec::new();
        let mut total = 0;
        let choices = &self.layout.themes;
        for &field in fields {
            if !choices.separate() && matches!(field, Field::Prompt | Field::Terminal) {
                continue;
            }
            let (key, title, name) = field.control();
            let name = if field == Field::Code && !choices.separate() {
                "Shared font"
            } else {
                name
            };
            let selected_name;
            let value = if field.is_font() {
                let current = choices.font_name(field);
                if current.is_empty() {
                    field.default_face()
                } else {
                    current
                }
            } else if field == Field::Contrast {
                selected_name = format!("{}%", choices.contrast());
                &selected_name
            } else {
                let (mut items, index) = choices.options(field);
                selected_name = items.swap_remove(index);
                &selected_name
            };
            let mut caption = parts::title(title, name);
            let detail = field == Field::Code && width >= 540.;
            if detail {
                let note = if choices.separate() {
                    "Includes tool output and diffs."
                } else {
                    "Prompts, code, and the terminal."
                };
                caption = column([
                    caption,
                    label("settings-font-description", note)
                        .height(20)
                        .control_style(ControlStyle {
                            text: TextStyle {
                                size: 12,
                                ..theme.secondary
                            },
                            ..Default::default()
                        }),
                ])
                .gap(2)
                .height(42);
            }

            let button = button(key, value, act(Change::Open(field)))
                .height(34)
                .background(Rgb::from_hex(appearance::prose().palette.surface[2]))
                .corner_radius(8)
                .control_style(ControlStyle {
                    text: theme.body,
                    leading: true,
                    text_padding: Some((12, 0)),
                    accessory: Some((appearance::icon(icons::CHEVRON_DOWN, "").bytes, 12)),
                    accessibility_label: Some(format!("{name}, {value}")),
                    ..Default::default()
                });
            let button = if field == Field::Contrast {
                self.contrast_buttons(button)
            } else {
                button
            };
            if width < 480. {
                views.push(column([caption, button]).gap(4).height(62));
                total += 70;
            } else {
                let h = if detail { 56 } else { 42 };
                let control_width = if width >= 600. { 320 } else { 268 };
                views.push(
                    row([caption, button.width(control_width)])
                        .center_items()
                        .height(h),
                );
                total += h + 8;
            }
            if self.dock.settings.choosing_theme == Some(field) {
                let (items, selected) = choices.options(field);
                let rows = Rows::new((0u64..).zip(items).map(|(i, label)| Item::new(i, label)))
                    .expect("unique theme rows");
                let height = 32 * u16::try_from(rows.items().len().min(6)).unwrap_or(6) + 2;
                let choose: fn(u64) -> Action = match field {
                    Field::Interface => |i| act(Change::Select(Field::Interface, i)),
                    Field::Code => |i| act(Change::Select(Field::Code, i)),
                    Field::Prompt => |i| act(Change::Select(Field::Prompt, i)),
                    Field::Terminal => |i| act(Change::Select(Field::Terminal, i)),
                    Field::Contrast => |i| act(Change::Select(Field::Contrast, i)),
                    Field::Scheme => |i| act(Change::Select(Field::Scheme, i)),
                    Field::Light => |i| act(Change::Select(Field::Light, i)),
                    Field::Dark => |i| act(Change::Select(Field::Dark, i)),
                };
                views.push(
                    list_box(ROWS, name, rows, choose)
                        .wrap_navigation()
                        .initial_selection(selected as u64)
                        .height(height),
                );
                total += height + 8;
            }
            if field == Field::Interface {
                let switch = appearance::controls().switch(
                    "settings-separate-fonts",
                    "Separate fonts",
                    (choices.separate(), true),
                    act(Change::Separate),
                    theme.window,
                    theme.surface,
                );
                views.push(
                    row([
                        peel::label("separate-fonts-label", "Separate fonts"),
                        switch.height(36),
                    ])
                    .gap(10)
                    .center_items()
                    .height(40),
                );
                total += 48;
            }
        }
        column(views).gap(8).height(total - 8)
    }

    pub(super) fn theme_event(&mut self, change: Change, cx: &mut Context<Action>) {
        let settings = &self.dock.settings;
        if !matches!(change, Change::Palette(_))
            && (!matches!(self.dock.overlay, Overlay::Settings(_))
                || !settings.appearance_active()
                || settings.palette.is_some())
        {
            return;
        }
        match change {
            Change::Preset(family, mode) => self.select_preset(family, mode, cx),
            Change::Scheme(index) => {
                if self.layout.themes.select(Field::Scheme, index).is_none() {
                    return;
                }
                self.dock.settings.choosing_theme = None;
                self.apply_theme(cx);
                cx.focus(cards::SCHEMES[index].0);
            }
            Change::Contrast(increase) => {
                let choices = &mut self.layout.themes;
                let current = choices.contrast();
                let (target, key) = match increase {
                    Some(true) if current < 200 => (current / 5 * 5 + 5, "contrast-more"),
                    Some(false) if current > 50 => ((current - 1) / 5 * 5, "contrast-less"),
                    None if current != 100 => (100, "contrast-value"),
                    _ => return,
                };
                self.dock.settings.choosing_theme = None;
                choices.set_contrast(target);
                self.apply_theme(cx);
                cx.focus(if target == 50 || target == 200 {
                    "contrast-value"
                } else {
                    key
                });
            }
            Change::Fonts => {
                let settings = &mut self.dock.settings;
                settings.choosing_theme = None;
                settings.fonts_open = !settings.fonts_open;
                cx.focus(FONTS);
            }
            Change::Palette(event) => self.palette_event(event, cx),
            Change::Separate => {
                self.dock.settings.choosing_theme = None;
                self.layout.themes.toggle_fonts();
                self.apply_theme(cx);
                cx.focus("settings-separate-fonts");
            }
            Change::Open(field) => {
                if field.is_font() && !settings.fonts_open {
                    return;
                }
                self.dock.settings.choosing_theme = Some(field);
                cx.select(ROWS, self.layout.themes.options(field).1 as u64);
                cx.focus(ROWS);
            }
            Change::Close => {
                if let Some(field) = self.dock.settings.choosing_theme.take() {
                    cx.focus(field.control().0);
                }
            }
            Change::Select(field, id) => {
                if self.dock.settings.choosing_theme != Some(field) {
                    return;
                }
                let Ok(index) = usize::try_from(id) else {
                    return;
                };
                if self.layout.themes.select(field, index).is_none() {
                    return;
                }
                self.dock.settings.choosing_theme = None;
                cx.focus(field.control().0);
                self.apply_theme(cx);
            }
        }
    }
}

impl Sidebar {
    pub(super) fn apply_theme(&mut self, cx: &mut Context<Action>) {
        self.appearance = self.layout.themes.resolve(self.appearance);
        let _appearance = self.appearance.enter();
        for thread in self
            .threads
            .values_mut()
            .chain(self.archive.threads.values_mut())
        {
            thread.reply.reset_wrapping();
        }
        self.refresh();
        if let Some(copy) = &mut self.workspace_copy {
            copy.save_theme(&self.layout.themes.edits, cx);
        }
        self.schedule_checkpoint(cx, false);
    }
}
