// Bruhs design system color palette as GPUI Hsla values.
// Approximates the OKLCH values from https://design.bruhs.dev/llms.txt

use gpui::{hsla, px, rgb, App, FontFeatures, Global, Hsla, Pixels, Rgba, SharedString, Window};
use std::collections::BTreeMap;
use std::sync::Arc;
mod fonts;

pub use crate::tokens::*;
pub use bruhs_models::theme::Role;
pub use fonts::{
    label_text, set_font_families, set_text_layout, show_composer_context, wrap_code, FontFace,
};

/// OpenType tabular numerals, like Tailwind `tabular-nums`: only the feature
/// changes, so the text keeps its Monaspace face (bruhs is all mono).
pub fn tabular_nums() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_string(), 1)]))
}

// =====================================================================
// longan — warm brown-black (canvas, panels, cards)
// =====================================================================

thread_local! {
    // Native windows draw on the UI thread, as with the shared page zoom.
    static PALETTE_MODE: std::cell::Cell<ThemeMode> = const { std::cell::Cell::new(ThemeMode::Dark) };
    static ACTIVE_PALETTE: std::cell::Cell<Palette> = const { std::cell::Cell::new(*ThemeFamily::Bruhs.palette(ThemeMode::Dark)) };
    static GLASS_OPACITY: std::cell::Cell<u8> = const { std::cell::Cell::new(100) };
    static CONTRAST: std::cell::Cell<u8> = const { std::cell::Cell::new(100) };
    static ACTIVE_THEME_RING_INK: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

fn palette_color(dark: u32, light: u32) -> Hsla {
    let color = match PALETTE_MODE.get() {
        ThemeMode::Dark => dark,
        ThemeMode::Light => light,
    };
    toned_color(color)
}

fn toned_color(color: u32) -> Hsla {
    let mut color: Hsla = rgb(color).into();
    let contrast = CONTRAST.get();
    if contrast != 100 {
        let exponent = f32::from(contrast) / 100.;
        color.l = if color.l < 0.5 {
            0.5 * (2. * color.l).powf(exponent)
        } else {
            1. - 0.5 * (2. * (1. - color.l)).powf(exponent)
        };
    }
    color
}

fn surface_ring(alpha: f32) -> Hsla {
    if let Some(ring) = ACTIVE_THEME_RING_INK.get() {
        return Hsla::from(rgb(ring)).opacity(alpha);
    }
    hsla(
        0.,
        0.,
        if PALETTE_MODE.get() == ThemeMode::Dark {
            1.
        } else {
            0.
        },
        alpha,
    )
}

/// `dark` in the dark appearance, `light` in the light one.
fn by_mode<T>(dark: T, light: T) -> T {
    match PALETTE_MODE.get() {
        ThemeMode::Dark => dark,
        ThemeMode::Light => light,
    }
}

/// `a` mixed with `b`: `weight` 0 is all `a`, 1 all `b` (bruhs `MixRef`).
fn mix(a: Hsla, b: Hsla, weight: f32) -> Hsla {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    let lerp = |from: f32, to: f32| from + (to - from) * weight;
    Rgba {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
    .into()
}

/// Apply a device contrast setting without changing its color scheme or zoom.
pub fn set_contrast(percent: u8, cx: &mut App) {
    if CONTRAST.replace(percent.clamp(50, 200)) != percent.clamp(50, 200) {
        apply_bruhs_theme(cx);
        cx.refresh_windows();
    }
}

/// Tint floating surfaces while keeping labels, controls and focus rings opaque.
pub fn glass_surface(surface: Hsla) -> Hsla {
    surface.opacity(f32::from(GLASS_OPACITY.get()) / 100.)
}

pub fn set_glass_opacity(percent: u8, cx: &mut App) {
    let percent = percent.clamp(40, 100);
    if GLASS_OPACITY.replace(percent) != percent {
        cx.refresh_windows();
    }
}

macro_rules! color_tokens {
    ($($(#[$doc:meta])* $name:ident = $color:expr;)*) => {
        $(
            $(#[$doc])*
            pub fn $name() -> Hsla {
                $color
            }
        )*
    };
}

color_tokens! {
    /// longan-950 — Canvas background
    longan_950 = toned_color(ACTIVE_PALETTE.get().surface[0]);
    /// longan-900 — Panel background
    longan_900 = toned_color(ACTIVE_PALETTE.get().surface[1]);
    /// longan-800 — Card background, borders
    longan_800 = toned_color(ACTIVE_PALETTE.get().surface[2]);
    /// longan-700 — Floating elevation, hover surfaces
    longan_700 = toned_color(ACTIVE_PALETTE.get().surface[3]);
    /// longan-600 — Strong hover surface
    longan_600 = toned_color(ACTIVE_PALETTE.get().surface[4]);

    // rambutan — warm gray (foreground text, surfaces)
    /// rambutan-100 — Primary text on dark
    rambutan_100 = toned_color(ACTIVE_PALETTE.get().text[0]);
    /// rambutan-200 — Strong secondary text
    rambutan_200 = toned_color(ACTIVE_PALETTE.get().text[1]);
    /// rambutan-300 — Body text
    rambutan_300 = toned_color(ACTIVE_PALETTE.get().text[2]);
    /// rambutan-400 — Muted text. Darkest informative text that stays above
    /// 4.5:1 on longan-950, longan-900, and longan-800.
    rambutan_400 = toned_color(ACTIVE_PALETTE.get().text[3]);
    /// rambutan-500 — Placeholder and subtle text. Also above 4.5:1 on those surfaces.
    rambutan_500 = toned_color(ACTIVE_PALETTE.get().text[4]);
    /// rambutan-600 — Separators and non-text tracks. Clears 4.5:1 on the
    /// canvas only, so it is not for body text.
    rambutan_600 = toned_color(ACTIVE_PALETTE.get().text[5]);

    // =====================================================================
    // persimmon — orange (primary actions, focus, attention)
    // Reserved for primary buttons + focus rings ONLY
    // =====================================================================
    /// persimmon-100 — Timegrid event text
    persimmon_100 = toned_color(ACTIVE_PALETTE.get().accent[0]);
    /// persimmon-200 — Soft active control text
    persimmon_200 = toned_color(ACTIVE_PALETTE.get().accent[1]);
    /// persimmon-300 — Today's timegrid header
    persimmon_300 = toned_color(ACTIVE_PALETTE.get().accent[2]);
    /// persimmon-400 — Focus ring, soft accents
    persimmon_400 = toned_color(ACTIVE_PALETTE.get().accent[3]);
    /// persimmon-500 — Primary button background
    persimmon_500 = toned_color(ACTIVE_PALETTE.get().accent[4]);
    /// persimmon-600 — Active primary button background
    persimmon_600 = toned_color(ACTIVE_PALETTE.get().accent[5]);

    // pandan — green (success, live indicators)
    /// pandan-100 — Timegrid event text
    pandan_100 = palette_color(0xd4f0cd, 0x143713);
    /// pandan-200 — Today's "Day plan applied." (bruhs `oklch(91.9% .072 138.94)`)
    pandan_200 = palette_color(0xccf1c3, 0x214c20);
    /// pandan-300 — Auth command / subtle success foreground
    pandan_300 = palette_color(0x7fcc6e, 0x245521);
    /// pandan-400 — Success indicator
    pandan_400 = palette_color(PANDAN_400_DARK, 0x286924);
    /// pandan-500 — Strong success
    pandan_500 = palette_color(0x3f9931, 0x287124);

    // lychee — red (errors, destructive actions)
    /// Foreground for saturated destructive controls in either color scheme.
    lychee_50 = toned_color(0xfef2f2);
    /// lychee-100 — Timegrid event text
    lychee_100 = palette_color(0xfde2e1, 0x5c1b1d);
    /// lychee-200 — Soft error badge text
    lychee_200 = palette_color(0xfcc6c4, 0x742426);
    /// lychee-300 — Diff removal / destructive hover foreground
    lychee_300 = palette_color(LYCHEE_300_DARK, 0x8f2930);
    /// lychee-400 — Error indicator
    lychee_400 = palette_color(0xf06b65, 0xa03138);
    /// lychee-500 — Strong error
    lychee_500 = palette_color(0xdf3f37, 0xa92e37);
    /// lychee-600 — Destructive button surface
    lychee_600 = palette_color(0xbf2a23, 0x86272c);
    /// lychee-700 — Outlined danger button ring
    lychee_700 = rgb(0x9a221c).into();

    // durian — yellow (warnings, attention)
    /// durian-100 — Strong warning text on dark
    durian_100 = palette_color(0xfbf0c8, 0x4a2f04);
    /// durian-200 — Muted warning text
    durian_200 = palette_color(DURIAN_200_DARK, 0x5c3c04);
    /// durian-300 — Warning icon/text
    durian_300 = palette_color(DURIAN_300_DARK, 0x705009);
    /// durian-400 — Warning indicator
    durian_400 = palette_color(DURIAN_400_DARK, 0x7f5707);
    /// durian-500 — Warning surface
    durian_500 = palette_color(0xcd8e0d, 0x89600a);

    // blueberry — blue (informational, links)
    /// blueberry-200 — Selected text on a blueberry tint
    blueberry_200 = palette_color(0xbfddff, 0x20385d);
    /// blueberry-300 — Links and booking times (bruhs `oklch(83.6% .098 257.89)`)
    blueberry_300 = palette_color(0xa1cbff, 0x214d7c);
    /// blueberry-400 — Informational
    blueberry_400 = palette_color(0x5b9adf, 0x225b96);
    /// blueberry-500 — Timegrid event surface
    blueberry_500 = palette_color(0x3a7fcb, 0x255b9d);
    /// blueberry-600 — Selection tint (used at low opacity)
    blueberry_600 = palette_color(0x327de2, 0x254e7e);

    // mangosteen / dragonfruit — secondary accents
    /// mangosteen-400 — Purple accent
    mangosteen_400 = palette_color(0xa87fcc, 0x724c92);
    /// mangosteen-500 — Timegrid event surface
    mangosteen_500 = palette_color(0x8a5fb5, 0x753d9d);
    /// dragonfruit-400 — Pink accent
    dragonfruit_400 = palette_color(0xe864a3, 0x993567);
    /// dragonfruit-500 — Timegrid event surface
    dragonfruit_500 = palette_color(0xd04388, 0xab2869);

    // White overlays for inset rings (elevation borders)
    /// white at 5% — Input/select surface
    control_surface = surface_ring(0.05);
    /// white at 5% — Panel ring
    ring_panel = surface_ring(0.05);
    /// white at 10% — Card ring
    ring_card = surface_ring(0.10);
    /// white at 15% — Floating ring
    ring_floating = surface_ring(0.15);
    /// white at 20% — Modal/dialog ring
    ring_modal = surface_ring(0.20);

    // Semantic roles (bruhs `semantic.ts`). The desktop palette names its
    // light steps by role, so `rambutan_100` is the light ink in light and
    // `persimmon_200`/`lychee_200` are the dark soft texts there.
    /// `surface-floating` — Menus, popovers, tooltips and notices: one step
    /// above a card (dark: longan-800 with 10% longan-700; light: the
    /// lightest raised tone, rambutan-50).
    surface_floating = by_mode(mix(longan_800(), longan_700(), 0.10), longan_900());
    /// `fill` — Fields, tracks and inline code (rambutan-100 at 5% dark,
    /// longan-950 at 4% light).
    fill = rambutan_100().opacity(by_mode(0.05, 0.04));
    /// `fill-hover` — Hovered and highlighted rows, quiet button hover: an
    /// overlay that shows on any surface (10% ink).
    fill_hover = rambutan_100().opacity(0.10);
    /// `hairline` — Separators inside a surface (10% ink).
    hairline = rambutan_100().opacity(0.10);
    /// `selection` — The chosen row or item: persimmon-500 at 24% dark, 18%
    /// light. Selection follows the theme accent, not blueberry.
    selection = persimmon_500().opacity(by_mode(0.24, 0.18));
    /// `accent-soft` — Soft accent fill (persimmon-500 at 16% dark, 14% light).
    accent_soft = persimmon_500().opacity(by_mode(0.16, 0.14));
    /// `accent-soft-hover` — Hovered soft accent fill (persimmon-500 at 25%
    /// dark, 22% light).
    accent_soft_hover = persimmon_500().opacity(by_mode(0.25, 0.22));
    /// `accent-fill-active` — A pressed primary button: persimmon-500 and
    /// persimmon-600 mixed half and half.
    accent_fill_active = mix(persimmon_500(), persimmon_600(), 0.5);
    /// `accent-soft-text` — Text on `accent_soft` (persimmon-200 dark,
    /// persimmon-800 light).
    accent_soft_text = persimmon_200();
    /// `danger-soft` — Soft destructive fill (lychee-500 at 16% dark, 12% light).
    danger_soft = lychee_500().opacity(by_mode(0.16, 0.12));
    /// `danger-soft-hover` — Hovered soft destructive fill (lychee-500 at
    /// 25% dark, 20% light).
    danger_soft_hover = lychee_500().opacity(by_mode(0.25, 0.20));
    /// `danger-soft-text` — Text on `danger_soft` (lychee-200 dark,
    /// lychee-800 light).
    danger_soft_text = lychee_200();
    /// `status-normal` — Success marks and text (pandan-400 dark, pandan-700 light).
    status_normal = pandan_400();
    /// `status-warning` — Warning marks and text (durian-400 dark, durian-800 light).
    status_warning = durian_400();
    /// `status-critical` — Error marks and destructive text at rest
    /// (lychee-400 dark, lychee-700 light).
    status_critical = lychee_400();
}

// =====================================================================
// The app theme
// =====================================================================

/// Literal RGBA values for the selected appearance of a custom theme, keyed
/// by role ID (`bruhs_models::theme::Role::id`) and by stylesheet surface.
pub type ColorRoles = Arc<BTreeMap<String, [u8; 4]>>;

/// The few theme values the window and app read globally: the surface,
/// its text and the font. Everything else is a token above.
#[derive(Clone, Debug)]
pub struct Theme {
    color_roles: Option<ColorRoles>,
    pub mode: ThemeMode,
    pub font_family: SharedString,
    /// The rem size, which page zoom scales.
    pub font_size: Pixels,
    pub background: Hsla,
    pub foreground: Hsla,
    pub popover_foreground: Hsla,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            color_roles: None,
            mode: ThemeMode::Dark,
            font_family: FontFace::Interface.into(),
            font_size: px(16.0),
            background: longan_950(),
            foreground: rambutan_200(),
            popover_foreground: rambutan_100(),
        }
    }
}

impl Global for Theme {}

impl Theme {
    /// Use `mode`, creating the theme if there is none yet.
    pub fn change(mode: ThemeMode, window: Option<&mut Window>, cx: &mut App) {
        Self::use_family(ThemeFamily::Bruhs, mode, window, cx);
    }

    /// Apply the palette for the current light or dark appearance to every window.
    pub fn use_family(
        family: ThemeFamily,
        mode: ThemeMode,
        window: Option<&mut Window>,
        cx: &mut App,
    ) {
        Self::use_palette(*family.palette(mode), mode, window, cx);
    }

    pub fn use_palette(
        palette: Palette,
        mode: ThemeMode,
        window: Option<&mut Window>,
        cx: &mut App,
    ) {
        Self::use_color_roles(palette, None, mode, window, cx);
    }

    pub fn use_color_roles(
        palette: Palette,
        roles: Option<ColorRoles>,
        mode: ThemeMode,
        window: Option<&mut Window>,
        cx: &mut App,
    ) {
        PALETTE_MODE.set(mode);
        ACTIVE_PALETTE.set(palette);
        ACTIVE_THEME_RING_INK.set(roles.as_ref().and_then(|roles| {
            let &[r, g, b, _] = roles.get(Role::Ring.id())?;
            Some(u32::from_be_bytes([0, r, g, b]))
        }));
        let theme = cx.default_global::<Theme>();
        theme.mode = mode;
        theme.color_roles = roles;
        apply_bruhs_theme(cx);
        cx.refresh_windows();
        if let Some(window) = window {
            window.refresh();
        }
    }

    /// The active custom theme's color for `role`, if it sets one.
    pub fn role(&self, role: Role) -> Option<Hsla> {
        self.color_role(role.id())
    }

    /// A color the active custom theme carries under `key`: a role ID, or
    /// a color its stylesheet gives one of the app's surfaces.
    pub fn color_role(&self, role: &str) -> Option<Hsla> {
        let &[r, g, b, a] = self.color_roles.as_ref()?.get(role)?;
        let rgb = u32::from_be_bytes([0, r, g, b]);
        Some(toned_color(rgb).opacity(f32::from(a) / 255.))
    }

    pub fn is_dark(&self) -> bool {
        self.mode == ThemeMode::Dark
    }

    pub fn global(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Theme {
        cx.default_global::<Theme>()
    }
}

/// `cx.theme()`.
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        static FALLBACK: std::sync::OnceLock<Theme> = std::sync::OnceLock::new();
        self.try_global::<Theme>()
            .unwrap_or_else(|| FALLBACK.get_or_init(Theme::default))
    }
}

/// Install the bruhs theme: the window surface and text, and the scrollbar
/// look (always shown, in warm tones, like the web's).
pub fn apply_bruhs_theme(cx: &mut App) {
    let zoom = crate::zoom::zoom();
    let mode = cx
        .try_global::<Theme>()
        .map_or(ThemeMode::Dark, |theme| theme.mode);
    let color_roles = cx
        .try_global::<Theme>()
        .and_then(|theme| theme.color_roles.clone());
    cx.set_global(Theme {
        color_roles,
        mode,
        font_size: px(16.0) * zoom,
        ..Theme::default()
    });
    crate::scroll::set_scrollbar_style(
        crate::scroll::ScrollbarStyle {
            mode: crate::scroll::ScrollbarMode::Always,
            thumb: rambutan_500(),
            thumb_active: rambutan_400(),
        },
        cx,
    );
}

#[cfg(test)]
mod tests;
