//! The theme file: a format marker, a name, one token set per mode and an
//! optional stylesheet.
//!
//! ```json
//! {
//!   "bruhs-theme": 1,
//!   "name": "Harbor",
//!   "id": "harbor",
//!   "modes": {
//!     "dark": { "canvas": "#141210", "accent-fill": "#df6815" },
//!     "light": { "canvas": "#faf6f1" }
//!   },
//!   "css": ":root { --bruhs-sidebar: #1d1916; }"
//! }
//! ```
//!
//! `id` is optional and comes from the name when left out. A theme has one or
//! both modes; a role a mode leaves out takes the Bruhs family's own color for
//! it. `collection` and `managed` are written by the app for themes installed
//! from a community package, and `earlier-css-variables` by migration from
//! the earlier format, for a stylesheet written for it.

use super::{color, Mode, Ramps, Role, Slot};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The key that marks a Bruhs theme file, and its value: the format version.
pub const FORMAT_KEY: &str = "bruhs-theme";
pub const FORMAT_VERSION: u8 = 1;

/// Longest name and ID, in UTF-16 units.
///
/// A compatibility limit: the earlier format allowed exactly this, and a
/// theme's ID is saved in the library's light and dark selections. A lower
/// limit would reject themes saved by earlier versions and orphan their
/// selections; a higher one would write files earlier versions reject. The
/// picker truncates a long name, so the limit is not what keeps it short.
pub const MAX_NAME: usize = 48;
/// Longest stylesheet, in UTF-16 units.
///
/// A compatibility limit carried from the earlier format, so every saved
/// stylesheet still loads. The desktop stops reading a stylesheet longer
/// than this rather than parsing it on every theme change.
pub const MAX_CSS: usize = 50_000;

/// A mode's colors: CSS color literals by role.
pub type Tokens = BTreeMap<Role, String>;

/// A group of themes installed together from one community package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    /// Up to 128 bytes of ASCII letters, digits, `.`, `:` and `-`, starting
    /// with a letter or digit: the package source and its ID, such as
    /// `open-vsx:publisher.name`. The desktop hashes an ID that does not
    /// fit. Unchanged from the earlier format, so installed collections
    /// keep their IDs and can be updated or removed as one.
    pub id: String,
    /// The package's name in the picker, 1 to [`MAX_NAME`] UTF-16 units.
    pub label: String,
}

/// A Bruhs theme file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    #[serde(rename = "bruhs-theme")]
    pub format: u8,
    pub name: String,
    /// The theme's stable key: what the library's light and dark
    /// selections save. Up to [`MAX_NAME`] lowercase ASCII letters, digits
    /// and hyphens, starting with a letter or digit, so it reads the same
    /// in a selection and as an exported file's name. When a file leaves it
    /// out, it comes from the name ([`identifier`]). Not one of the
    /// [`reserved`] IDs.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub modes: BTreeMap<Mode, Tokens>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub css: String,
    /// For a theme migrated from the earlier format with a stylesheet: per
    /// mode, the earlier custom properties (such as `--app-theme-error`) as
    /// the earlier format defined them, where the current roles would define
    /// them differently. The value is the color the earlier file gave the
    /// name, or [`super::legacy::UNDEFINED`] where the earlier file left it
    /// out, so a stylesheet written for the earlier format reads what it
    /// read before. A property not listed reads its current role.
    #[serde(
        rename = "earlier-css-variables",
        default,
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub earlier_css_variables: BTreeMap<Mode, BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<Collection>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub managed: bool,
}

/// A theme file as read: the theme in this format, and whether it was
/// written in the earlier format and should be saved again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    pub theme: Theme,
    pub migrated: bool,
}

impl Theme {
    #[must_use]
    pub fn new(name: impl Into<String>, modes: BTreeMap<Mode, Tokens>) -> Self {
        Self {
            format: FORMAT_VERSION,
            name: name.into(),
            id: String::new(),
            modes,
            css: String::new(),
            earlier_css_variables: BTreeMap::new(),
            collection: None,
            managed: false,
        }
    }

    /// Check the file and fill in what it may leave out: trims the name and
    /// takes the ID from it when there is none.
    ///
    /// # Errors
    ///
    /// Describes the first problem, in a sentence for the theme editor.
    pub fn validate(&mut self) -> Result<(), String> {
        if self.format != FORMAT_VERSION {
            return Err(format!(
                "This theme is format {}. Bruhs reads format {FORMAT_VERSION}.",
                self.format
            ));
        }
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() || self.name.encode_utf16().count() > MAX_NAME {
            return Err(format!(
                "Give the theme a name of 1 to {MAX_NAME} characters."
            ));
        }
        if self.id.is_empty() {
            self.id = identifier(&self.name);
        }
        if !valid_id(&self.id) {
            return Err(format!(
                "A theme ID has up to {MAX_NAME} lowercase letters, digits and hyphens, and starts with a letter or digit."
            ));
        }
        if reserved(&self.id) {
            return Err(format!("“{}” is the ID of a built-in theme.", self.id));
        }
        if self.css.encode_utf16().count() > MAX_CSS {
            return Err("Keep the theme’s CSS under 50,000 characters.".into());
        }
        for (variable, value) in self.earlier_css_variables.values().flatten() {
            if !super::legacy::is_earlier_custom_property(variable)
                || (value != super::legacy::UNDEFINED && crate::css_color::parse(value).is_err())
            {
                return Err(format!(
                    "{variable} is not an earlier Bruhs color property with a CSS color."
                ));
            }
        }
        if let Some(collection) = &self.collection {
            let id = &collection.id;
            let valid_id = !id.is_empty()
                && id.len() <= 128
                && id.as_bytes()[0].is_ascii_alphanumeric()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".:-".contains(&b));
            let label = collection.label.trim();
            if !valid_id || label.is_empty() || label.encode_utf16().count() > MAX_NAME {
                return Err("The theme’s collection needs an ID and a short label.".into());
            }
        }
        if self.modes.is_empty() {
            return Err("Give the theme a light or dark mode.".into());
        }
        for tokens in self.modes.values() {
            if tokens.is_empty() {
                return Err("Set at least one color in each mode.".into());
            }
            for (role, literal) in tokens {
                if crate::css_color::parse(literal).is_err() {
                    return Err(format!("Use a CSS color for {}.", role.id()));
                }
            }
        }
        Ok(())
    }

    /// Read a file in this format or the earlier one, validated.
    ///
    /// # Errors
    ///
    /// When the JSON is neither format or does not validate.
    pub fn read(json: &str, reference: impl Fn(Mode) -> Ramps) -> Result<Loaded, String> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| format!("This theme’s JSON is invalid. {e}"))?;
        Self::read_value(value, reference)
    }

    /// [`Self::read`] for parsed JSON.
    ///
    /// # Errors
    ///
    /// When the JSON is neither format or does not validate.
    pub fn read_value(
        value: serde_json::Value,
        reference: impl Fn(Mode) -> Ramps,
    ) -> Result<Loaded, String> {
        let (mut theme, migrated) = if value.get(FORMAT_KEY).is_some() {
            let theme = serde_json::from_value(value)
                .map_err(|e| format!("This theme’s JSON is invalid. {e}"))?;
            (theme, false)
        } else if super::legacy::recognizes(&value) {
            (super::legacy::migrate(value, reference)?, true)
        } else {
            return Err(format!(
                "This is not a Bruhs theme. Its first key should be “{FORMAT_KEY}”."
            ));
        };
        theme.validate()?;
        Ok(Loaded { theme, migrated })
    }

    /// The file's JSON, pretty-printed with a trailing newline.
    #[must_use]
    pub fn json(&self) -> String {
        let mut json = serde_json::to_string_pretty(self).unwrap_or_default();
        json.push('\n');
        json
    }
}

/// Every token parsed to bytes. Callers validate first; a literal that does
/// not parse is left out.
#[must_use]
pub fn parse_tokens(tokens: &Tokens) -> BTreeMap<Role, [u8; 4]> {
    tokens
        .iter()
        .filter_map(|(role, literal)| {
            Some((*role, crate::css_color::parse(literal).ok()?.to_rgba8()))
        })
        .collect()
}

/// The native palette a mode paints with: each step is its role painted
/// over the canvas, or the reference family's own step when the role is
/// unset.
#[must_use]
pub fn resolve(roles: &BTreeMap<Role, [u8; 4]>, reference: &Ramps) -> Ramps {
    let canvas = roles
        .get(&Role::Canvas)
        .map_or(reference.surface[0], |rgba| {
            color::composite(*rgba, reference.surface[0])
        });
    let mut ramps = *reference;
    for role in Role::ALL {
        let Some(slot) = role.slot() else { continue };
        let target = match slot {
            Slot::Surface(i) => &mut ramps.surface[i],
            Slot::Text(i) => &mut ramps.text[i],
            Slot::Accent(i) => &mut ramps.accent[i],
        };
        if let Some(rgba) = roles.get(&role) {
            *target = color::composite(*rgba, canvas);
        }
    }
    ramps.surface[0] = canvas;
    ramps
}

/// Whether `id` names a built-in theme or appearance.
///
/// The built-in families' saved names (`bruhs`, `grove`, `ocean`, `ember`,
/// `iris`) and the appearance choices (`system`, `light`, `dark`), so a
/// custom theme's ID never reads as a built-in choice. The same set the
/// earlier format refused, so no saved ID becomes invalid.
#[must_use]
pub fn reserved(id: &str) -> bool {
    matches!(
        id,
        "bruhs" | "system" | "light" | "dark" | "grove" | "ocean" | "ember" | "iris"
    )
}

fn valid_id(id: &str) -> bool {
    id.len() <= MAX_NAME
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

/// A theme ID from its name: lowercase words joined by hyphens, or a short
/// hash when the name has no ASCII letters or digits.
///
/// A file without an ID gets this one each time it loads, and selections
/// save it, so the rule must not change: the slug and the hash (32-bit
/// FNV-1a over the lowercased name's UTF-16 units, in base 36 after
/// `theme-`) are the earlier format's, and the same name keeps the same ID.
#[must_use]
pub fn identifier(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let slug: String = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(MAX_NAME)
        .collect();
    if !slug.is_empty() {
        return slug;
    }
    let hash = name.encode_utf16().fold(2_166_136_261_u32, |hash, c| {
        (hash ^ u32::from(c)).wrapping_mul(16_777_619)
    });
    let mut n = hash;
    let mut digits = Vec::new();
    loop {
        if let Some(ch) = char::from_digit(n % 36, 36) {
            digits.push(ch);
        }
        n /= 36;
        if n == 0 {
            break;
        }
    }
    format!("theme-{}", digits.into_iter().rev().collect::<String>())
}
