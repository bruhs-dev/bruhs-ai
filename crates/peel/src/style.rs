use crate::Rgb;

#[derive(Default, Clone, Copy)]
pub enum Font {
    #[default]
    System,
    Bold,
    Monospace,
    /// A single OpenType or TrueType face owned by the application.
    Embedded(&'static [u8]),
    #[cfg(all(target_os = "macos", feature = "native"))]
    Installed(FontFamily, bool, bool),
}

impl PartialEq for Font {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            #[cfg(all(target_os = "macos", feature = "native"))]
            (Self::Installed(a, b, i), Self::Installed(x, y, z)) => (a, b, i) == (x, y, z),
            (Self::Embedded(a), Self::Embedded(b)) => std::ptr::eq(*a, *b),
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}
impl Eq for Font {}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::System => f.write_str("System"),
            Self::Bold => f.write_str("Bold"),
            Self::Monospace => f.write_str("Monospace"),
            Self::Embedded(bytes) => write!(f, "Embedded({} bytes)", bytes.len()),
            #[cfg(all(target_os = "macos", feature = "native"))]
            Self::Installed(family, bold, italic) => f
                .debug_tuple("Installed")
                .field(family)
                .field(bold)
                .field(italic)
                .finish(),
        }
    }
}

/// A family in the native font catalog. Resolve saved names before using them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FontFamily(&'static str);

impl FontFamily {
    /// Installed families available at first use. An empty list keeps bundled faces.
    pub fn available() -> &'static [Self] {
        #[cfg(all(target_os = "macos", feature = "native"))]
        {
            static FAMILIES: std::sync::OnceLock<Vec<FontFamily>> = std::sync::OnceLock::new();
            FAMILIES.get_or_init(|| crate::macos::font_names().iter().map(|s| Self(s)).collect())
        }
        #[cfg(not(all(target_os = "macos", feature = "native")))]
        {
            &[]
        }
    }

    pub fn name(self) -> &'static str {
        self.0
    }

    pub fn face(self, bold: bool, italic: bool) -> Font {
        #[cfg(all(target_os = "macos", feature = "native"))]
        {
            Font::Installed(self, bold, italic)
        }
        #[cfg(not(all(target_os = "macos", feature = "native")))]
        {
            let _ = italic;
            if bold {
                Font::Bold
            } else {
                Font::System
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TextStyle {
    pub font: Font,
    pub size: u16,
    pub foreground: Option<Rgb>,
    pub background: Option<Rgb>,
    pub underline: bool,
    pub strikethrough: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            font: Font::System,
            size: 14,
            foreground: None,
            background: None,
            underline: false,
            strikethrough: false,
        }
    }
}

impl TextStyle {
    /// Count visual lines of plain editor text, including an empty final
    /// line. Width excludes insets. Returns at most `limit` lines, or
    /// `None` when native measurement is unavailable or width is invalid.
    /// Available with AppKit and UIKit.
    pub fn wrapped_lines(self, text: &str, width: f64, limit: usize) -> Option<usize> {
        #[cfg(all(target_os = "macos", feature = "native"))]
        {
            self.appkit_lines(text, width, limit)
        }
        #[cfg(all(target_os = "ios", feature = "native"))]
        {
            self.uikit_lines(text, width, limit)
        }
        #[cfg(not(all(any(target_os = "macos", target_os = "ios"), feature = "native")))]
        {
            let _ = (text, width, limit);
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ScrollbarStyle {
    pub thumb: Rgb,
    pub active: Rgb,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub window: Rgb,
    pub surface: Rgb,
    pub body: TextStyle,
    pub secondary: TextStyle,
    pub selection: Rgb,
    /// Palette for checkable lists and row transfers. None keeps host defaults.
    pub checks: Option<crate::CheckStyle>,
    pub heading: TextStyle,
}

impl Rgb {
    pub const fn from_hex(value: u32) -> Self {
        let [_, r, g, b] = value.to_be_bytes();
        Self(r, g, b)
    }
}

/// Embedded PNG and its number of pixels per logical point.
#[derive(Clone, Copy, PartialEq)]
pub struct Raster {
    pub png: &'static [u8],
    pub scale: std::num::NonZeroU8,
}

/// An opt-in Apple document shortcut shown beyond a distance from the end.
#[derive(PartialEq)]
pub struct ScrollToEnd {
    pub name: &'static str,
    pub icon: Raster,
    pub distance: u16,
}

/// A rising series of bars sharing a baseline. Dimensions are in points.
/// The first `filled` bars use the active color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelBars {
    pub count: u8,
    pub filled: u8,
    pub active: Rgb,
    pub inactive: Rgb,
    pub width: u8,
    pub gap: u8,
    pub first_height: u8,
    pub rise: u8,
    pub radius: u8,
}

impl LevelBars {
    pub fn natural_width(self) -> u32 {
        u32::from(self.count) * u32::from(self.width)
            + u32::from(self.count.saturating_sub(1)) * u32::from(self.gap)
    }
}

/// A search result block, including space reserved below its text.
#[cfg(target_os = "macos")]
#[derive(Clone, PartialEq)]
pub struct SearchOutline {
    /// UTF-16 offsets in the displayed document.
    pub range: std::ops::Range<usize>,
    pub ink: Rgb,
    /// Bottom padding in points.
    pub after: u16,
}

/// Native presentation hints for UIKit. Desktop hosts support centered labels.
/// AppKit also supports editor padding, corner radius and border.
#[derive(Clone, Default, PartialEq)]
pub struct ControlStyle {
    pub text: TextStyle,
    pub centered: bool,
    /// Allow desktop labels to wrap within the height reserved by the view.
    /// AppKit ends the last visible line with an ellipsis when text is cut short.
    pub wrap_label: bool,
    /// AppKit shows an ellipsis when a single-line label is too wide.
    pub truncate_tail: bool,
    /// Let a UIKit document shrink to its wrapped content within its allotted height.
    pub fit_document: bool,
    /// Desktop documents normally soft-wrap at the viewport edge. Opt into
    /// horizontal scrolling for wide source lines without replacing the text.
    pub horizontal_scroll: bool,
    /// Reveal a desktop document match without focusing the document.
    /// Offsets count Unicode scalars in the displayed text.
    pub search_match: Option<std::ops::Range<usize>>,
    /// Outline this UTF-16 block in AppKit while revealing a search match.
    /// Keeps the user's text selection intact.
    #[cfg(target_os = "macos")]
    pub search_outline: Option<SearchOutline>,
    /// Frame the matching text line in AppKit and select the matching characters.
    #[cfg(target_os = "macos")]
    pub search_line: Option<Rgb>,
    #[cfg(target_os = "macos")]
    pub search_passage: Option<SearchOutline>,
    /// Line height on UIKit labels, AppKit plain and table labels, and AppKit button
    /// titles without a subtitle, whose glyphs sit centered in each line, and minimum numbered row height on AppKit.
    /// AppKit editors apply this height to every line, including soft wraps.
    pub line_height: Option<f64>,
    /// Maximum visible lines of a UIKit or AppKit table label. Defaults to one.
    pub cell_lines: Option<u8>,
    pub scroll_to_end: Option<&'static ScrollToEnd>,
    /// Horizontal and vertical text padding in points for editors and documents.
    /// On a framed AppKit field, the points between the border and the first letter.
    pub text_padding: Option<(u16, u16)>,
    /// Points an AppKit document's text moves towards the right edge, keeping its width.
    pub text_shift: u16,
    /// AppKit editor space below the final row. Defaults to the vertical text padding.
    pub editor_bottom_padding: Option<u16>,
    pub editor_reveal_below: u16,
    pub fill: Option<Rgb>,
    /// Text shown when an editable control has no value.
    pub placeholder: Option<Rgb>,
    /// Insertion point in an editable control.
    pub caret: Option<Rgb>,
    /// Background of selected text in an editable control. AppKit applies
    /// it only while the window is key and keeps the text's own ink.
    pub selection: Option<Rgb>,
    /// A one-point outline on UIKit and on AppKit editors.
    pub border: Option<Rgb>,
    pub radius: u16,
    pub image: Option<Raster>,
    /// Decorative artwork for an AppKit list cell template or row preview.
    pub row_mark: Option<std::sync::Arc<crate::RowMark>>,
    /// AppKit renders an SVG label or a leading image beside a
    /// button's title. With a foreground the image is a tinted template.
    /// Without one the original colors are retained. Untinted button
    /// artwork scales to the title's point size.
    pub svg: Option<&'static [u8]>,
    /// Keep a button image's and accessory's original colors even when its
    /// caption is tinted.
    pub preserve_svg_color: bool,
    /// Point size of a leading or standalone button image on AppKit.
    pub svg_size: Option<u16>,
    /// Extra points between a leading SVG, or one above, and its button title on AppKit.
    pub svg_spacing: u16,
    /// AppKit places this button's image above the title.
    pub svg_above_title: bool,
    /// Use AppKit focus order for Tab and Shift-Tab in dialog inputs, page editors and buttons.
    pub tab_moves_focus: bool,
    /// On AppKit, Return activates this focused page button without making it the window default.
    #[cfg(target_os = "macos")]
    pub return_activates: bool,
    /// A decorative trailing template, in points. AppKit uses horizontal
    /// text padding on both sides of a leading image and trailing accessory.
    /// UIKit accepts PNG bytes alongside a trailing caption or in place of the
    /// first object replacement character (U+FFFC) in a button title.
    pub accessory: Option<(&'static [u8], u16)>,
    pub trailing: bool,
    /// Hide the visual title when the native control can render its icon.
    pub icon_only: bool,
    /// Center an indicator on a titleless button with an accessibility label.
    /// Bars share the button's hit target, focus, and hover surface.
    pub level_bars: Option<LevelBars>,
    /// Full proposed editor text. AppKit previews the remaining suffix at the end
    /// of an exact prefix, outside the text storage, until Tab accepts it.
    pub editor_completion: Option<String>,
    pub accessibility_label: Option<String>,
    pub leading: bool,
    /// Pin the title to the other end of a button with a trailing icon.
    pub leading_caption: Option<String>,
    /// A second line inside a leading AppKit button's attributed title.
    /// Include this information in the accessible label as well.
    pub button_subtitle: Option<(String, TextStyle)>,
    /// A secondary caption, such as a count, drawn by AppKit and UIKit at the trailing
    /// edge of a button inside its horizontal text padding. It is decorative:
    /// name the button with an accessibility label that includes it.
    pub trailing_caption: Option<(String, TextStyle)>,
    /// Draw this button only while the pointer rests over it or over the
    /// area it spans with these controls, outside scroll areas, or while it
    /// holds keyboard focus. It stays in the Tab order and the
    /// accessibility tree. AppKit and GTK track the pointer; other hosts
    /// always draw it.
    pub reveal_with: Option<&'static [crate::Key]>,
}

impl ControlStyle {
    pub(crate) fn leaves_look_to_app(&self) -> bool {
        Self {
            accessibility_label: None,
            tab_moves_focus: false,
            ..self.clone()
        } == Self::default()
    }

    #[cfg(any(test, all(target_os = "macos", feature = "native")))]
    pub(crate) fn text_or(style: Option<&Self>, theme: Option<TextStyle>) -> Option<TextStyle> {
        let own = style.map(|style| style.text);
        own.filter(|text| *text != TextStyle::default())
            .or(theme)
            .or(own)
    }

    pub(crate) fn keeps_frame(&self, title: &str) -> bool {
        !title.is_empty() && self.leaves_look_to_app()
    }
}

#[cfg(test)]
mod tests;
