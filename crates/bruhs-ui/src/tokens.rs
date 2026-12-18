//! Renderer-independent design system values.
#[path = "theme/palettes.rs"]
mod palettes;
pub use palettes::{Palette, ThemeFamily};

/// Dark-mode status colors for the native clients.
pub const PANDAN_400_DARK: u32 = 0x5ab44a;
pub const LYCHEE_300_DARK: u32 = 0xf8a09c;
pub const DURIAN_300_DARK: u32 = 0xf0c450;
pub const DURIAN_400_DARK: u32 = 0xe9aa1e;

/// bruhs label/UI face (web: `Monaspace Argon`).
pub const UI_FONT_FAMILY: &str = "Monaspace Argon";
/// Argon instanced 4% wider (`wdth` 104) for the web's `text-label-sm` /
/// `text-button-sm`, whose `letter-spacing: .025em` gpui cannot express:
/// the advance matches Chrome's tracked 12px text exactly.
pub const UI_SMALL_FONT_FAMILY: &str = "Monaspace Argon Tracked";
/// bruhs body/code face (web: `Monaspace Neon`).
pub const CODE_FONT_FAMILY: &str = "Monaspace Neon";
/// bruhs heading face (web: `text-h2` = `Monaspace Xenon`).
pub const HEADING_FONT_FAMILY: &str = "Monaspace Xenon";

/// Minimum target in platform points for touch controls, independent of text scale.
pub const TOUCH_TARGET_PT: f32 = 44.0;
/// Default control: buttons, inputs in bars and menus, menu and list rows
/// (shadcn `h-8`).
pub const CONTROL_PX: f32 = 32.0;
/// Compact control: icon toggles in bars and headers (shadcn `size-7`).
pub const CONTROL_SM_PX: f32 = 28.0;
/// Actions inside rows and cards.
pub const CONTROL_XS_PX: f32 = 24.0;
/// A control row with the setting name above its current value.
pub const CONTROL_DETAIL_PX: f32 = 40.0;
/// Inside padding for standard text and select fields.
pub const FIELD_PADDING_X_PX: f32 = 10.0;
/// Every icon inside a control (shadcn `size-4`).
pub const ICON_PX: f32 = 16.0;
/// Icons that decorate 13 to 14px text that is not clickable.
pub const ICON_INLINE_PX: f32 = 14.0;
/// Icons that decorate 12px text that is not clickable.
pub const ICON_INLINE_SM_PX: f32 = 12.0;
/// Icons beside 12px text inside a chip or button, such as the composer's
/// model and branch chips (shadcn `xs` Button: `size-3`).
pub const ICON_XS_PX: f32 = 12.0;

pub const APP_SMALL_TEXT_SIZE_PX: f32 = 12.0;
pub const APP_UI_TEXT_SIZE_PX: f32 = 13.0;
pub const APP_BODY_TEXT_SIZE_PX: f32 = 13.0;
pub const APP_INPUT_TEXT_SIZE: u16 = 14;
pub const APP_INPUT_TEXT_SIZE_PX: f32 = APP_INPUT_TEXT_SIZE as f32;
pub const APP_HEADER_HEIGHT_PX: f32 = 44.0;
pub const APP_CONTROL_HEIGHT_PX: f32 = CONTROL_PX;
pub const APP_COMPACT_CONTROL_HEIGHT_PX: f32 = CONTROL_SM_PX;

/// Palette used by the native desktop surfaces and controls.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    Ord,
    PartialOrd,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    #[default]
    Dark,
}

impl From<bruhs_models::theme::Mode> for ThemeMode {
    fn from(mode: bruhs_models::theme::Mode) -> Self {
        match mode {
            bruhs_models::theme::Mode::Light => Self::Light,
            bruhs_models::theme::Mode::Dark => Self::Dark,
        }
    }
}

impl From<ThemeMode> for bruhs_models::theme::Mode {
    fn from(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Light => Self::Light,
            ThemeMode::Dark => Self::Dark,
        }
    }
}

impl From<Palette> for bruhs_models::theme::Ramps {
    fn from(p: Palette) -> Self {
        Self {
            surface: p.surface,
            text: p.text,
            accent: p.accent,
        }
    }
}

impl From<bruhs_models::theme::Ramps> for Palette {
    fn from(r: bruhs_models::theme::Ramps) -> Self {
        Self {
            surface: r.surface,
            text: r.text,
            accent: r.accent,
        }
    }
}

/// Default desktop workspace geometry, in logical points before zoom.
pub const SIDEBAR_WIDTH: u16 = 248;
pub const TRANSCRIPT_MAX_WIDTH: u16 = 736;
pub const CHAT_HERO_SIZE: u16 = 20;
pub const CHAT_HERO_GENERAL: &str = "What should we build?";
pub const CHAT_CHOOSE_PROJECT: &str = "Choose a project";
pub const CHAT_HERO_PROJECT_PREFIX: &str = "What should we build in ";
pub const CHAT_HERO_PROJECT_SUFFIX: &str = "?";
pub const CHAT_COMPOSER_RADIUS: u16 = 16;
pub const CHAT_COMPOSER_INPUT_INSET: u16 = 14;
pub const CHAT_COMPOSER_RING_PERCENT: u8 = 12;
