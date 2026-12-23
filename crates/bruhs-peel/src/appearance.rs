use bruhs_ui::{
    controls::{EffortIndicator, FieldColors},
    text::Prose,
    tokens::{Palette, ThemeFamily, ThemeMode},
};
use peel::{Font, Rgb, TextStyle, Theme};
use serde::Deserialize;
use std::cell::Cell;

pub(crate) mod choices;
mod contrast;
mod fonts;
mod stylesheet;
pub(crate) use fonts::{prompt_font, terminal_font};
#[cfg(any(test, feature = "test-support"))]
pub(crate) mod fixture;
#[cfg(all(test, target_os = "macos"))]
mod palette_tests;
#[cfg(test)]
pub(crate) mod tests;

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub(crate) struct Wrapping {
    pub(crate) wrap: Option<bool>,
}

impl crate::Sidebar {
    pub(crate) fn apply_launch_appearance(&mut self, desktop: Desktop, choices: choices::Choices) {
        self.layout.themes.attach(choices);
        let desktop = if !self.layout.themes.edits.is_empty() {
            self.layout.themes.resolve(desktop)
        } else {
            desktop
        };
        self.appearance = self
            .layout
            .wrapping
            .map_or(desktop, |prefs| desktop.with_code_wrap(prefs.wrap));
        self.panel.set_default_wrap(self.appearance.wrap_code);
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Desktop {
    mode: ThemeMode,
    palette: Palette,
    contrast: u8,
    sidebar: Option<Rgb>,
    floating: Option<Rgb>,
    bubble: Option<Rgb>,
    code: Option<Rgb>,
    pub(crate) terminal: crate::terminal::Colors,
    sidebar_label: Option<Rgb>,
    sidebar_selection: Option<Rgb>,
    fields: FieldRoles,
    composer: FieldColors,
    fonts: fonts::Faces,
    pub(crate) wrap_code: Option<bool>,
    pub(crate) detail_rows: crate::details::Preferences,
    pub(crate) effort_bars: Option<EffortIndicator>,
}

#[derive(Clone, Copy, Debug)]
struct FieldRoles {
    fill: Option<[u8; 4]>,
    placeholder: Option<[u8; 4]>,
    ring: Option<[u8; 4]>,
}

fn composite(rgba: [u8; 4], Rgb(r, g, b): Rgb) -> Rgb {
    Rgb::from_hex(bruhs_models::theme::color::composite(
        rgba,
        u32::from_be_bytes([0, r, g, b]),
    ))
}

impl FieldRoles {
    fn resolve(
        self,
        palette: &Palette,
        mode: ThemeMode,
        fill: Rgb,
        value: u32,
        ring: Option<Rgb>,
    ) -> FieldColors {
        FieldColors::resolve(
            palette,
            mode,
            fill,
            Rgb::from_hex(value),
            self.placeholder.map(|rgba| composite(rgba, fill)),
            self.ring.map(|rgba| composite(rgba, fill)).or(ring),
        )
    }
}

thread_local! {
    static CURRENT: Cell<Desktop> = Cell::new(Desktop::default());
}

impl Default for Desktop {
    fn default() -> Self {
        Self::builtin(ThemeMode::Dark, ThemeFamily::Bruhs)
    }
}

impl Desktop {
    fn builtin(mode: ThemeMode, family: ThemeFamily) -> Self {
        Self::preset(mode, family, 100)
    }

    fn preset(mode: ThemeMode, family: ThemeFamily, contrast: u8) -> Self {
        Self::resolve(mode, *family.palette(mode), &Default::default(), contrast)
    }

    fn resolve(
        mode: ThemeMode,
        palette: Palette,
        roles: &std::collections::BTreeMap<bruhs_models::theme::Role, [u8; 4]>,
        contrast: u8,
    ) -> Self {
        use bruhs_models::theme::{color::composite, Role};
        let palette = contrast::palette(palette, contrast);
        let color = |role, background| roles.get(&role).map(|&rgba| composite(rgba, background));
        let canvas = palette.surface[0];
        let sidebar = color(Role::Sidebar, canvas);
        let rail = sidebar.unwrap_or(palette.surface[1]);
        let fields = FieldRoles {
            fill: roles.get(&Role::Field).copied(),
            placeholder: roles.get(&Role::FieldPlaceholder).copied(),
            ring: roles.get(&Role::Ring).copied(),
        };
        let draft = Rgb::from_hex(color(Role::Field, canvas).unwrap_or(palette.surface[1]));
        let ring = overlay(
            draft,
            if mode == ThemeMode::Dark {
                Rgb(255, 255, 255)
            } else {
                Rgb(0, 0, 0)
            },
            bruhs_ui::tokens::CHAT_COMPOSER_RING_PERCENT,
        );
        Self {
            mode,
            palette,
            contrast,
            terminal: crate::terminal::Colors::resolve(mode, palette, roles),
            sidebar: sidebar.map(Rgb::from_hex),
            floating: color(Role::SurfaceFloating, canvas).map(Rgb::from_hex),
            bubble: color(Role::ChatBubble, canvas).map(Rgb::from_hex),
            code: color(Role::Code, canvas).map(Rgb::from_hex),
            sidebar_label: color(Role::SidebarLabel, rail).map(Rgb::from_hex),
            sidebar_selection: color(Role::SidebarSelection, rail).map(Rgb::from_hex),
            fields,
            fonts: Default::default(),
            wrap_code: None,
            detail_rows: Default::default(),
            effort_bars: None,
            composer: fields.resolve(&palette, mode, draft, palette.text[0], Some(ring)),
        }
    }

    pub(crate) fn with_custom_themes(self, library: Option<serde_json::Value>) -> Self {
        use bruhs_models::theme::{self, Mode};
        let Some(serde_json::Value::Object(mut library)) = library else {
            return self;
        };
        let mode = Mode::from(self.mode);
        let key = match mode {
            Mode::Dark => "dark",
            Mode::Light => "light",
        };
        let (Some(serde_json::Value::String(id)), Some(serde_json::Value::Array(entries))) =
            (library.remove(key), library.remove("themes"))
        else {
            return self;
        };
        let reference = |mode: Mode| (*ThemeFamily::Bruhs.palette(mode.into())).into();
        let Some(file) = entries
            .into_iter()
            .filter_map(|entry| theme::Theme::read_value(entry, reference).ok())
            .map(|loaded| loaded.theme)
            .find(|file| file.id == id)
        else {
            return self;
        };
        if !file.modes.contains_key(&mode) {
            return self;
        }
        self.preview_file(mode, &file)
    }

    pub(crate) fn with_fonts(self, saved: Option<&serde_json::Value>) -> Self {
        self.with_faces(fonts::Faces::read(saved, None))
            .with_code_wrap(
                saved
                    .and_then(|v| v.get("wrap"))
                    .and_then(serde_json::Value::as_bool),
            )
    }

    fn with_detail_rows(mut self, rows: crate::details::Preferences) -> Self {
        self.detail_rows = rows;
        self
    }

    pub(crate) fn with_code_wrap(mut self, enabled: Option<bool>) -> Self {
        self.wrap_code = enabled;
        self
    }

    fn with_effort_bars(mut self, enabled: bool) -> Self {
        self.effort_bars = enabled.then(|| EffortIndicator::new(&self.palette, self.composer.fill));
        self
    }

    pub(crate) fn from_saved(value: &serde_json::Value) -> Self {
        let mode = match value.get("scheme") {
            Some(serde_json::Value::String(id)) if id == "light" => ThemeMode::Light,
            Some(serde_json::Value::String(id)) if id == "dark" => ThemeMode::Dark,
            Some(serde_json::Value::String(id)) if id == "system" => Self::system_mode(),
            None if value.is_object() => Self::system_mode(),
            _ => return Self::default(),
        };
        let key = match mode {
            ThemeMode::Light => "light_theme",
            ThemeMode::Dark => "dark_theme",
        };
        let family = value
            .get(key)
            .and_then(|value| ThemeFamily::deserialize(value).ok())
            .unwrap_or_default();
        Self::preset(mode, family, contrast::read(value.get("contrast")))
            .with_detail_rows(
                value
                    .get("thread_details")
                    .and_then(|v| crate::details::Preferences::deserialize(v).ok())
                    .unwrap_or_default(),
            )
            .with_effort_bars(
                value
                    .get("effort_label")
                    .and_then(serde_json::Value::as_bool)
                    == Some(false),
            )
    }

    fn system_mode() -> ThemeMode {
        #[cfg(target_os = "macos")]
        if peel::system_dark() == Some(false) {
            return ThemeMode::Light;
        }
        ThemeMode::Dark
    }

    #[must_use]
    pub(crate) fn current() -> Self {
        CURRENT.get()
    }

    pub(crate) fn enter(self) -> impl Drop {
        struct Restore(Desktop, std::marker::PhantomData<*const ()>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.set(self.0);
            }
        }
        Restore(CURRENT.replace(self), std::marker::PhantomData)
    }
}

macro_rules! face {
    ($name:literal) => {
        Font::Embedded(include_bytes!(concat!(
            "../../bruhs-desktop/assets/fonts/Monaspace",
            $name
        )))
    };
}

pub fn prose() -> Prose {
    let values = CURRENT.get();
    values.fonts.interface(themed_prose(values.palette))
}

pub fn prose_for(mode: ThemeMode) -> Prose {
    themed_prose(*ThemeFamily::Bruhs.palette(mode))
}

pub(crate) fn fruit(dark: u32, light: u32) -> Rgb {
    Rgb::from_hex(if CURRENT.get().mode == ThemeMode::Dark {
        dark
    } else {
        light
    })
}

pub(crate) fn danger_menu() -> Rgb {
    fruit(0xf06b65, 0xa03138)
}

pub(crate) fn danger_text() -> Rgb {
    fruit(bruhs_ui::tokens::LYCHEE_300_DARK, 0x8f2930)
}

pub(crate) fn floating() -> Rgb {
    CURRENT.get().floating.unwrap_or_else(|| theme().surface)
}

pub(crate) fn bubble(fallback: Rgb) -> Rgb {
    CURRENT.get().bubble.unwrap_or(fallback)
}

pub(crate) fn sidebar() -> Rgb {
    let colors = CURRENT.get();
    colors
        .sidebar
        .unwrap_or_else(|| Rgb::from_hex(colors.palette.surface[1]))
}

pub(crate) fn sidebar_label() -> TextStyle {
    let secondary = theme().secondary;
    TextStyle {
        foreground: CURRENT.get().sidebar_label.or(secondary.foreground),
        ..secondary
    }
}

pub(crate) fn sidebar_icon() -> peel::ControlStyle {
    if !cfg!(target_os = "macos") {
        return peel::ControlStyle::default();
    }
    let secondary = theme().secondary;
    peel::ControlStyle {
        text: TextStyle {
            foreground: Some(Rgb::from_hex(CURRENT.get().palette.text[3])),
            ..secondary
        },
        ..Default::default()
    }
}

pub(crate) fn sidebar_selection() -> Rgb {
    CURRENT
        .get()
        .sidebar_selection
        .unwrap_or_else(|| theme().selection)
}

pub(crate) fn modal_panel<A>(content: peel::View<A>) -> peel::View<A> {
    controls().modal_panel(content, ring_ink())
}

pub(crate) fn modal_ring(fill: Rgb) -> Rgb {
    controls().modal_ring(fill, ring_ink())
}

pub(crate) fn card_ring(fill: Rgb) -> Rgb {
    surface_ring(fill, 10)
}

pub(crate) fn surface_ring(fill: Rgb, percent: u8) -> Rgb {
    let ink = ring_ink().unwrap_or(if theme().dark {
        Rgb(255, 255, 255)
    } else {
        Rgb(0, 0, 0)
    });
    overlay(fill, ink, percent)
}

pub(crate) fn shelf_rule() -> Rgb {
    bruhs_ui::controls::overlay(
        sidebar(),
        Rgb::from_hex(CURRENT.get().palette.surface[2]),
        80,
    )
}

pub(crate) fn pane_border(fill: Rgb) -> Rgb {
    bruhs_ui::controls::overlay(fill, Rgb::from_hex(CURRENT.get().palette.surface[2]), 50)
}

fn ring_ink() -> Option<Rgb> {
    CURRENT.get().fields.ring.map(|[r, g, b, _]| Rgb(r, g, b))
}

pub(crate) fn draft_presentation() -> peel::edit::Presentation {
    peel::edit::Presentation {
        render: |source, style, accent| {
            let fonts = Prose {
                strong: face!("Neon-Bold.otf"),
                ..transcript()
            };
            bruhs_ui::input::markdown::editor_spans(source, style.text, accent, fonts)
        },
        accent: TextStyle {
            foreground: Some(composer().placeholder),
            background: Some(Rgb::from_hex(CURRENT.get().palette.surface[2])),
            ..TextStyle::default()
        },
    }
}

pub(crate) fn composer() -> FieldColors {
    CURRENT.get().composer
}

pub(crate) fn focus_ring(base: Rgb) -> Rgb {
    overlay(base, Rgb::from_hex(prose().palette.accent[3]), 50)
}

pub(crate) fn drop_ring() -> Rgb {
    Rgb::from_hex(prose().palette.accent[3])
}

pub(crate) fn drop_fill() -> Rgb {
    Rgb::from_hex(prose().palette.surface[2])
}

pub(crate) fn field_style(multiline: bool, background: Option<Rgb>) -> peel::ControlStyle {
    let colors = CURRENT.get();
    let base = background.unwrap_or_else(|| Rgb::from_hex(colors.palette.surface[0]));
    let fill = colors.fields.fill.map_or_else(
        || FieldColors::surface(base, colors.mode),
        |rgba| composite(rgba, base),
    );
    colors
        .fields
        .resolve(
            &colors.palette,
            colors.mode,
            fill,
            colors.palette.text[0],
            None,
        )
        .style(prose().body, multiline)
}

pub(crate) fn thread_actions() -> peel::RowActions {
    static MENU: std::sync::LazyLock<peel::SvgIcon> =
        std::sync::LazyLock::new(|| icon(bruhs_ui::icons::ELLIPSIS, "Thread actions"));
    let text = prose().palette.text;
    let hover = overlay(sidebar(), Rgb::from_hex(text[0]), 10);
    peel::RowActions {
        menu: &MENU,
        size: 24,
        image: 16,
        radius: 4,
        inset: 8,
        row_fill: Some(hover),
        button_fill: hover,
        menu_ink: Rgb::from_hex(text[4]),
        action_ink: Rgb::from_hex(text[3]),
        hover_ink: Rgb::from_hex(text[0]),
        caption: theme().secondary,
    }
}

pub(crate) fn sidebar_search() -> (peel::ControlStyle, Rgb) {
    let colors = CURRENT.get();
    let base = sidebar();
    let fill = colors.fields.fill.map_or_else(
        || overlay(base, Rgb::from_hex(colors.palette.surface[0]), 65),
        |rgba| composite(rgba, base),
    );
    let style = colors
        .fields
        .resolve(
            &colors.palette,
            colors.mode,
            fill,
            colors.palette.text[0],
            None,
        )
        .style(prose().body, false);
    let border =
        ring_ink().unwrap_or_else(|| overlay(base, Rgb::from_hex(colors.palette.surface[2]), 90));
    (style, border)
}

fn themed_prose(palette: Palette) -> Prose {
    Prose {
        palette,
        body: TextStyle {
            font: face!("Argon-Regular.otf"),
            foreground: Some(Rgb::from_hex(palette.text[1])),
            size: 13,
            ..TextStyle::default()
        },
        heading: face!("Xenon-Medium.otf"),
        strong: face!("Argon-SemiBold.otf"),
        emphasis: face!("Argon-Italic.ttf"),
        strong_emphasis: face!("Argon-MediumItalic.ttf"),
        code: face!("Neon-Regular.otf"),
        layout: None,
    }
}

/// The chat transcript's prose: Neon in a reading column with code panels.
pub fn transcript() -> Prose {
    let colors = CURRENT.get();
    let palette = colors.palette;
    let dark = colors.mode == ThemeMode::Dark;
    let ink = if dark {
        Rgb(255, 255, 255)
    } else {
        Rgb(0, 0, 0)
    };
    let base = prose();
    Prose {
        body: TextStyle {
            font: face!("Neon-Regular.otf"),
            ..base.body
        },
        strong: face!("Neon-SemiBold.otf"),
        emphasis: face!("Neon-Italic.ttf"),
        strong_emphasis: face!("Neon-MediumItalic.ttf"),
        layout: Some(bruhs_ui::text::Layout {
            inset: TRANSCRIPT_PROSE_INSET,
            end_inset: TRANSCRIPT_PROSE_INSET,
            line_height: 21,
            line_halves: 40,
            gap: 8,
            item_gap: 5,
            list_indent: 18,
            marker_gap: 5,
            chip_padding: 8,
            marker: Rgb::from_hex(palette.text[4]),
            chip: overlay(Rgb::from_hex(palette.surface[0]), ink, 5),
            code: code_panel(palette, dark, colors.wrap_code.unwrap_or(false)),
        }),
        ..base
    }
}

pub(crate) fn code_panel(palette: Palette, dark: bool, wrap: bool) -> bruhs_ui::text::CodePanel {
    let panel = CURRENT
        .get()
        .code
        .unwrap_or_else(|| Rgb::from_hex(palette.surface[1]));
    let ink = if dark {
        Rgb(255, 255, 255)
    } else {
        Rgb(0, 0, 0)
    };
    let syntax = |dark_hex, light_hex| Rgb::from_hex(if dark { dark_hex } else { light_hex });
    bruhs_ui::text::CodePanel {
        wrap,
        fill: panel,
        border: Some(overlay(panel, ink, 5)),
        radius: 14,
        padding_x: 12,
        padding_y: if cfg!(target_os = "macos") { 10 } else { 9 },
        size: 12,
        line_height: 19,
        line_halves: 37,
        syntax: [
            Rgb::from_hex(palette.text[4]),
            syntax(bruhs_ui::tokens::PANDAN_400_DARK, 0x286924),
            syntax(0xa87fcc, 0x724c92),
            Rgb::from_hex(palette.accent[3]),
            syntax(0x5b9adf, 0x225b96),
            syntax(bruhs_ui::tokens::DURIAN_400_DARK, 0x7f5707),
        ],
    }
}

/// Prose sits this far inside the transcript column; bubbles and panels
/// reach its edges.
pub const TRANSCRIPT_PROSE_INSET: u16 = 4;
pub(crate) const TRANSCRIPT_TEXT_X: u16 = 11 + 5 + TRANSCRIPT_PROSE_INSET;

pub fn theme() -> Theme {
    colors(CURRENT.get().mode, prose())
}

pub fn small_label() -> TextStyle {
    TextStyle {
        font: CURRENT
            .get()
            .fonts
            .ui(face!("ArgonTracked-Regular.ttf"), false),
        ..theme().secondary
    }
}

/// Argon at weight 500, the desktop's field label and panel title face.
pub fn medium() -> Font {
    CURRENT.get().fonts.ui(face!("Argon-Medium.otf"), true)
}

pub(crate) fn small_action_width(title: &str, size: u16) -> u16 {
    const TRACKED_ADVANCE: u64 = 1283;
    const UNITS_PER_EM: u64 = 2000;
    let count = u64::from(u32::try_from(title.chars().count()).unwrap_or(u32::MAX));
    let width = (count * u64::from(size) * TRACKED_ADVANCE).div_ceil(UNITS_PER_EM);
    u16::try_from(width + 2).unwrap_or(u16::MAX)
}

pub fn small_action() -> TextStyle {
    TextStyle {
        font: CURRENT
            .get()
            .fonts
            .ui(face!("ArgonTracked-Medium.ttf"), true),
        ..theme().secondary
    }
}

/// Monaspace Neon Medium, the calendar page's medium body face.
pub fn neon_medium() -> Font {
    face!("Neon-Medium.otf")
}

pub(crate) fn neon() -> Font {
    CURRENT.get().fonts.ui(face!("Neon-Regular.otf"), false)
}

pub fn theme_for(mode: ThemeMode) -> Theme {
    colors(mode, prose_for(mode))
}

fn colors(mode: ThemeMode, style: Prose) -> Theme {
    Theme {
        dark: mode == ThemeMode::Dark,
        window: Rgb::from_hex(style.palette.surface[0]),
        surface: Rgb::from_hex(style.palette.surface[1]),
        body: style.body,
        checks: Some(peel::CheckStyle {
            background: Rgb::from_hex(style.palette.surface[2]),
            border: Rgb::from_hex(style.palette.text[5]),
            selected: Rgb::from_hex(style.palette.accent[4]),
            mark: Rgb::from_hex(style.palette.surface[0]),
        }),
        selection: overlay(
            Rgb::from_hex(style.palette.surface[1]),
            Rgb::from_hex(style.palette.accent[4]),
            24,
        ),
        secondary: TextStyle {
            foreground: Some(Rgb::from_hex(style.palette.text[4])),
            size: 12,
            ..style.body
        },
        heading: TextStyle {
            font: style.heading,
            size: 16,
            foreground: Some(Rgb::from_hex(style.palette.text[0])),
            ..style.body
        },
    }
}

/// The title in a page's bar, at the size GPUI's `page_title` uses. An unstyled
/// heading takes the empty chat's larger size.
pub(crate) fn page_title<A>(key: peel::Key, text: impl Into<peel::Caption>) -> peel::View<A> {
    peel::heading(key, text)
        .height(20)
        .control_style(peel::ControlStyle {
            text: TextStyle {
                size: 15,
                ..theme().heading
            },
            line_height: Some(20.),
            ..Default::default()
        })
}

/// A titled button named `name` which draws no frame of its own.
pub(crate) fn frameless(name: impl Into<String>) -> peel::ControlStyle {
    peel::ControlStyle {
        text: theme().body,
        accessibility_label: Some(name.into()),
        ..Default::default()
    }
}

pub(crate) fn outline(theme: &Theme, background: Rgb) -> peel::ControlStyle {
    let ink = theme.heading.foreground.unwrap_or(background);
    peel::ControlStyle {
        text: TextStyle {
            size: 14,
            foreground: Some(ink),
            ..theme.body
        },
        radius: 8,
        border: Some(overlay(background, ink, 15)),
        ..Default::default()
    }
}

pub(crate) fn wrapped_lines(text: &str, width: f64, advance: f64) -> u16 {
    let columns = (width / advance).floor().max(1.);
    let mut used = 0.;
    let mut count = 1u16;
    for word in text.split_whitespace() {
        let length = f64::from(u32::try_from(word.chars().count()).unwrap_or(u32::MAX));
        if used > 0. && used + 1. + length > columns {
            count = count.saturating_add(1);
            used = length;
        } else {
            used += length + if used > 0. { 1. } else { 0. };
        }
        while used > columns {
            count = count.saturating_add(1);
            used -= columns;
        }
    }
    count
}

pub fn icon(path: &str, alt: &'static str) -> peel::SvgIcon {
    peel::SvgIcon {
        bytes: bruhs_ui::icons::load(path).expect("embedded Bruhs icon"),
        alt,
    }
}

pub(crate) fn claude_mark_in_link_color() -> &'static [u8] {
    use std::cell::RefCell;
    thread_local! {
        static MARKS: RefCell<Vec<(Rgb, &'static [u8])>> = const { RefCell::new(Vec::new()) };
    }
    let ink = Rgb::from_hex(prose().palette.accent[3]);
    MARKS.with_borrow_mut(|cache| {
        if let Some(&(_, bytes)) = cache.iter().find(|(color, _)| *color == ink) {
            return bytes;
        }
        let Rgb(r, g, b) = ink;
        let svg = include_str!("../../bruhs-desktop/assets/logos/claude.svg")
            .replace("#D97757", &format!("#{r:02X}{g:02X}{b:02X}"));
        let bytes: &'static [u8] = Box::leak(svg.into_bytes().into_boxed_slice());
        cache.push((ink, bytes));
        bytes
    })
}

pub use bruhs_ui::controls::overlay;

pub(crate) fn controls() -> bruhs_ui::controls::Controls {
    bruhs_ui::controls::Controls {
        prose: prose(),
        theme: theme(),
        small: small_action(),
    }
}

pub(crate) fn destructive<A>(key: peel::Key, label: &str, action: A) -> peel::View<A> {
    peel::button(key, label, action)
        .background(Rgb::from_hex(0xbf2a23))
        .corner_radius(6)
        .control_style(peel::ControlStyle {
            text: TextStyle {
                foreground: Some(Rgb::from_hex(0xfef2f2)),
                ..small_action()
            },
            ..Default::default()
        })
}

pub(crate) fn tinted_icon(path: &'static str, ink: peel::Rgb) -> &'static [u8] {
    use std::cell::RefCell;
    thread_local! {
        static ICONS: RefCell<Vec<(&'static str, peel::Rgb, &'static [u8])>> = const { RefCell::new(Vec::new()) };
    }
    ICONS.with_borrow_mut(|cache| {
        if let Some(&(_, _, bytes)) = cache.iter().find(|(p, c, _)| *p == path && *c == ink) {
            return bytes;
        }
        let peel::Rgb(r, g, b) = ink;
        let svg = String::from_utf8_lossy(icon(path, "").bytes)
            .replace("currentColor", &format!("#{r:02X}{g:02X}{b:02X}"));
        let bytes: &'static [u8] = Box::leak(svg.into_bytes().into_boxed_slice());
        cache.push((path, ink, bytes));
        bytes
    })
}
