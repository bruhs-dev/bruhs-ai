use super::{Item, RowCommand, Rows};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Danger {
    pub(crate) ink: crate::Rgb,
    pub(crate) keys: Arc<[crate::Key]>,
}

/// A separately truncated value on the detail line, before the status badge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailEnd {
    pub text: Arc<str>,
    pub icon: Option<&'static super::SvgIcon>,
    pub max_percent: u8,
}

/// See [`Item::footer_tag`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FooterTag {
    pub text: Arc<str>,
    pub ink: Option<crate::Rgb>,
    /// The widest the tag may grow, in points.
    pub max: u16,
    /// Text after the tag, measured independently of the tag's width cap.
    pub suffix: Option<Arc<str>>,
}

impl Item {
    /// Share a command list across rows with the same available operations.
    pub fn context_menu(mut self, commands: impl Into<Arc<[RowCommand]>>) -> Self {
        let commands = commands.into();
        self.commands = (!commands.is_empty()).then_some(commands);
        self
    }

    /// Show these menu commands dimmed. Hosts draw them as unavailable
    /// native menu items, and input that names one is ignored.
    pub fn disable_commands(mut self, keys: impl Into<Arc<[crate::Key]>>) -> Self {
        let keys = keys.into();
        self.disabled_commands = (!keys.is_empty()).then_some(keys);
        self
    }

    /// Whether a menu command of this row can be chosen. Separators cannot.
    pub fn command_enabled(&self, key: crate::Key) -> bool {
        !key.is_empty()
            && !self
                .disabled_commands
                .as_ref()
                .is_some_and(|keys| keys.contains(&key))
    }

    /// Make the labels with each command's key one accessible AppKit button
    /// inside a template cell. Activation uses the list's context handler
    /// without adding entries to the row menu. Other hosts keep row activation.
    pub fn cell_commands(mut self, commands: impl Into<Arc<[RowCommand]>>) -> Self {
        let commands = commands.into();
        self.cell_commands = (!commands.is_empty()).then_some(commands);
        self
    }

    pub(crate) fn allows_command(&self, key: crate::Key) -> bool {
        self.command_enabled(key)
            && [self.commands.as_deref(), self.cell_commands.as_deref()]
                .into_iter()
                .flatten()
                .flatten()
                .any(|cmd| cmd.key == key)
    }

    /// Make a passive section heading. List navigation skips it, and
    /// activation cannot open it. UIKit exposes it as a heading.
    pub fn heading(mut self) -> Self {
        self.heading = true;
        self.disclosure = None;
        self
    }

    /// Whether this item is a disclosure or a passive heading.
    pub fn is_header(&self) -> bool {
        self.heading || self.is_disclosure()
    }

    /// Right-align a value and optional glyph on the detail line. Cap its
    /// text at a percentage of the line. Text-only lists retain the full
    /// value and icon description. Empty text clears the value.
    pub fn detail_end(
        mut self,
        text: impl Into<Arc<str>>,
        icon: Option<&'static super::SvgIcon>,
        max_percent: u8,
    ) -> Self {
        let text = text.into();
        self.detail_end = (!text.is_empty()).then_some(DetailEnd {
            text,
            icon,
            max_percent: max_percent.clamp(1, 100),
        });
        self
    }

    /// Add a short tag to the footer line between its leading text and the
    /// footer, such as the role a thread works in, in `ink` when set. AppKit
    /// caps it at `max` points and truncates the leading text first. Other
    /// hosts read it after the leading text. It shows only with a footer.
    pub fn footer_tag(self, text: impl Into<Arc<str>>, ink: Option<crate::Rgb>, max: u16) -> Self {
        self.footer_tag_with_suffix(text, ink, max, None)
    }

    /// Keep a short identifier visible after a truncated tag. The suffix
    /// uses the footer's normal ink and takes precedence over the tag and
    /// leading text when space is tight. An empty tag leaves just the suffix.
    pub fn footer_tag_with_suffix(
        mut self,
        text: impl Into<Arc<str>>,
        ink: Option<crate::Rgb>,
        max: u16,
        suffix: Option<Arc<str>>,
    ) -> Self {
        let text = text.into();
        let suffix = suffix.filter(|s| !s.is_empty());
        self.footer_tag = (!text.is_empty() || suffix.is_some()).then(|| {
            Arc::new(FooterTag {
                text,
                ink,
                max,
                suffix,
            })
        });
        self
    }

    pub fn secondary_text(&self) -> Option<std::borrow::Cow<'_, str>> {
        let Some(footer) = self.footer.as_deref() else {
            return self.detail_text();
        };
        let alt = self.footer_icon.map_or("", |icon| icon.alt);
        let detail = self.detail_text();
        let lead = self.footer_lead.as_deref().unwrap_or("");
        let (tag, suffix) = self.footer_tag.as_deref().map_or(("", ""), |tag| {
            (tag.text.as_ref(), tag.suffix.as_deref().unwrap_or(""))
        });
        Some(
            [
                detail.as_deref().unwrap_or(""),
                lead,
                tag,
                suffix,
                alt,
                footer,
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
            .into(),
        )
    }

    /// Show a small status dot in `color` where the trailing note sits, such
    /// as a thread that is working or waiting for an answer. The trailing
    /// note stays the dot's accessible name, and hosts without a drawn dot
    /// show that note instead.
    pub fn status(mut self, color: crate::Rgb, name: impl Into<Arc<str>>) -> Self {
        self.status = Some(color);
        self.trailing(name)
    }

    /// Let the status dot breathe, as for work under way: two seconds from
    /// full ink to 45% and back. AppKit holds it still when the system asks
    /// to reduce motion. Hosts without a drawn dot show the note.
    pub fn pulsing(mut self, pulse: bool) -> Self {
        self.status_pulse = pulse;
        self
    }
}

impl Rows {
    pub(crate) fn shares_rows_with(&self, previous: &Self) -> bool {
        self.items()
            .iter()
            .any(|item| previous.position(item.id).is_some())
    }

    pub fn with_row_tab_stops(mut self) -> Self {
        Arc::make_mut(&mut self.data).tab_stops = true;
        self
    }

    pub fn next_tab_stop(&self, index: Option<usize>, back: bool) -> Option<u64> {
        if !self.data.tab_stops {
            return self
                .has_disclosures()
                .then(|| self.next_header(index, back))
                .flatten();
        }
        let items = self.items();
        let row = if back {
            items
                .get(..index.unwrap_or(items.len()))?
                .iter()
                .rfind(|item| !item.heading)
        } else {
            items
                .get(index.map_or(0, |i| i.saturating_add(1))..)?
                .iter()
                .find(|item| !item.heading)
        };
        row.map(|item| item.id)
    }

    /// Tint an unselected AppKit row under the pointer without revealing
    /// extra controls. Takes precedence over [`super::RowActions::row_fill`].
    pub fn with_hover_fill(mut self, fill: crate::Rgb) -> Self {
        self.hover_fill = Some(fill);
        self
    }

    /// Place the first `count` buttons from [`Rows::with_buttons`] before the
    /// row content. AppKit keeps disabled leading commands in their slots.
    /// Missing commands are skipped. Other hosts keep the context menu.
    pub fn with_leading_buttons(mut self, count: usize) -> Self {
        self.leading_buttons = count.min(self.buttons().len());
        self
    }

    /// Draw the menu rows for `keys` in `ink`, as a destructive command
    /// such as Delete. Hosts without colored menu items keep the label.
    pub fn with_danger(mut self, ink: crate::Rgb, keys: impl Into<Arc<[crate::Key]>>) -> Self {
        let keys = keys.into();
        Arc::make_mut(&mut self.data).danger = (!keys.is_empty()).then_some(Danger { ink, keys });
        self
    }

    /// Whether any row is a section header made by [`Item::disclosure`].
    pub fn has_disclosures(&self) -> bool {
        self.data.disclosures
    }

    /// The section header at `index`, if that row is one: its open state.
    pub fn disclosure_at(&self, index: usize) -> Option<bool> {
        self.items().get(index)?.disclosure
    }

    pub(crate) fn has_headers(&self) -> bool {
        self.data.headers
    }

    pub(crate) fn selectable(&self, id: u64) -> bool {
        self.position(id).is_some_and(|i| !self.items()[i].heading)
    }

    pub(crate) fn first_selectable(&self) -> Option<u64> {
        self.items()
            .iter()
            .find(|item| !item.heading)
            .map(|item| item.id)
    }

    /// The next row up or down from `index` that is not a section header.
    /// With none that way, the row at `index` stays.
    pub fn step_past_headers(&self, index: usize, up: bool) -> u64 {
        let items = self.items();
        let row = |item: &&Item| !item.is_header();
        let next = if up {
            items[..index].iter().rfind(row)
        } else {
            items
                .get(index + 1..)
                .and_then(|rest| rest.iter().find(row))
        };
        next.unwrap_or(&items[index]).id
    }

    /// The first row, or the last when `last` is set, that is not a section
    /// header. Home and End go there in lists with headers.
    pub fn edge_row(&self, last: bool) -> Option<u64> {
        let row = |item: &&Item| !item.is_header();
        let items = self.items();
        if last {
            items.iter().rfind(row)
        } else {
            items.iter().find(row)
        }
        .map(|item| item.id)
    }

    /// The next section header after `index`, or before it when `back` is
    /// set. Tab reaches headers this way while arrow keys skip them.
    pub fn next_header(&self, index: Option<usize>, back: bool) -> Option<u64> {
        let items = self.items();
        let found = match (index, back) {
            (Some(index), true) => items[..index].iter().rfind(|item| item.is_disclosure()),
            (Some(index), false) => items
                .get(index + 1..)?
                .iter()
                .find(|item| item.is_disclosure()),
            (None, true) => items.iter().rfind(|item| item.is_disclosure()),
            (None, false) => items.iter().find(|item| item.is_disclosure()),
        };
        found.map(|item| item.id)
    }

    /// The ink for a destructive menu command, if `key` is one.
    pub fn danger_ink(&self, key: crate::Key) -> Option<crate::Rgb> {
        self.data
            .danger
            .as_ref()
            .filter(|danger| danger.keys.contains(&key))
            .map(|danger| danger.ink)
    }
}

/// A disk or outline in a square list icon. Distances are in 1/64 points
/// from the top left. A zero stroke fills the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkDot {
    pub x: u16,
    pub y: u16,
    pub radius: u16,
    pub stroke: u16,
    pub color: crate::Rgb,
}

/// Decorative artwork shared across a list, its headers and row previews.
/// The adjacent label supplies the accessible name.
#[derive(Clone, PartialEq, Eq)]
pub struct RowMark {
    pub text: String,
    pub style: crate::TextStyle,
    pub radius: u16,
    png: Option<Arc<[u8]>>,
    dots: Option<(u16, Arc<[MarkDot]>)>,
}

impl std::fmt::Debug for RowMark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowMark")
            .field("text", &self.text)
            .field("thumbnail", &self.png.is_some())
            .finish_non_exhaustive()
    }
}

impl RowMark {
    /// Render a short label using the style background as the rounded tile.
    pub fn new(text: String, style: crate::TextStyle, radius: u16) -> Self {
        Self {
            text,
            style,
            radius,
            png: None,
            dots: None,
        }
    }

    /// Draw scale-independent artwork on AppKit. Other hosts retain the label.
    pub fn with_dots(mut self, points: u16, dots: Arc<[MarkDot]>) -> Self {
        if points > 0 && !dots.is_empty() {
            self.dots = Some((points, dots));
            self.png = None;
        }
        self
    }

    pub fn dots(&self) -> Option<(u16, &Arc<[MarkDot]>)> {
        self.dots.as_ref().map(|(size, dots)| (*size, dots))
    }

    /// Test the encoded size and PNG dimensions before caching a thumbnail.
    pub fn accepts_thumbnail(bytes: &[u8]) -> bool {
        bytes.len() <= 128 * 1024
            && matches!(
                crate::text::raster::header(bytes),
                Some(("png", (1..=256, 1..=256)))
            )
    }

    /// Use a small PNG in place of the label when it can be decoded.
    /// Retain the label as a fallback on unsupported or invalid images.
    pub fn with_thumbnail(mut self, bytes: Arc<[u8]>) -> Self {
        if Self::accepts_thumbnail(&bytes) {
            self.png = Some(bytes);
            self.dots = None;
        }
        self
    }

    pub fn thumbnail(&self) -> Option<&[u8]> {
        self.png.as_deref()
    }
}

impl Item {
    /// Replace the leading detail icon with shared artwork on AppKit.
    /// Other hosts keep the detail and badge text.
    pub fn detail_mark(
        mut self,
        mark: Arc<RowMark>,
        badge: Option<&'static super::SvgIcon>,
    ) -> Self {
        self.detail_icon = None;
        self.detail_mark = Some(mark);
        self.badge = badge;
        self
    }
}
