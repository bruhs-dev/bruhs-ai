//! The theme roles: one per color Bruhs paints from a theme.
//!
//! Names follow the Bruhs design system's semantic roles (`canvas`,
//! `surface-card`, `text-secondary`, `accent-fill`, …) and the app's own
//! surfaces (sidebar, fields, chat, code, terminal). Every role here is read
//! by the desktop when it paints, either as one step of the native palette
//! ([`Slot`]) or directly by the surface it names.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A position in the native palette: the five tone steps from the canvas up,
/// the six ink levels and the six accent steps, in the order of the Bruhs
/// design tokens (longan, rambutan and persimmon ramps).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Surface(usize),
    Text(usize),
    Accent(usize),
}

/// Where a role sits in the theme editor and in this documentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// Elevation: tone steps from the canvas, and the ring that outlines them.
    Surfaces,
    /// Ink levels, from primary text to faint marks.
    Text,
    /// The brand color: its fill, its ink and its text.
    Accent,
    Sidebar,
    Fields,
    Chat,
    Code,
    Terminal,
}

impl Group {
    pub const ALL: [Self; 8] = [
        Self::Surfaces,
        Self::Text,
        Self::Accent,
        Self::Sidebar,
        Self::Fields,
        Self::Chat,
        Self::Code,
        Self::Terminal,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Surfaces => "Surfaces",
            Self::Text => "Text",
            Self::Accent => "Accent",
            Self::Sidebar => "Sidebar",
            Self::Fields => "Fields",
            Self::Chat => "Chat",
            Self::Code => "Code",
            Self::Terminal => "Terminal",
        }
    }

    /// The roles of this group, in editor order.
    pub fn roles(self) -> impl Iterator<Item = Role> {
        Role::ALL
            .into_iter()
            .filter(move |role| role.group() == self)
    }
}

macro_rules! roles {
    ($($(#[$doc:meta])* $name:ident = $id:literal, $group:ident, $label:literal, $slot:expr;)*) => {
        /// A color a Bruhs theme can set. See the module documentation.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Role {
            $($(#[$doc])* $name,)*
        }

        impl Role {
            /// Every role, in schema order.
            pub const ALL: [Self; [$($id),*].len()] = [$(Self::$name),*];

            /// The role's ID in theme files and the suffix of its CSS
            /// custom property.
            #[must_use]
            pub const fn id(self) -> &'static str {
                match self {
                    $(Self::$name => $id,)*
                }
            }

            #[must_use]
            pub const fn group(self) -> Group {
                match self {
                    $(Self::$name => Group::$group,)*
                }
            }

            /// The editor's label, read under the group's heading.
            #[must_use]
            pub const fn label(self) -> &'static str {
                match self {
                    $(Self::$name => $label,)*
                }
            }

            /// The native palette step this role sets, if it is one.
            #[must_use]
            pub const fn slot(self) -> Option<Slot> {
                match self {
                    $(Self::$name => $slot,)*
                }
            }
        }
    };
}

roles! {
    /// The window behind everything: the chat, the settings dialog and the
    /// first tone step. Design system `canvas` (longan-950).
    Canvas = "canvas", Surfaces, "Canvas", Some(Slot::Surface(0));
    /// Panels beside the content. Design system `surface` (longan-900).
    Surface = "surface", Surfaces, "Panel", Some(Slot::Surface(1));
    /// Cards and dialogs. Design system `surfaceCard` (longan-800).
    SurfaceCard = "surface-card", Surfaces, "Card", Some(Slot::Surface(2));
    /// One tone step above a card: the raised part of a control and hovered
    /// surfaces (longan-700).
    SurfaceRaised = "surface-raised", Surfaces, "Raised", Some(Slot::Surface(3));
    /// The strongest tone step: emphasized outlines and strong hovers
    /// (longan-600).
    SurfaceStrong = "surface-strong", Surfaces, "Strong", Some(Slot::Surface(4));
    /// Floating panels such as the theme editor and its color picker. Design
    /// system `surfaceFloating`.
    SurfaceFloating = "surface-floating", Surfaces, "Floating", None;
    /// The ink inset rings are mixed from. Design system `ring`.
    Ring = "ring", Surfaces, "Ring", None;
    /// Headings, labels and primary text. Design system `text` (rambutan-100).
    Text = "text", Text, "Primary", Some(Slot::Text(0));
    /// The window's default text (rambutan-200).
    TextBody = "text-body", Text, "Body", Some(Slot::Text(1));
    /// Long-form and list text (rambutan-300).
    TextSoft = "text-soft", Text, "Soft", Some(Slot::Text(2));
    /// Descriptions and secondary labels. Design system `textSecondary`
    /// (rambutan-400).
    TextSecondary = "text-secondary", Text, "Secondary", Some(Slot::Text(3));
    /// Placeholders and subtle text. Design system `textTertiary`
    /// (rambutan-500).
    TextTertiary = "text-tertiary", Text, "Tertiary", Some(Slot::Text(4));
    /// Separators, tracks and other marks that are not read (rambutan-600).
    TextFaint = "text-faint", Text, "Faint", Some(Slot::Text(5));
    /// Brand text with the most contrast, such as event titles on a tint
    /// (persimmon-100).
    AccentTextStrong = "accent-text-strong", Accent, "Strong text", Some(Slot::Accent(0));
    /// Text on a soft accent fill. Design system `accentSoftText`
    /// (persimmon-200).
    AccentSoftText = "accent-soft-text", Accent, "Text on tint", Some(Slot::Accent(1));
    /// Brand text on plain surfaces, such as today's date (persimmon-300).
    AccentText = "accent-text", Accent, "Text", Some(Slot::Accent(2));
    /// Lines, marks, links and focus rings. Design system `accent`
    /// (persimmon-400).
    Accent = "accent", Accent, "Marks and focus", Some(Slot::Accent(3));
    /// Filled primary controls. Design system `accentFill` (persimmon-500).
    AccentFill = "accent-fill", Accent, "Fill", Some(Slot::Accent(4));
    /// A pressed primary control. Design system `accentFillActive`
    /// (toward persimmon-600).
    AccentFillActive = "accent-fill-active", Accent, "Pressed fill", Some(Slot::Accent(5));
    /// The sidebar and the settings navigation.
    Sidebar = "sidebar", Sidebar, "Background", None;
    /// Section labels in the sidebar.
    SidebarLabel = "sidebar-label", Sidebar, "Section labels", None;
    /// The chosen sidebar row. Design system `selection`.
    SidebarSelection = "sidebar-selection", Sidebar, "Selected row", None;
    /// Text field fill. Design system `fill`.
    Field = "field", Fields, "Fill", None;
    /// Placeholder text in fields.
    FieldPlaceholder = "field-placeholder", Fields, "Placeholder", None;
    /// The bubble around your own chat messages.
    ChatBubble = "chat-bubble", Chat, "Your messages", None;
    /// Code fields, such as the theme's own CSS.
    Code = "code", Code, "Background", None;
    /// Text in code fields.
    CodeText = "code-text", Code, "Text", None;
    /// The terminal's background.
    Terminal = "terminal", Terminal, "Background", None;
    /// The terminal's default text.
    TerminalText = "terminal-text", Terminal, "Text", None;
    TerminalCursor = "terminal-cursor", Terminal, "Cursor", None;
    TerminalSelection = "terminal-selection", Terminal, "Selection", None;
    /// The terminal's scroll thumb. Design system `scrollbar`.
    TerminalScrollbar = "terminal-scrollbar", Terminal, "Scroll bar", None;
    /// The thumb while hovered or dragged. Design system `scrollbarHover`.
    TerminalScrollbarHover = "terminal-scrollbar-hover", Terminal, "Scroll bar hover", None;
}

/// The prefix of every role's CSS custom property.
pub const CSS_PREFIX: &str = "--bruhs-";

impl Role {
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.id() == id)
    }

    /// The CSS custom property a theme stylesheet reads this role from:
    /// `--bruhs-` and the role's ID.
    #[must_use]
    pub fn css_variable(self) -> String {
        format!("{CSS_PREFIX}{}", self.id())
    }

    /// The Bruhs design system's own custom property for this role
    /// (`--role-*` in its `roles.css`), when the design system names one.
    /// Stylesheets opt in with `--bruhs-palette: roles`.
    #[must_use]
    pub const fn design_variable(self) -> Option<&'static str> {
        Some(match self {
            Self::Canvas => "--role-canvas",
            Self::Surface => "--role-surface",
            Self::SurfaceCard => "--role-surface-card",
            Self::SurfaceFloating => "--role-surface-floating",
            Self::Ring => "--role-ring",
            Self::Text => "--role-text",
            Self::TextSecondary => "--role-text-secondary",
            Self::TextTertiary => "--role-text-tertiary",
            Self::Accent => "--role-accent",
            Self::AccentFill => "--role-accent-fill",
            Self::AccentFillActive => "--role-accent-fill-active",
            Self::AccentSoftText => "--role-accent-soft-text",
            _ => return None,
        })
    }

    /// Whether the role is read as text, so derivation holds it to the
    /// design system's 4.5:1 text floor.
    #[must_use]
    pub const fn is_text(self) -> bool {
        matches!(
            self,
            Self::Text
                | Self::TextBody
                | Self::TextSoft
                | Self::TextSecondary
                | Self::TextTertiary
                | Self::AccentTextStrong
                | Self::AccentSoftText
                | Self::AccentText
                | Self::SidebarLabel
                | Self::FieldPlaceholder
                | Self::CodeText
                | Self::TerminalText
        )
    }
}

impl Serialize for Role {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.id())
    }
}

impl<'de> Deserialize<'de> for Role {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let id = String::deserialize(deserializer)?;
        Self::from_id(&id)
            .ok_or_else(|| serde::de::Error::custom(format!("Bruhs themes have no “{id}” role.")))
    }
}
