use std::{
    collections::HashMap,
    ops::Range,
    sync::{
        atomic::{AtomicU16, Ordering},
        Arc,
    },
};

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
    pub trailing: Option<Arc<str>>,
    pub detail_icon: Option<&'static SvgIcon>,
    pub badge: Option<&'static SvgIcon>,
    /// A short line below the detail, aligned with the trailing note.
    pub footer: Option<Arc<str>>,
    pub footer_icon: Option<&'static SvgIcon>,
    /// Text at the leading edge of the footer line, such as a branch.
    pub footer_lead: Option<Arc<str>>,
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
            trailing: None,
            detail_icon: None,
            badge: None,
            footer: None,
            footer_icon: None,
            footer_lead: None,
            footer_max: 0,
            emphasized: false,
            commands: None,
            disabled_commands: None,
            actions: None,
            disclosure: None,
        }
    }

    /// Make this row a section header that opens and closes the rows listed
    /// under it, such as "Snoozed (3)". A click, Return or Space reaches the
    /// list's activate handler with the header's id, so the app opens or
    /// closes the section; Shift never extends to it, and keyboard
    /// activation keeps it as the list's keyboard row. It has no checkbox,
    /// menu, row actions or drag. Hosts draw it with the
    /// list's [`DisclosureStyle`] where they support one and expose it as a
    /// button with its expanded state. Search never matches it.
    pub fn disclosure(mut self, open: bool) -> Self {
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

    pub fn secondary_text(&self) -> Option<std::borrow::Cow<'_, str>> {
        let Some(footer) = self.footer.as_deref() else {
            return self.detail_text();
        };
        let alt = self.footer_icon.map_or("", |icon| icon.alt);
        let detail = self.detail_text();
        let lead = self.footer_lead.as_deref().unwrap_or("");
        Some(
            [detail.as_deref().unwrap_or(""), lead, alt, footer]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
                .into(),
        )
    }

    pub(crate) fn detail_text(&self) -> Option<std::borrow::Cow<'_, str>> {
        let detail = self.detail.as_deref()?;
        let prefix = self.detail_icon.map_or("", |i| i.alt);
        let suffix = self.badge.map_or("", |i| i.alt);
        if prefix.is_empty() && suffix.is_empty() {
            return Some(detail.into());
        }
        Some(
            [prefix, detail, suffix]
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

/// Expose a context menu command as a trailing native row button where supported.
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

#[derive(Debug, Default)]
struct Data {
    buttons: Box<[RowButton]>,
    items: Vec<Item>,
    positions: HashMap<u64, usize>,
    detailed: bool,
    checkable: bool,
    disclosures: bool,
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
    measure: fn(&Item) -> u16,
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
    /// AppKit shows buttons on standard rows without checks. Other hosts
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
        for (index, item) in items.iter_mut().enumerate() {
            if item.is_disclosure() {
                disclosures = true;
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
                buttons: buttons.into(),
                items,
                positions,
                detailed,
                checkable,
                disclosures,
            }),
            cells: None,
            check_style: None,
            leading: 0,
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

    /// Whether any row is a section header made by [`Item::disclosure`].
    pub fn has_disclosures(&self) -> bool {
        self.data.disclosures
    }

    /// The section header at `index`, if that row is one: its open state.
    pub fn disclosure_at(&self, index: usize) -> Option<bool> {
        self.items().get(index)?.disclosure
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
    /// The item remains the single accessibility and activation target and
    /// provides the text fallback on platforms without custom cells.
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
    /// The measurement must depend only on the immutable item. Clones share
    /// heights until the template or snapshot is replaced.
    pub fn with_variable_cells(
        mut self,
        estimate: u16,
        measure: fn(&Item) -> u16,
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
                measure,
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
                measure: m.measure,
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
                measure: m.measure,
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
                measure: m.measure,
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
                measure: m.measure,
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
                measure: m.measure,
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
            && self.leading == other.leading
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

/// Search over one immutable row snapshot. Extract search text once at binding
/// time. The first nonempty query normalizes it and later edits reuse it.
pub struct RowSearch {
    source: Rows,
    visible: Rows,
    fields: Vec<String>,
    normalize: fn(&str) -> String,
    indexed: bool,
    query: String,
}

impl Rows {
    /// Bind search text to this snapshot, independently of displayed details.
    /// Normalization must be deterministic and map empty text to an empty string.
    pub fn searchable(
        self,
        normalize: fn(&str) -> String,
        text: impl FnMut(&Item) -> String,
    ) -> RowSearch {
        RowSearch {
            fields: self.items().iter().map(text).collect(),
            visible: self.clone(),
            source: self,
            normalize,
            indexed: false,
            query: String::new(),
        }
    }

    /// Rebuild display fields, such as a section title in `leading`, after
    /// filtering. Keys, order, buttons, check style and the cell template
    /// carry over; measured heights are taken again.
    ///
    /// # Panics
    /// If `f` changes an item's id.
    pub fn map_items(&self, mut f: impl FnMut(&Item) -> Item) -> Self {
        let items = self.items().iter().map(|item| {
            let next = f(item);
            assert_eq!(next.id, item.id, "map_items must keep row ids");
            next
        });
        let mut rows =
            Self::with_buttons(items, self.data.buttons.clone()).expect("ids are unchanged");
        rows.check_style = self.check_style;
        rows.leading = self.leading;
        rows.menu_mark = self.menu_mark;
        rows.actions = self.actions.clone();
        rows.disclosure_style = self.disclosure_style.clone();
        rows.cells = self.cells.as_ref().map(|cells| match &cells.measure {
            Some(heights) => Arc::new(Cells {
                height: cells.height,
                layout: cells.layout.clone(),
                header: cells.header,
                card: cells.card,
                plain: cells.plain,
                full_width: cells.full_width,
                selection: cells.selection,
                measure: Some(Measurements {
                    measure: heights.measure,
                    values: (0..rows.items().len()).map(|_| AtomicU16::new(0)).collect(),
                }),
            }),
            None => cells.clone(),
        });
        rows
    }

    fn excluding(&self, position: usize) -> Self {
        let mut keep = Vec::with_capacity(self.items().len() - 1);
        keep.extend(0..position);
        keep.extend(position + 1..self.items().len());
        self.subset(&keep)
    }

    fn subset(&self, indices: &[usize]) -> Self {
        let mut rows = Self::with_buttons(
            indices.iter().map(|&i| self.items()[i].clone()),
            self.data.buttons.clone(),
        )
        .expect("subset of unique rows");
        rows.check_style = self.check_style;
        rows.leading = self.leading;
        rows.menu_mark = self.menu_mark;
        rows.actions = self.actions.clone();
        rows.disclosure_style = self.disclosure_style.clone();
        rows.cells = self.cells.as_ref().map(|cells| {
            if let Some(heights) = &cells.measure {
                Arc::new(Cells {
                    height: cells.height,
                    layout: cells.layout.clone(),
                    header: cells.header,
                    card: cells.card,
                    plain: cells.plain,
                    full_width: cells.full_width,
                    selection: cells.selection,
                    measure: Some(Measurements {
                        measure: heights.measure,
                        values: indices
                            .iter()
                            .map(|&i| AtomicU16::new(heights.values[i].load(Ordering::Relaxed)))
                            .collect(),
                    }),
                })
            } else {
                cells.clone()
            }
        });
        rows
    }
}

impl RowSearch {
    /// Require every whitespace-separated term in any order. Preserve the
    /// original item order, keys, commands and cell templates. Clearing the
    /// query restores the original snapshot. Returns whether the rows changed.
    pub fn set_query(&mut self, input: &str) -> bool {
        let query = (self.normalize)(input);
        if query == self.query {
            return false;
        }
        self.query = query;
        if self.query.is_empty() {
            return self.reset();
        }
        if !self.indexed {
            for text in &mut self.fields {
                *text = (self.normalize)(text);
            }
            self.indexed = true;
        }
        let terms: Vec<_> = self.query.split_whitespace().collect();
        let items = self.source.items();
        let matches = |i: usize, text: &str| {
            !items[i].is_disclosure() && terms.iter().all(|word| text.contains(*word))
        };
        let Some(first_miss) = self
            .fields
            .iter()
            .enumerate()
            .position(|(i, s)| !matches(i, s))
        else {
            return self.reset();
        };
        let mut indices: Vec<_> = (0..first_miss).collect();
        indices.extend(
            self.fields
                .iter()
                .enumerate()
                .skip(first_miss + 1)
                .filter_map(|(i, text)| matches(i, text).then_some(i)),
        );
        if indices.len() == self.visible.items().len()
            && indices
                .iter()
                .zip(self.visible.items())
                .all(|(&i, item)| self.source.items()[i].id == item.id)
        {
            return false;
        }
        self.visible = self.source.subset(&indices);
        true
    }

    fn reset(&mut self) -> bool {
        if self.visible.same_snapshot(&self.source) {
            return false;
        }
        self.visible = self.source.clone();
        true
    }

    /// Remove a key from both the source and the current result. Keeps
    /// earlier snapshots immutable and reuses the remaining search fields.
    pub fn remove(&mut self, key: u64) -> bool {
        let Some(position) = self.source.position(key) else {
            return false;
        };
        let all = self.visible.same_snapshot(&self.source);
        self.source = self.source.excluding(position);
        self.fields.remove(position);
        if all {
            self.visible = self.source.clone();
        } else if let Some(i) = self.visible.position(key) {
            self.visible = self.visible.excluding(i);
        } else if self.visible.items().len() == self.source.items().len() {
            self.visible = self.source.clone();
        }
        true
    }

    /// The current result, ready to share with a list control.
    pub fn rows(&self) -> &Rows {
        &self.visible
    }

    /// True for a nonempty normalized query, even if it matches every row.
    pub fn is_filtering(&self) -> bool {
        !self.query.is_empty()
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn a_flat_selection_survives_mapping_and_search() {
        let style = SelectionStyle {
            fill: crate::Rgb(1, 2, 3),
            radius: 6,
        };
        let plain = Rows::new([Item::new(1, "Alpha"), Item::new(2, "Beta")])
            .unwrap()
            .with_cells(32, |item, _| crate::label("title", item.label.to_string()));
        assert_eq!(plain.selection_style(), None);
        let rows = plain.with_selection(style);
        assert_eq!(rows.selection_style(), Some(style));
        let mapped = rows.map_items(|item| Item::new(item.id, format!("{} again", item.label)));
        assert_eq!(mapped.selection_style(), Some(style));
        let mut search =
            mapped.searchable(|text| text.to_lowercase(), |item| item.label.to_string());
        assert!(search.set_query("beta"));
        assert_eq!(search.rows().items().len(), 1);
        assert_eq!(search.rows().selection_style(), Some(style));
    }

    #[test]
    fn archive_style_search_preserves_cells_and_commands() {
        use std::sync::atomic::AtomicUsize;
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        let button = RowButton {
            key: "act",
            width: 40,
            icon: None,
        };
        let rows = Rows::with_buttons(
            [
                Item::new(5, "First"),
                Item::new(9, "Second row").context_menu([RowCommand {
                    key: "act",
                    label: "Act".into(),
                }]),
            ],
            [button],
        )
        .unwrap()
        .with_variable_cells(
            32,
            |item| u16::try_from(item.id).expect("fixture id") * 10,
            |item, _| crate::label("title", item.label.to_string()),
        );
        assert_eq!(rows.cell_height_at(0), Some(50));
        assert_eq!(rows.cell_height_at(1), Some(90));
        let mut search = rows.clone().searchable(
            |text| {
                CALLS.fetch_add(1, Ordering::Relaxed);
                text.trim().to_lowercase()
            },
            |item| format!("Group {}", item.label),
        );
        assert_eq!(CALLS.load(Ordering::Relaxed), 0);
        assert!(search.set_query("row GROUP"));
        assert_eq!(CALLS.load(Ordering::Relaxed), 3);
        let found = search.rows().clone();
        assert_eq!(found.position(9), Some(0));
        assert_eq!(found.position(5), None);
        assert_eq!(found.cell_height_at(0), Some(90));
        assert_eq!(found.buttons()[0].key, "act");
        assert_eq!(found.items()[0].commands.as_ref().unwrap()[0].key, "act");
        assert!(!search.set_query("second"));
        assert!(found.same_snapshot(search.rows()));
        assert_eq!(CALLS.load(Ordering::Relaxed), 4);
        assert!(search.set_query("absent"));
        assert!(search.rows().items().is_empty());
        assert!(search.set_query("group"));
        assert!(search.is_filtering());
        assert!(rows.same_snapshot(search.rows()));
        assert!(!search.set_query("  "));
        assert!(!search.is_filtering());
        assert_eq!(CALLS.load(Ordering::Relaxed), 7);
        assert!(search.set_query("row"));
        assert!(!search.remove(77));
        assert!(search.remove(5));
        assert_eq!(search.rows().position(9), Some(0));
        assert!(!search.set_query(""));
        assert_eq!(search.rows().cell_height_at(0), Some(90));
        assert!(search.remove(9));
        assert!(search.rows().items().is_empty());
        assert_eq!(CALLS.load(Ordering::Relaxed), 9);
        assert_eq!(rows.position(9), Some(1));
        assert_eq!(found.position(9), Some(0));
    }
}

/// Variable-height list geometry in whole logical points. Both representations
/// use Fenwick trees. Seeks and single height corrections are logarithmic.
pub struct Heights(Storage);

enum Storage {
    Dense {
        tree: Vec<u64>,
        heights: Vec<u32>,
    },
    Estimated {
        rows: usize,
        estimate: u32,
        measured: HashMap<usize, u64>,
    },
}

fn estimated_block(slot: usize, estimate: u32) -> u64 {
    slot.isolate_lowest_one() as u64 * u64::from(estimate)
}

#[inline]
fn prefix(mut slot: usize, block: impl Fn(usize) -> u64) -> u64 {
    let mut total = 0;
    while slot > 0 {
        total += block(slot);
        slot &= slot - 1;
    }
    total
}

#[inline]
fn seek(rows: usize, mut offset: u64, block: impl Fn(usize) -> u64) -> usize {
    let mut slot = 0;
    let mut bit = rows.isolate_highest_one();
    while bit > 0 {
        let next = slot + bit;
        if next <= rows {
            let height = block(next);
            if height <= offset {
                offset -= height;
                slot = next;
            }
        }
        bit >>= 1;
    }
    slot
}

impl Heights {
    /// Use known heights for compact storage and fast lookups.
    pub fn new(heights: impl IntoIterator<Item = u32>) -> Self {
        let heights: Vec<_> = heights.into_iter().collect();
        let mut tree = vec![0; heights.len() + 1];
        for (i, h) in heights.iter().enumerate() {
            let slot = i + 1;
            tree[slot] += u64::from(*h);
            let parent = slot + slot.isolate_lowest_one();
            if parent < tree.len() {
                tree[parent] += tree[slot];
            }
        }
        Self(Storage::Dense { tree, heights })
    }

    /// Reserve geometry for up to u32::MAX rows without allocating per row.
    /// Only changed prefix blocks consume storage. Prefer `new` if most
    /// heights are already known, since sparse lookups require hashing.
    pub fn estimated(rows: usize, estimate: u32) -> Self {
        assert!(u32::try_from(rows).is_ok(), "total height must fit in u64");
        Self(Storage::Estimated {
            rows,
            estimate,
            measured: HashMap::new(),
        })
    }

    fn rows(&self) -> usize {
        match &self.0 {
            Storage::Dense { heights, .. } => heights.len(),
            Storage::Estimated { rows, .. } => *rows,
        }
    }

    /// Distance from the start to the top of a row, clamped to total height.
    #[inline]
    pub fn top(&self, row: usize) -> u64 {
        let end = row.min(self.rows());
        match &self.0 {
            Storage::Dense { tree, .. } => prefix(end, |i| tree[i]),
            Storage::Estimated {
                estimate, measured, ..
            } if measured.is_empty() => end as u64 * u64::from(*estimate),
            Storage::Estimated {
                estimate, measured, ..
            } => prefix(end, |i| {
                measured
                    .get(&i)
                    .copied()
                    .unwrap_or_else(|| estimated_block(i, *estimate))
            }),
        }
    }

    /// The first row whose bottom is past `offset`, or the end of the list.
    #[inline]
    pub fn at(&self, offset: u64) -> usize {
        match &self.0 {
            Storage::Dense { tree, heights } => seek(heights.len(), offset, |i| tree[i]),
            Storage::Estimated {
                rows,
                estimate,
                measured,
            } if measured.is_empty() => offset
                .checked_div(u64::from(*estimate))
                .map_or(*rows, |n| usize::try_from(n).unwrap_or(*rows).min(*rows)),
            Storage::Estimated {
                rows,
                estimate,
                measured,
            } => seek(*rows, offset, |i| {
                measured
                    .get(&i)
                    .copied()
                    .unwrap_or_else(|| estimated_block(i, *estimate))
            }),
        }
    }

    /// Half-open range, including partially visible rows. Does not allocate.
    #[inline]
    pub fn visible(&self, offset: u64, viewport: u64) -> Range<usize> {
        let first = self.at(offset);
        if viewport == 0 || first == self.rows() {
            return first..first;
        }
        let last = self.at(offset.saturating_add(viewport - 1));
        first..last.saturating_add(1).min(self.rows())
    }

    fn height(&self, row: usize) -> u64 {
        match &self.0 {
            Storage::Dense { heights, .. } => u64::from(heights[row]),
            Storage::Estimated { .. } => self.top(row + 1) - self.top(row),
        }
    }

    /// Correct a measured row and return a new offset preserving the reader's
    /// position, or the bottom of the document when following a live stream.
    pub fn measure(
        &mut self,
        row: usize,
        height: u32,
        offset: u64,
        viewport: u64,
        follow: bool,
    ) -> u64 {
        let rows = self.rows();
        assert!(row < rows);
        let anchor = self.at(offset);
        let within = offset - self.top(anchor);
        let old = self.height(row);
        if old != u64::from(height) {
            let mut slot = row + 1;
            while slot <= rows {
                match &mut self.0 {
                    Storage::Dense { tree, heights } => {
                        heights[row] = height;
                        tree[slot] = tree[slot] - old + u64::from(height);
                    }
                    Storage::Estimated {
                        estimate, measured, ..
                    } => {
                        let base = estimated_block(slot, *estimate);
                        let sum =
                            measured.get(&slot).copied().unwrap_or(base) - old + u64::from(height);
                        if sum == base {
                            measured.remove(&slot);
                        } else {
                            measured.insert(slot, sum);
                        }
                    }
                }
                let Some(parent) = slot.checked_add(slot.isolate_lowest_one()) else {
                    break;
                };
                slot = parent;
            }
        }
        let bottom = self.top(rows).saturating_sub(viewport);
        if follow || anchor == rows {
            return bottom;
        }
        bottom.min(self.top(anchor) + within.min(self.height(anchor).saturating_sub(1)))
    }
}

#[test]
fn list_supplemental_text_stays_on_the_title_line() {
    let item = Item::new(7, "Café").detail("Garden").trailing("5m");
    assert_eq!(item.display_text("\n"), "Café, 5m\nGarden");
    assert_eq!(item.display_text(", "), "Café, 5m, Garden");
    let marked = item.clone().leading("☑");
    assert_eq!(&*marked.label, "Café");
    assert_eq!(marked.display_text("\n"), "☑  Café, 5m\nGarden");
    assert_eq!(item.trailing("").display_text("\n"), "Café\nGarden");
}

#[test]
fn list_status_survives_without_image_support() {
    static PROJECT: SvgIcon = SvgIcon {
        bytes: b"<svg/>",
        alt: "",
    };
    static PIN: SvgIcon = SvgIcon {
        bytes: b"<svg/>",
        alt: "Pinned",
    };
    let row = Item::new(1, "Title")
        .detail("Project")
        .detail_icons(&PROJECT, Some(&PIN));
    assert_eq!(row.display_text("\n"), "Title\nProject, Pinned");
    assert_eq!(
        row.detail_icons(&PROJECT, None).display_text("\n"),
        "Title\nProject"
    );
}

#[test]
fn list_footer_follows_the_detail_in_text() {
    static MARK: SvgIcon = SvgIcon {
        bytes: b"<svg/>",
        alt: "Claude",
    };
    let row = Item::new(1, "Title").detail("Project");
    assert_eq!(
        row.clone()
            .footer("Sonnet 4.6", Some(&MARK))
            .display_text("\n"),
        "Title\nProject, Claude, Sonnet 4.6"
    );
    assert_eq!(
        Item::new(2, "Title")
            .footer("Sonnet", None)
            .display_text("\n"),
        "Title\nSonnet"
    );
    assert_eq!(
        row.clone()
            .footer("Sonnet 4.6", Some(&MARK))
            .footer_lead("main")
            .footer_max(138)
            .display_text("\n"),
        "Title\nProject, main, Claude, Sonnet 4.6"
    );
    let empty = row.footer("", Some(&MARK));
    assert!(empty.footer.is_none() && empty.footer_icon.is_none());
    assert_eq!(empty.detail_text().as_deref(), Some("Project"));
}

#[cfg(all(feature = "native", target_os = "macos"))]
#[test]
fn list_plain_checks_keep_the_outlined_selection_through_edits() {
    let rows = Rows::new([Item::new(1, "a.rs").checked(false), Item::new(2, "b.rs")])
        .expect("unique rows")
        .with_cells(30, |item, _| crate::label("cell", item.label.as_ref()));
    assert!(rows.fills_check_selection() && !rows.plain_checks());
    let plain = rows.with_plain_checks();
    assert!(!plain.fills_check_selection() && plain.plain_checks());
    let edited = plain.map_items(|item| item.clone().leading("Changed"));
    assert!(edited.plain_checks() && edited.excluding(0).plain_checks());
    assert_eq!(edited.cell_height(), Some(30));
}

#[test]
fn full_width_cells_survive_edits_and_later_templates() {
    let rows = Rows::new([Item::new(1, "a"), Item::new(2, "b")])
        .expect("unique rows")
        .with_cells(30, |item, _| crate::label("cell", item.label.as_ref()));
    assert!(!rows.full_width_cells());
    let wide = rows.with_full_width_cells();
    assert!(wide.full_width_cells());
    let edited = wide.map_items(|item| item.clone().leading("Changed"));
    assert!(edited.full_width_cells() && edited.excluding(0).full_width_cells());
    let selected = edited.with_selection(SelectionStyle {
        fill: crate::Rgb(1, 2, 3),
        radius: 4,
    });
    assert!(selected.full_width_cells());
    assert_eq!(selected.cell_height(), Some(30));
}

#[test]
fn list_leading_band_stays_above_whichever_row_comes_first() {
    let rows = Rows::new((1..=3).map(|id| Item::new(id, format!("Row {id}"))))
        .expect("unique rows")
        .with_variable_cells(
            20,
            |_| 20,
            |item, _| crate::label("cell", item.label.as_ref()),
        )
        .with_headers(|item| if item.id == 2 { 6 } else { 0 })
        .with_cards(CardStyle {
            fill: crate::Rgb(0, 0, 0),
            ring: crate::Rgb(0, 0, 0),
            divider: crate::Rgb(0, 0, 0),
            radius: 4,
            max_width: 0,
            margin: 0,
        })
        .with_leading(30)
        .with_menu_mark(8, 16);
    assert_eq!(rows.cell_height_at(0), Some(50));
    assert_eq!(rows.header_height_at(0), 30);
    assert_eq!(rows.cell_height_at(1), Some(20));
    assert_eq!(rows.header_height_at(1), 6);
    assert!(rows.card_at(0).is_some_and(|card| card.first));
    let mut search = rows
        .clone()
        .searchable(str::to_lowercase, |item| item.label.to_string());
    search.set_query("row 2");
    let filtered = search.rows();
    assert_eq!(filtered.items().len(), 1);
    assert_eq!(filtered.cell_height_at(0), Some(50));
    assert_eq!(filtered.header_height_at(0), 36);
    let mapped = filtered.map_items(Item::clone);
    assert_eq!(mapped.header_height_at(0), 36);
    assert_eq!(mapped.menu_mark, Some((8, 16)));
    assert!(!mapped.same_snapshot(&rows));
}
