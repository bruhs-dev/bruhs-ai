use super::*;
use crate::appearance::choices::Field;
use bruhs_ui::controls::SWITCH_WIDTH;

mod cards;
pub(super) mod contrast;

pub(super) fn sized(view: View<Action>) -> View<Action> {
    let height = view.natural_height();
    view.exact_height(height)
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
    Contrast(contrast::Event),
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
            Self::Scheme => ("theme-scheme", "theme-scheme-name", "Color scheme"),
            Self::Light => ("theme-light-family", "theme-light-label", "Light theme"),
            Self::Dark => ("theme-dark-family", "theme-dark-label", "Dark theme"),
        }
    }
}

impl Sidebar {
    pub(super) fn theme_settings(&self, width: f64) -> View<Action> {
        let theme = appearance::theme();
        let ring = cards::ring();
        let rule = || spacer().height(1).background(ring);
        let sections = [
            self.scheme_selector(width),
            rule(),
            cards::preview(width - 2.),
            rule(),
            sized(self.cards(width)),
        ];
        parts::framed(
            sized(column(sections).gap(0).background(theme.surface)),
            ring,
            cards::FRAME_RADIUS,
        )
    }

    pub(super) fn theme_defaults(&self, s: &parts::Style) -> Vec<(View<Action>, u16)> {
        self.pickers(&[Field::Scheme, Field::Light, Field::Dark], s)
    }

    pub(super) fn scheme_key(&self) -> Key {
        cards::SCHEMES[self.layout.themes.options(Field::Scheme).1].0
    }

    pub(super) fn font_settings(&self, s: &parts::Style) -> (View<Action>, u16) {
        let show = self.dock.settings.fonts_open;
        let status = if show { "expanded" } else { "collapsed" };
        let header = parts::disclosure(
            (FONTS, "Fonts"),
            (show, &format!("Fonts, {status}")),
            act(Change::Fonts),
            s,
        );
        let mut rows = vec![header];
        if show {
            let fields = [
                Field::Interface,
                Field::Prompt,
                Field::Code,
                Field::Terminal,
            ];
            rows.extend(self.pickers(&fields, s));
        }
        parts::card(rows, s)
    }

    fn pickers(&self, fields: &[Field], s: &parts::Style) -> Vec<(View<Action>, u16)> {
        let mut rows = Vec::new();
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
            } else {
                let (mut items, index) = choices.options(field);
                selected_name = items.swap_remove(index);
                &selected_name
            };
            let detail = match (field, choices.separate()) {
                (Field::Code, true) => "Includes tool output and diffs.",
                (Field::Code, false) => "Prompts, code, and the terminal.",
                _ => "",
            };
            let control = parts::dropdown(key, name, value, act(Change::Open(field)), s);
            rows.push(
                parts::Setting::new((title, "settings-font-description"), name, detail).view(
                    Some(control),
                    (parts::CONTROL_WIDTH, parts::SELECT_HEIGHT),
                    s,
                ),
            );
            if self.dock.settings.choosing_theme == Some(field) {
                let (items, selected) = choices.options(field);
                let choose: fn(u64) -> Action = match field {
                    Field::Interface => |i| act(Change::Select(Field::Interface, i)),
                    Field::Code => |i| act(Change::Select(Field::Code, i)),
                    Field::Prompt => |i| act(Change::Select(Field::Prompt, i)),
                    Field::Terminal => |i| act(Change::Select(Field::Terminal, i)),
                    Field::Scheme => |i| act(Change::Select(Field::Scheme, i)),
                    Field::Light => |i| act(Change::Select(Field::Light, i)),
                    Field::Dark => |i| act(Change::Select(Field::Dark, i)),
                };
                rows.push(parts::choices(
                    (ROWS, name),
                    items,
                    Some(selected),
                    choose,
                    s,
                ));
            }
            if field == Field::Interface {
                let name = "Separate fonts";
                let switch = parts::switch_with(
                    "settings-separate-fonts",
                    name,
                    (choices.separate(), true),
                    act(Change::Separate),
                    s,
                );
                rows.push(
                    parts::Setting::new(
                        ("separate-fonts-label", "separate-fonts-detail"),
                        name,
                        "",
                    )
                    .view(Some(switch), (SWITCH_WIDTH, SWITCH_WIDTH), s),
                );
            }
        }
        rows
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
            Change::Contrast(event) => self.contrast_event(event, cx),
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
                self.dock.settings.wrap_open = false;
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
