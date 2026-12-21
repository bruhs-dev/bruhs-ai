use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU16, Ordering},
        Arc,
    },
};

mod heights;
mod marks;
mod search;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod tests;
mod tooltips;
pub use tooltips::RowTooltip;

pub use heights::Heights;
use marks::Danger;
pub use marks::{DetailEnd, FooterTag, RowMark};
pub use search::RowSearch;

/// A template image compiled into the application. Empty alternative text
/// denotes decoration. Backends without SVG support retain meaningful labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SvgIcon {
    pub bytes: &'static [u8],
    pub alt: &'static str,
}

/// Stable commands in a native list context menu. Use distinct keys for
/// opposite operations, even when they occupy the same slot. Labels may be
/// built per row, such as one naming the shortcut a command removes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowCommand {
    pub key: crate::Key,
    pub label: std::borrow::Cow<'static, str>,
}

impl RowCommand {
    /// A hairline between groups of commands. Hosts draw their native menu
    /// separator, and it can never be chosen.
    pub const fn separator() -> Self {
        Self {
            key: "",
            label: std::borrow::Cow::Borrowed(""),
        }
    }

    pub fn is_separator(&self) -> bool {
        self.key.is_empty()
    }
}

/// Persistent identity is independent of position in a filtered list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: u64,
    pub label: Arc<str>,
    /// A separate check target in front of the row title on desktop.
    pub checked: Option<bool>,
    /// The accessible name may include context omitted from the visible title.
    pub check_label: Option<Arc<str>>,
    /// Prefer a trailing switch on hosts with styled check controls.
    pub switch: bool,
    pub check_color: Option<crate::Rgb>,
    pub indent: u16,
    pub leading: Option<Arc<str>>,
    pub detail: Option<Arc<str>>,
    pub detail_end: Option<DetailEnd>,
    pub trailing: Option<Arc<str>>,
    pub tooltip: Option<Arc<str>>,
    pub detail_mark: Option<Arc<RowMark>>,
    pub detail_icon: Option<&'static SvgIcon>,
    pub badge: Option<&'static SvgIcon>,
    /// A short line below the detail, aligned with the trailing note.
    pub footer: Option<Arc<str>>,
    pub footer_icon: Option<&'static SvgIcon>,
    /// Text at the leading edge of the footer line, such as a branch.
    pub footer_lead: Option<Arc<str>>,
    /// A short tag between the footer's leading text and the footer.
    pub footer_tag: Option<Arc<FooterTag>>,
    /// The widest the footer's image and text may grow, in points. Zero
    /// leaves it unbounded.
    pub footer_max: u16,
    /// Draw the title in the theme's heading ink where supported.
    pub emphasized: bool,
    pub commands: Option<Arc<[RowCommand]>>,
    /// Menu commands this row shows dimmed. They stay in place but cannot
    /// be chosen.
    pub disabled_commands: Option<Arc<[crate::Key]>>,
    pub actions: Option<Arc<[RowAction]>>,
    /// Whether this section header is open. See [`Item::disclosure`].
    pub disclosure: Option<bool>,
    /// A non-interactive section label. See [`Item::heading`].
    pub heading: bool,
    /// A status dot drawn in place of the trailing note. See [`Item::status`].
    pub status: Option<crate::Rgb>,
    /// Whether the status dot breathes. See [`Item::pulsing`].
    pub status_pulse: bool,
}

impl Item {
    pub fn new(id: u64, label: impl Into<Arc<str>>) -> Self {
        Self {
            id,
            label: label.into(),
            checked: None,
            check_label: None,
            switch: false,
            check_color: None,
            indent: 0,
            leading: None,
            detail: None,
            detail_end: None,
            trailing: None,
            tooltip: None,
            detail_mark: None,
            detail_icon: None,
            badge: None,
            footer: None,
            footer_icon: None,
            footer_lead: None,
            footer_tag: None,
            footer_max: 0,
            emphasized: false,
            commands: None,
            disabled_commands: None,
            actions: None,
            disclosure: None,
            heading: false,
            status: None,
            status_pulse: false,
        }
    }

    /// Make this row a section header that opens and closes the rows listed
    /// under it, such as "Snoozed (3)". A click, Return or Space reaches the
    /// list's activate handler with the header's id, so the app opens or
    /// closes the section; Shift never extends to it, and keyboard
    /// activation keeps it as the list's keyboard row. It has no checkbox,
    /// menu, row actions or drag. Up and Down skip headers and stop at the
    /// ends, even with [`crate::View::wrap_navigation`]; AppKit's Tab and
    /// Shift-Tab reach them. Hosts draw it with the
    /// list's [`DisclosureStyle`] where they support one and expose it as a
    /// button with its expanded state. Search never matches it.
    pub fn disclosure(mut self, open: bool) -> Self {
        self.heading = false;
        self.disclosure = Some(open);
        self
    }

    /// Whether this row is a section header made by [`Item::disclosure`].
    pub fn is_disclosure(&self) -> bool {
        self.disclosure.is_some()
    }

    /// Add a checkbox. Pair with View::on_check on the containing list.
    pub fn checked(mut self, value: bool) -> Self {
        self.checked = Some(value);
        self
    }

    /// Request a switch with the same state and keyboard behavior as a checkbox.
    pub fn switch(mut self, value: bool) -> Self {
        self.checked = Some(value);
        self.switch = true;
        self
    }

    pub fn check_label(mut self, label: impl Into<Arc<str>>) -> Self {
        self.check_label = Some(label.into());
        self
    }

    pub fn check_color(mut self, color: crate::Rgb) -> Self {
        self.check_color = Some(color);
        self
    }

    pub fn indent(mut self, points: u16) -> Self {
        self.indent = points;
        self
    }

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

    /// Quick commands the row reveals in place of its menu button while
    /// the pointer rests on it, on lists with [`Rows::with_actions`].
    /// Commands missing from the context menu are skipped.
    pub fn actions(mut self, actions: impl Into<Arc<[RowAction]>>) -> Self {
        let actions = actions.into();
        self.actions = (!actions.is_empty()).then_some(actions);
        self
    }

    /// Additional context displayed below the primary label where supported.
    pub fn detail(mut self, text: impl Into<Arc<str>>) -> Self {
        self.detail = Some(text.into());
        self
    }

    /// Decorate the detail line with a leading image and an optional status.
    /// Store references to shared application assets so rows stay compact.
    pub fn detail_icons(mut self, icon: &'static SvgIcon, badge: Option<&'static SvgIcon>) -> Self {
        self.detail_mark = None;
        self.detail_icon = Some(icon);
        self.badge = badge;
        self
    }

    /// Add a third line at the trailing edge, below the detail, such as the
    /// model that answered. AppKit grows the row by one line to fit it and
    /// draws the image before the text. Other hosts read it after the detail.
    pub fn footer(mut self, text: impl Into<Arc<str>>, icon: Option<&'static SvgIcon>) -> Self {
        self.footer = Some(text.into()).filter(|text| !text.is_empty());
        self.footer_icon = self.footer.as_ref().and(icon);
        self
    }

    /// Add text at the leading edge of the footer line, such as the branch
    /// a thread works on. AppKit truncates it before the trailing footer.
    /// Other hosts read it before the footer.
    pub fn footer_lead(mut self, text: impl Into<Arc<str>>) -> Self {
        self.footer_lead = Some(text.into()).filter(|text| !text.is_empty());
        self
    }

    /// Bound the footer's image and text to `points`. AppKit keeps the
    /// image and drops the text when both would grow past it or no longer
    /// fit beside the leading footer text.
    pub fn footer_max(mut self, points: u16) -> Self {
        self.footer_max = points;
        self
    }

    /// Mark the open or unread item. AppKit draws its title in the heading ink.
    pub fn emphasized(mut self, value: bool) -> Self {
        self.emphasized = value;
        self
    }

    pub(crate) fn detail_text(&self) -> Option<std::borrow::Cow<'_, str>> {
        let detail = self.detail.as_deref()?;
        let prefix = self.detail_icon.map_or("", |i| i.alt);
        let suffix = self.badge.map_or("", |i| i.alt);
        let (mark, end) = self.detail_end.as_ref().map_or(("", ""), |part| {
            (part.icon.map_or("", |icon| icon.alt), part.text.as_ref())
        });
        if prefix.is_empty() && suffix.is_empty() && end.is_empty() {
            return Some(detail.into());
        }
        Some(
            [prefix, detail, mark, end, suffix]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
                .into(),
        )
    }

    /// Display a short status before the label without changing the label
    /// used for lookup, keyboard navigation and inline editing.
    pub fn leading(mut self, text: impl Into<Arc<str>>) -> Self {
        self.leading = Some(text.into()).filter(|text| !text.is_empty());
        self
    }

    pub(crate) fn title(&self) -> std::borrow::Cow<'_, str> {
        match &self.leading {
            Some(prefix) => format!("{prefix}  {}", self.label).into(),
            None => self.label.as_ref().into(),
        }
    }

    /// Short supplemental text, such as a timestamp. AppKit reserves space for
    /// it beside the title. Single-column backends include it in the first line.
    pub fn trailing(mut self, text: impl Into<Arc<str>>) -> Self {
        self.trailing = Some(text.into()).filter(|value| !value.is_empty());
        self
    }

    pub fn primary_text(&self) -> std::borrow::Cow<'_, str> {
        let label = self.title_with_note();
        if let Some(open) = self.disclosure {
            return format!("{label}  {}", if open { "▾" } else { "▸" }).into();
        }
        match self.checked {
            Some(checked) => format!("{}  {label}", if checked { "☑" } else { "☐" }).into(),
            None => label,
        }
    }

    pub(crate) fn title_with_note(&self) -> std::borrow::Cow<'_, str> {
        let title = self
            .check_label
            .as_deref()
            .map_or_else(|| self.title(), std::borrow::Cow::Borrowed);
        match &self.trailing {
            Some(_) if self.is_disclosure() && self.check_label.is_some() => title,
            Some(note) => format!("{title}, {note}").into(),
            None => title,
        }
    }

    pub fn display_text(&self, separator: &str) -> std::borrow::Cow<'_, str> {
        self.lines(self.primary_text(), separator)
    }

    #[cfg(all(feature = "native", target_os = "linux"))]
    pub(crate) fn display_without_check(&self, separator: &str) -> std::borrow::Cow<'_, str> {
        self.lines(self.title_with_note(), separator)
    }

    fn lines<'a>(
        &self,
        mut line: std::borrow::Cow<'a, str>,
        separator: &str,
    ) -> std::borrow::Cow<'a, str> {
        if let Some(detail) = self.secondary_text() {
            let text = line.to_mut();
            text.push_str(separator);
            text.push_str(&detail);
        }
        line
    }
}

/// Expose a context menu command as a native row button where supported.
/// The command label supplies the accessible name, including for icon buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowButton {
    pub key: crate::Key,
    pub width: u16,
    pub icon: Option<&'static [u8]>,
}

/// A quick command shown on a hovered row. It names a context menu
/// command, whose label is its accessible name and, with `caption`, its
/// visible title beside the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowAction {
    pub key: crate::Key,
    pub width: u16,
    pub icon: &'static [u8],
    pub caption: bool,
}

/// How rows reveal their actions while the pointer rests on them, or while
/// their menu is open. A row shows its quick actions or else a button that
/// opens its context menu, over its trailing note and badge. AppKit draws
/// them; other hosts keep the context menu and its keyboard shortcut.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RowActions {
    /// The menu button's image. Its alternative text names the button.
    pub menu: &'static SvgIcon,
    /// Side of the menu button and height of quick actions, in points.
    pub size: u16,
    /// Side of the menu button's image. Quick action images match the
    /// caption's point size.
    pub image: u16,
    pub radius: u16,
    /// Distance of the buttons from the row's top and trailing edges.
    pub inset: u16,
    /// Fill behind a hovered row that is not selected.
    pub row_fill: Option<crate::Rgb>,
    /// Fill behind a hovered button and an open menu button.
    pub button_fill: crate::Rgb,
    /// Ink of the menu button's image.
    pub menu_ink: crate::Rgb,
    /// Ink of quick actions.
    pub action_ink: crate::Rgb,
    /// Ink of a hovered button and an open menu button.
    pub hover_ink: crate::Rgb,
    pub caption: crate::TextStyle,
}

impl std::fmt::Debug for RowActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowActions")
            .field("menu", &self.menu)
            .field("size", &self.size)
            .field("inset", &self.inset)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default)]
struct Data {
    danger: Option<Danger>,
    buttons: Box<[RowButton]>,
    items: Vec<Item>,
    positions: HashMap<u64, usize>,
    detailed: bool,
    checkable: bool,
    disclosures: bool,
    headers: bool,
    tooltips: bool,
    tab_stops: bool,
    hover_delay: Option<std::time::Duration>,
}

/// How hosts with styled rows draw section headers made by
/// [`Item::disclosure`]: the label, then a rule that fills the rest of the
/// row, then `icon` (drawn as is while closed and turned upside down while
/// open). The header box is `height` points tall with `top` points above it
/// and `bottom` below, and `ring` outlines it while it has keyboard focus.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DisclosureStyle {
    pub label: crate::TextStyle,
    /// The label's ink while the pointer rests on the header.
    pub hover: crate::Rgb,
    pub rule: crate::Rgb,
    pub ring: crate::Rgb,
    pub icon: &'static [u8],
    pub icon_ink: crate::Rgb,
    pub icon_size: u16,
    pub top: u16,
    pub height: u16,
    pub bottom: u16,
    /// Space between the ring and the label or icon.
    pub inset: u16,
    /// Space on each side of the rule.
    pub gap: u16,
}

impl std::fmt::Debug for DisclosureStyle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DisclosureStyle")
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl DisclosureStyle {
    /// The row a header takes, including the space above and below its box.
    pub fn row_height(&self) -> u16 {
        self.top
            .saturating_add(self.height)
            .saturating_add(self.bottom)
    }
}

/// Palette for AppKit checkboxes and the accent on row drags and drop targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckStyle {
    pub background: crate::Rgb,
    pub border: crate::Rgb,
    pub selected: crate::Rgb,
    pub mark: crate::Rgb,
}

/// Immutable, cheaply shared list snapshot. Reuse it until the contents change.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    data: Arc<Data>,
    cells: Option<Arc<Cells>>,
    pub(crate) check_style: Option<CheckStyle>,
    leading: u16,
    dynamic_type_limit: Option<u16>,
    pub(crate) leading_buttons: usize,
    pub(crate) hover_fill: Option<crate::Rgb>,
    menu_mark: Option<(u16, u16)>,
    actions: Option<Arc<RowActions>>,
    disclosure_style: Option<Arc<DisclosureStyle>>,
}

type Layout = dyn Fn(&Item, crate::Theme) -> crate::View<()> + Send + Sync;

struct Cells {
    height: u16,
    measure: Option<Measurements>,
    layout: Arc<Layout>,
    header: Option<fn(&Item) -> u16>,
    card: Option<CardStyle>,
    plain: bool,
    full_width: bool,
    selection: Option<SelectionStyle>,
}

/// A grouped section drawn behind template cells: each run of rows that
/// starts at a header band joins into one rounded card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardStyle {
    pub fill: crate::Rgb,
    pub ring: crate::Rgb,
    pub divider: crate::Rgb,
    pub radius: u16,
    /// The widest a card and its cell grow, centered in a wider row, so
    /// the list and its scroller can span more than the cards. Zero fills.
    pub max_width: u16,
    /// The least space kept beside a card on each side of the row.
    pub margin: u16,
}

impl CardStyle {
    /// The left edge and width of a card in a row `width` points wide.
    pub fn span(&self, width: f64) -> (f64, f64) {
        let room = (width - 2. * f64::from(self.margin)).max(0.);
        let card = if self.max_width == 0 {
            room
        } else {
            room.min(f64::from(self.max_width))
        };
        (((width - card) / 2.).floor(), card.floor())
    }
}

/// A flat selection that fills the whole row, for template rows that sit
/// edge to edge. AppKit draws it without a ring; other hosts keep their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionStyle {
    pub fill: crate::Rgb,
    pub radius: u16,
}

/// The part of a card one row draws. The first row draws the top ring and
/// corners, the last the bottom ones; every other row ends in a divider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardSegment {
    pub style: CardStyle,
    pub first: bool,
    pub last: bool,
}

struct Measurements {
    measure: Arc<dyn Fn(&Item) -> u16 + Send + Sync>,
    values: Box<[AtomicU16]>,
}

impl std::fmt::Debug for Cells {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cells")
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

impl Rows {
    /// Returns the first duplicate key. Rejecting it avoids ambiguous selection.
    pub fn new(items: impl IntoIterator<Item = Item>) -> Result<Self, u64> {
        Self::with_buttons(items, [])
    }

    /// Build a list with shared shortcuts to existing menu commands.
    /// AppKit shows buttons on plain and templated rows without checks. Other hosts
    /// retain the menu and normal row activation. Missing commands are skipped.
    pub fn with_buttons(
        items: impl IntoIterator<Item = Item>,
        buttons: impl Into<Box<[RowButton]>>,
    ) -> Result<Self, u64> {
        let mut items: Vec<_> = items.into_iter().collect();
        let mut positions = HashMap::with_capacity(items.len());
        let mut detailed = false;
        let mut checkable = false;
        let mut disclosures = false;
        let mut headers = false;
        for (index, item) in items.iter_mut().enumerate() {
            if item.is_header() {
                headers = true;
                disclosures |= item.is_disclosure();
                item.checked = None;
                item.commands = None;
                item.actions = None;
            }
            detailed |= item.detail.is_some();
            checkable |= item.checked.is_some();
            if positions.insert(item.id, index).is_some() {
                return Err(item.id);
            }
        }
        Ok(Self {
            data: Arc::new(Data {
                danger: None,
                buttons: buttons.into(),
                items,
                positions,
                detailed,
                checkable,
                disclosures,
                headers,
                tooltips: false,
                tab_stops: false,
                hover_delay: None,
            }),
            cells: None,
            check_style: None,
            leading: 0,
            dynamic_type_limit: None,
            leading_buttons: 0,
            hover_fill: None,
            menu_mark: None,
            actions: None,
            disclosure_style: None,
        })
    }

    /// Draw section headers made by [`Item::disclosure`] with this style.
    pub fn with_disclosure_style(mut self, style: DisclosureStyle) -> Self {
        self.disclosure_style = Some(Arc::new(style));
        self
    }

    /// The header style set by [`Rows::with_disclosure_style`].
    pub fn disclosure_style(&self) -> Option<DisclosureStyle> {
        self.disclosure_style.as_deref().copied()
    }

    /// Reveal row actions on hover with this style. See [`RowActions`].
    pub fn with_actions(mut self, style: RowActions) -> Self {
        self.actions = Some(Arc::new(style));
        self
    }

    pub fn row_actions(&self) -> Option<RowActions> {
        self.actions.as_deref().copied()
    }

    pub(crate) fn inherit_checks(
        &mut self,
        transfers: bool,
        resolve: impl FnOnce() -> Option<CheckStyle>,
    ) {
        if (self.data.checkable || transfers) && self.check_style.is_none() {
            self.check_style = resolve();
        }
    }

    /// Height of one standard styled check row including inter-row spacing.
    pub const CHECK_ROW_HEIGHT: u16 = 32;

    /// Override the theme's checkbox and drag palette for this snapshot.
    pub fn with_check_style(mut self, style: CheckStyle) -> Self {
        self.check_style = Some(style);
        self
    }

    /// UIKit requests a passive layout of labels and images for visible rows.
    /// AppKit supports fixed-height label layouts with painted backgrounds.
    /// Checked AppKit rows reserve a leading native checkbox beside the template.
    /// The item supplies the accessible text and fallback on other hosts.
    /// AppKit keeps inline buttons as separate accessibility targets.
    pub fn with_cells(
        mut self,
        height: u16,
        layout: impl Fn(&Item, crate::Theme) -> crate::View<()> + Send + Sync + 'static,
    ) -> Self {
        self.cells = Some(Arc::new(Cells {
            height: height.max(1),
            measure: None,
            layout: Arc::new(layout),
            header: None,
            card: None,
            plain: false,
            full_width: false,
            selection: None,
        }));
        self
    }

    /// UIKit may query heights for offscreen rows. Keep measurement independent
    /// of building the view and use the estimate until a row is measured.
    /// Measure only from the item and immutable snapshot data. Clones share
    /// heights until the template or snapshot is replaced.
    pub fn with_variable_cells(
        mut self,
        estimate: u16,
        measure: impl Fn(&Item) -> u16 + Send + Sync + 'static,
        layout: impl Fn(&Item, crate::Theme) -> crate::View<()> + Send + Sync + 'static,
    ) -> Self {
        self.cells = Some(Arc::new(Cells {
            height: estimate.max(1),
            header: None,
            card: None,
            plain: false,
            full_width: false,
            selection: None,
            measure: Some(Measurements {
                measure: Arc::new(measure),
                values: (0..self.items().len()).map(|_| AtomicU16::new(0)).collect(),
            }),
            layout: Arc::new(layout),
        }));
        self
    }

    /// Reserve the top of a cell for a section title drawn by its layout.
    /// Selection starts below it on AppKit. Requires a cell template set
    /// earlier; the band must be shorter than the row.
    ///
    /// # Panics
    /// Without a cell template.
    pub fn with_headers(mut self, header: fn(&Item) -> u16) -> Self {
        let cells = self
            .cells
            .take()
            .expect("with_headers needs a cell template");
        self.cells = Some(Arc::new(Cells {
            height: cells.height,
            layout: cells.layout.clone(),
            header: Some(header),
            card: cells.card,
            plain: cells.plain,
            full_width: cells.full_width,
            selection: cells.selection,
            measure: cells.measure.as_ref().map(|m| Measurements {
                measure: m.measure.clone(),
                values: (0..self.items().len()).map(|_| AtomicU16::new(0)).collect(),
            }),
        }));
        self
    }

    /// Reserve `height` points above the first row for a header drawn
    /// outside the cells, such as [`crate::View::scroll_header`]. The band
    /// joins the first row's header band, so selection and cards start
    /// below it.
    ///
    /// # Panics
    /// Without variable cells set earlier.
    pub fn with_leading(mut self, height: u16) -> Self {
        assert!(
            self.has_variable_cells(),
            "with_leading needs variable cells"
        );
        self.leading = height;
        self
    }

    /// Open a row's context menu from a mark its cell draws: a click within
    /// `width` points that end `trailing` points before the row's trailing
    /// edge (the card's edge with cards), below any header band. AppKit
    /// pops the menu up under the mark. Elsewhere the menu stays reachable
    /// through the platform's context menu gesture.
    pub fn with_menu_mark(mut self, trailing: u16, width: u16) -> Self {
        self.menu_mark = Some((trailing, width));
        self
    }

    #[cfg(all(feature = "native", target_os = "macos"))]
    pub(crate) fn menu_mark(&self) -> Option<(u16, u16)> {
        self.menu_mark
    }

    /// Draw each section as a card behind its cells, below the header bands.
    /// AppKit draws the selection inside the card; other hosts keep their
    /// own row backgrounds. Requires a cell template set earlier.
    ///
    /// # Panics
    /// Without a cell template.
    pub fn with_cards(mut self, style: CardStyle) -> Self {
        let cells = self.cells.take().expect("with_cards needs a cell template");
        self.cells = Some(Arc::new(Cells {
            height: cells.height,
            layout: cells.layout.clone(),
            header: cells.header,
            card: Some(style),
            plain: cells.plain,
            full_width: cells.full_width,
            selection: cells.selection,
            measure: cells.measure.as_ref().map(|m| Measurements {
                measure: m.measure.clone(),
                values: (0..self.items().len()).map(|_| AtomicU16::new(0)).collect(),
            }),
        }));
        self
    }

    /// Keep plain checked-row behavior on AppKit when a cell template only
    /// restyles the row: an outlined selection and a checkbox named by the
    /// row label. Requires a cell template set earlier.
    ///
    /// # Panics
    /// Without a cell template.
    pub fn with_plain_checks(mut self) -> Self {
        let cells = self
            .cells
            .take()
            .expect("with_plain_checks needs a cell template");
        self.cells = Some(Arc::new(Cells {
            height: cells.height,
            layout: cells.layout.clone(),
            header: cells.header,
            card: cells.card,
            plain: true,
            full_width: cells.full_width,
            selection: cells.selection,
            measure: cells.measure.as_ref().map(|m| Measurements {
                measure: m.measure.clone(),
                values: (0..self.items().len()).map(|_| AtomicU16::new(0)).collect(),
            }),
        }));
        self
    }

    /// Lay template cells across the whole row on AppKit instead of keeping
    /// clear of the scroller, which then draws over them. Requires a cell
    /// template set earlier.
    ///
    /// # Panics
    /// Without a cell template.
    pub fn with_full_width_cells(mut self) -> Self {
        let cells = self
            .cells
            .take()
            .expect("with_full_width_cells needs a cell template");
        self.cells = Some(Arc::new(Cells {
            height: cells.height,
            layout: cells.layout.clone(),
            header: cells.header,
            card: cells.card,
            plain: cells.plain,
            full_width: true,
            selection: cells.selection,
            measure: cells.measure.as_ref().map(|m| Measurements {
                measure: m.measure.clone(),
                values: (0..self.items().len()).map(|_| AtomicU16::new(0)).collect(),
            }),
        }));
        self
    }

    /// Whether template cells span the whole row, set by
    /// [`Rows::with_full_width_cells`].
    pub fn full_width_cells(&self) -> bool {
        self.cells.as_ref().is_some_and(|c| c.full_width)
    }

    /// Fill the selected row edge to edge with this style instead of the
    /// host's inset selection. Requires a cell template set earlier.
    ///
    /// # Panics
    /// Without a cell template.
    pub fn with_selection(mut self, style: SelectionStyle) -> Self {
        let cells = self
            .cells
            .take()
            .expect("with_selection needs a cell template");
        self.cells = Some(Arc::new(Cells {
            height: cells.height,
            layout: cells.layout.clone(),
            header: cells.header,
            card: cells.card,
            plain: cells.plain,
            full_width: cells.full_width,
            selection: Some(style),
            measure: cells.measure.as_ref().map(|m| Measurements {
                measure: m.measure.clone(),
                values: (0..self.items().len()).map(|_| AtomicU16::new(0)).collect(),
            }),
        }));
        self
    }

    /// The flat selection set by [`Rows::with_selection`].
    pub fn selection_style(&self) -> Option<SelectionStyle> {
        self.cells.as_ref()?.selection
    }

    pub fn has_cards(&self) -> bool {
        self.cells.as_ref().is_some_and(|c| c.card.is_some())
    }

    /// The card style behind every row, if the list draws cards.
    pub fn card_style(&self) -> Option<CardStyle> {
        self.cells.as_ref()?.card
    }

    /// The card part a row draws; `None` without cards or past the end.
    pub fn card_at(&self, index: usize) -> Option<CardSegment> {
        let style = self.cells.as_ref()?.card?;
        let count = self.items().len();
        if index >= count {
            return None;
        }
        let starts = |i: usize| i == 0 || self.header_height_at(i) > 0;
        Some(CardSegment {
            style,
            first: starts(index),
            last: index + 1 == count || starts(index + 1),
        })
    }

    /// Height of the section band at the top of a row; zero without one.
    pub fn header_height_at(&self, index: usize) -> u16 {
        let Some(item) = self.items().get(index) else {
            return 0;
        };
        let leading = if index == 0 { self.leading } else { 0 };
        let header = self.cells.as_ref().and_then(|c| c.header);
        header
            .map_or(0, |header| header(item))
            .saturating_add(leading)
            .min(self.cell_height_at(index).unwrap_or(0).saturating_sub(1))
    }

    pub fn cell_height_at(&self, index: usize) -> Option<u16> {
        let cells = self.cells.as_ref()?;
        let item = self.items().get(index)?;
        let Some(heights) = &cells.measure else {
            return Some(cells.height);
        };
        let leading = if index == 0 { self.leading } else { 0 };
        let slot = &heights.values[index];
        let cached = slot.load(Ordering::Relaxed);
        if cached != 0 {
            return Some(cached.saturating_add(leading));
        }
        let height = (heights.measure)(item).max(1);
        slot.store(height, Ordering::Relaxed);
        Some(height.saturating_add(leading))
    }

    pub fn cell_height(&self) -> Option<u16> {
        self.cells.as_ref().map(|cells| cells.height)
    }

    pub fn cell(&self, index: usize, theme: crate::Theme) -> Option<crate::View<()>> {
        let cells = self.cells.as_ref()?;
        let layout = (cells.layout)(self.items().get(index)?, theme);
        Some(if index == 0 && self.leading > 0 {
            crate::column([crate::spacer().height(self.leading), layout]).gap(0)
        } else {
            layout
        })
    }

    /// Buttons configured for this snapshot, in leading to trailing order.
    pub fn buttons(&self) -> &[RowButton] {
        &self.data.buttons
    }

    #[cfg(all(feature = "native", target_os = "macos"))]
    pub(crate) fn fills_check_selection(&self) -> bool {
        self.data.checkable && self.cells.as_ref().is_some_and(|c| !c.plain)
    }

    #[cfg(all(feature = "native", target_os = "macos"))]
    pub(crate) fn plain_checks(&self) -> bool {
        self.cells.as_ref().is_some_and(|c| c.plain)
    }

    pub(crate) fn has_variable_cells(&self) -> bool {
        self.cells.as_ref().is_some_and(|c| c.measure.is_some())
    }

    pub fn has_details(&self) -> bool {
        self.data.detailed
    }

    pub fn items(&self) -> &[Item] {
        &self.data.items
    }

    pub fn position(&self, id: u64) -> Option<usize> {
        self.data.positions.get(&id).copied()
    }

    pub fn same_snapshot(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data)
            && self.check_style == other.check_style
            && self.dynamic_type_limit == other.dynamic_type_limit
            && self.leading == other.leading
            && self.leading_buttons == other.leading_buttons
            && self.hover_fill == other.hover_fill
            && self.menu_mark == other.menu_mark
            && self.actions == other.actions
            && self.disclosure_style == other.disclosure_style
            && match (&self.cells, &other.cells) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}
