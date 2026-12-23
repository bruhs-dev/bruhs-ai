use crate::TextStyle;
use std::{
    cell::{Ref, RefCell},
    ops::Range,
    rc::Rc,
};

mod position;
pub use position::ReadingPosition;
mod actions;
pub use actions::{InlineButton, TextAction};
mod numbers;
pub use numbers::NumberedLook;
mod fill;
pub use fill::LineFill;

/// Layout hints in points for a paragraph of styled text on UIKit and AppKit.
/// A line height is exact; an empty paragraph with one is a fixed gap.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Paragraph {
    pub right_aligned: bool,
    /// Fit an AppKit paragraph background to the width of its content.
    pub fit_background: bool,
    pub inset: u16,
    pub first_line_inset: Option<u16>,
    pub end_inset: u16,
    /// Percent of the text width added to the inset of a right-aligned
    /// backdrop, so a bubble keeps its share of any column on Apple hosts.
    pub inset_percent: u8,
    pub line_height: u16,
    /// The line height in half points on AppKit, where each line's text is
    /// then centered in it, whatever font draws its characters. Zero uses
    /// `line_height`, which the other hosts always do.
    pub line_halves: u16,
    /// Half points the text sits above the center of a `line_halves` line.
    pub lift_halves: u16,
    pub before: u16,
    /// How much of the spacing before a block belongs inside its backdrop.
    pub header_height: u16,
    pub after: u16,
    pub decoration: Option<TextDecoration>,
    /// A list marker's gap on Apple hosts. In a hanging first line, a
    /// leading tab right-aligns the marker to end this many points before
    /// the inset, and the next tab starts the item's text at the inset.
    pub marker_gap: Option<u16>,
    pub trailing_tab: Option<u16>,
    /// AppKit's horizontal padding inside each run background, in points.
    pub run_padding: u16,
    /// Lines AppKit draws beside the paragraph to group it with its neighbors.
    pub guides: [Option<Guide>; 2],
    /// A line AppKit draws across the column near the paragraph's first line.
    pub separator: Option<Separator>,
    /// A band AppKit draws behind the paragraph, inside its card.
    pub fill: Option<LineFill>,
}

/// A horizontal line one point thick, from `inset` to `end_inset` points
/// inside the text column. Its top is `offset` points below the top of the
/// first line of text, or above it when negative. It is drawn over a backdrop,
/// is not part of the text and takes no clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Separator {
    pub color: crate::Rgb,
    pub inset: u16,
    pub end_inset: u16,
    pub offset: i16,
}

/// A vertical line one point wide, `inset` points into the text column. It
/// covers the paragraph's lines and runs `above` and `below` points past
/// them. It is not part of the text and takes no clicks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    pub color: crate::Rgb,
    pub inset: u16,
    pub above: u16,
    pub below: u16,
}

/// A noninteractive backdrop or trailing rule for a single styled run.
/// A backdrop spans the paragraph's lines, from its inset to its end inset,
/// grown by the padding. A right-aligned line that fits hugs its text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextDecoration {
    Background {
        color: crate::Rgb,
        radius: u16,
        padding_x: u16,
        padding_y: u16,
        border: Option<crate::Rgb>,
    },
    Rule {
        color: crate::Rgb,
        gap: u16,
    },
    /// A chevron after the run's last line, pointing right when closed and
    /// down when open, drawn in a square of `size` points. It is not part of
    /// the text, so it is never copied or read aloud.
    Disclosure {
        color: crate::Rgb,
        gap: u16,
        size: u16,
        open: bool,
    },
    /// An SVG in a square of `size` points before the run's first line,
    /// ending `gap` points before its text and centered on the line. The
    /// paragraph's inset must leave room for it. It is drawn in the SVG's
    /// own colors and is not part of the text, so it is never copied or
    /// read aloud. Hosts without vector images leave the room empty.
    Icon {
        svg: &'static [u8],
        size: u16,
        gap: u16,
    },
    /// Leading template PNG, size, gap and tint. Like Icon, it leaves the text intact.
    #[cfg(target_os = "ios")]
    RasterIcon(&'static [u8], u16, u16, crate::Rgb),
    /// An image in a box `height` points tall, `gap` points below the
    /// run's last line, spanning the paragraph from its inset to its end
    /// inset. The image keeps its aspect ratio, is scaled up or down to fit
    /// the box (CSS `object-fit: contain`), and is centered in it, which
    /// `fill` paints first when set. The paragraph's `after` must leave room
    /// for the gap and box. It is not part of the text, so the run's text
    /// names it for copies and assistive technology. Hosts that draw no
    /// images show only the run's text (Windows and GTK reserve no room).
    Image {
        image: DocumentImage,
        height: u16,
        gap: u16,
        fill: Option<crate::Rgb>,
    },
}

mod image;
mod media;
pub use media::{DocumentMedia, MediaAnchor, MediaPresentation, MediaResources, MediaTrack};
pub(crate) mod raster;
pub use image::DocumentImage;

/// Ranges in the displayed text. The platform coordinates count UTF-16 units.
#[derive(Clone, PartialEq, Eq)]
pub struct TextRun {
    pub bytes: Range<usize>,
    pub utf16: Range<usize>,
    pub style: TextStyle,
    pub paragraph: Option<Paragraph>,
}

mod snippet;
pub use snippet::Snippet;
mod copy;
pub use copy::copied_without_reveals;

/// Text in a document that a pointer host draws only while the pointer is
/// over `hover`, as a row of actions that appears when its turn is hovered.
/// Both ranges count UTF-16 units; `hover` includes its end, so the line
/// break after the last line still counts. The text stays in the document
/// for selection and assistive technology. Hosts leave it out of copies
/// (see [`copied_without_reveals`]), including Windows keyboard shortcuts
/// and `WM_COPY`. A pointer host also draws it while keyboard focus or the
/// selection is in `hover`.
/// Hosts without pointer tracking draw it at all times.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoverReveal {
    pub hover: Range<usize>,
    pub shown: Range<usize>,
}

/// The reveal whose hover range holds the character at `at`.
pub fn hovered_reveal(reveals: &[HoverReveal], at: Option<usize>) -> Option<usize> {
    let at = at?;
    reveals
        .iter()
        .position(|r| r.hover.start <= at && at <= r.hover.end)
}

#[cfg(any(all(target_os = "ios", feature = "native"), test))]
pub(crate) fn hug_inset(width: f64, p: Paragraph, natural: f64) -> f64 {
    let room = width - f64::from(p.end_inset) - natural;
    room.max(least_inset(width, p))
}

#[cfg(any(all(target_os = "ios", feature = "native"), test))]
pub(crate) fn least_inset(width: f64, p: Paragraph) -> f64 {
    f64::from(p.inset) + width * f64::from(p.inset_percent) / 100.
}

#[cfg(test)]
#[test]
fn a_right_aligned_run_that_fits_sits_flush_right_with_left_aligned_lines() {
    let p = |inset, inset_percent| Paragraph {
        inset,
        end_inset: 12,
        inset_percent,
        ..Paragraph::default()
    };
    assert_eq!(hug_inset(600., p(90, 0), 120.), 468.);
    assert_eq!(hug_inset(600., p(90, 0), 498.), 90.);
    assert_eq!(hug_inset(600., p(90, 0), 560.), 90.);
    assert_eq!(hug_inset(600., p(12, 15), 560.), 102.);
    assert_eq!(hug_inset(400., p(12, 15), 120.), 268.);
}

#[cfg(any(all(target_os = "ios", feature = "native"), test))]
pub(crate) fn decorated_spans(runs: &[TextRun]) -> Vec<(Range<usize>, Paragraph)> {
    let mut spans: Vec<(Range<usize>, Paragraph)> = Vec::new();
    for run in runs {
        let Some(p) = run.paragraph.filter(|p| p.decoration.is_some()) else {
            continue;
        };
        match spans.last_mut() {
            Some((range, last)) if range.end == run.utf16.start && *last == p => {
                range.end = run.utf16.end;
            }
            _ => spans.push((run.utf16.clone(), p)),
        }
    }
    spans
}

mod links;
pub use links::TextLink;
#[cfg(test)]
mod tests;

/// Stable across revisions of one document. A different identity resets
/// selection and scroll state even if two documents contain identical text.
#[derive(Clone, Default)]
pub struct DocumentId(Rc<()>);
impl DocumentId {
    pub(crate) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Default)]
struct Storage {
    position: Option<ReadingPosition>,
    identity: DocumentId,
    last: Option<Fragment>,
    pending: Option<TextSnapshot>,
    text: String,
    utf16: usize,
    runs: Vec<TextRun>,
    media: Vec<MediaAnchor>,
    links: Vec<TextLink>,
    snippets: Vec<Snippet>,
    paragraph: Option<Paragraph>,
}

impl Storage {
    fn len(&self) -> usize {
        self.text.len() + self.pending.as_ref().map_or(0, |p| p.end)
    }

    fn materialize(&mut self) {
        if let Some(fragment) = self.pending.take() {
            self.copy_fragment(&fragment, 0, 0);
        }
    }

    fn copy_fragment(&mut self, fragment: &TextSnapshot, start: usize, offset: usize) {
        let source = fragment.data.borrow();
        let bytes = self.text.len() - start;
        let units = self.utf16 - offset;
        self.text.push_str(&source.text[start..fragment.end]);
        self.utf16 = units + fragment.units;
        self.copy_links(&source, offset, fragment.units, units);
        self.copy_snippets(&source, offset, fragment, units);
        let first_media = source.media.partition_point(|a| a.utf16.start < offset);
        self.media.extend(
            source.media[first_media..]
                .iter()
                .take_while(|a| a.utf16.end <= fragment.units)
                .map(|a| MediaAnchor {
                    utf16: units + a.utf16.start..units + a.utf16.end,
                    ..a.clone()
                }),
        );
        let runs = &source.runs[..fragment.run_count];
        let first = runs.partition_point(|run| run.bytes.start < start);
        self.runs.extend(runs[first..].iter().map(|run| TextRun {
            bytes: bytes + run.bytes.start..bytes + run.bytes.end,
            utf16: units + run.utf16.start..units + run.utf16.end,
            ..run.clone()
        }));
    }
}

#[derive(Clone)]
struct Fragment {
    start: (usize, usize),
    source: std::rc::Weak<RefCell<Storage>>,
    bytes: usize,
    units: usize,
}

impl Fragment {
    fn new(value: &TextSnapshot, start: (usize, usize)) -> Self {
        Self {
            start,
            source: Rc::downgrade(&value.data),
            bytes: value.end,
            units: value.units,
        }
    }
}

pub(crate) struct RetainedFragment {
    pub old: (usize, usize),
    pub new: (usize, usize),
    pub bytes: usize,
    pub units: usize,
}

/// Single producer on the UI thread. Start a new buffer to replace a document.
#[derive(Default)]
pub struct TextBuffer(Rc<RefCell<Storage>>);

impl TextBuffer {
    pub fn for_document(identity: &DocumentId) -> Self {
        Self(Rc::new(RefCell::new(Storage {
            identity: identity.clone(),
            ..Default::default()
        })))
    }

    /// Insert a frozen fragment with its original attributes.
    pub fn push_snapshot(&mut self, fragment: &TextSnapshot) {
        if Rc::ptr_eq(&self.0, &fragment.data) {
            let mut copy = Self::default();
            copy.push_snapshot(fragment);
            self.push_snapshot(&copy.snapshot());
            return;
        }
        fragment.materialize();
        let mut data = self.0.borrow_mut();
        data.materialize();
        data.pending = Some(fragment.clone());
        data.last = Some(Fragment::new(fragment, (data.text.len(), data.utf16)));
    }

    /// Extend the most recently inserted fragment from the same producer.
    /// If an intervening write or replacement broke continuity, do nothing.
    pub fn extend_snapshot(&mut self, fragment: &TextSnapshot) -> bool {
        let Some(last) = self.0.borrow().last.clone() else {
            return false;
        };
        if last.start.0 + last.bytes != self.0.borrow().len()
            || last.bytes > fragment.end
            || !last.source.ptr_eq(&Rc::downgrade(&fragment.data))
        {
            return false;
        }
        fragment.materialize();
        let mut data = self.0.borrow_mut();
        if data.pending.is_some() {
            data.pending = Some(fragment.clone());
        } else {
            data.copy_fragment(fragment, last.bytes, last.units);
        }
        data.last = Some(Fragment::new(fragment, last.start));
        true
    }

    /// Set the layout for subsequent runs, starting at a paragraph boundary.
    pub fn set_paragraph(&mut self, layout: Option<Paragraph>) {
        self.0.borrow_mut().paragraph = layout;
    }

    pub fn push(&mut self, text: &str) {
        self.append(text, None);
    }

    pub fn push_styled(&mut self, text: &str, style: TextStyle) {
        self.append(text, Some(style));
    }

    fn append(&mut self, text: &str, style: Option<TextStyle>) {
        if text.is_empty() {
            return;
        }
        let mut data = self.0.borrow_mut();
        data.materialize();
        let byte_start = data.text.len();
        let unit_start = data.utf16;
        data.text.push_str(text);
        data.utf16 += text.encode_utf16().count();
        if let Some(style) = style {
            let bytes = byte_start..data.text.len();
            let utf16 = unit_start..data.utf16;
            let paragraph = data.paragraph;
            data.runs.push(TextRun {
                paragraph,
                bytes,
                utf16,
                style,
            });
        }
    }

    /// Shares the storage and freezes the visible prefix at this instant.
    pub fn snapshot(&self) -> TextSnapshot {
        let data = self.0.borrow();
        TextSnapshot {
            data: self.0.clone(),
            end: data.len(),
            units: data.utf16 + data.pending.as_ref().map_or(0, |p| p.units),
            run_count: data.runs.len() + data.pending.as_ref().map_or(0, |p| p.run_count),
            final_snippets_before: 0,
            from_start: false,
            numbers: None,
        }
    }
}

#[derive(Clone)]
pub struct TextSnapshot {
    data: Rc<RefCell<Storage>>,
    end: usize,
    units: usize,
    run_count: usize,
    pub(crate) final_snippets_before: usize,
    from_start: bool,
    numbers: Option<Rc<LineNumbers>>,
}

/// An entry for one logical line. Empty columns leave room for unnumbered
/// lines, such as section headings. Wrapped continuations have no entry.
#[derive(Debug, PartialEq, Eq)]
pub struct NumberedLine {
    /// Cell position in a paired row, zero for left and one for right.
    pub side: Option<usize>,
    pub utf16: usize,
    pub columns: [Option<usize>; 2],
}

/// A pair of right-aligned columns outside a desktop document's text.
/// Native selection and search address only the original string.
pub struct LineNumbers {
    pub lines: Box<[NumberedLine]>,
    pub style: TextStyle,
    pub column_width: u16,
    /// Logical line indices for centered, unnumbered section labels.
    pub dividers: Box<[usize]>,
    pub look: NumberedLook,
}

impl TextSnapshot {
    /// Attach two number columns, one pair per newline-terminated or final
    /// unterminated line. A trailing newline has no extra entry.
    pub fn with_line_numbers(self, style: TextStyle, columns: &[[Option<usize>; 2]]) -> Self {
        self.with_line_dividers(style, columns, &[])
    }

    /// Like with_line_numbers, with selected unnumbered lines centered
    /// between sections. Dividers must be in ascending document order.
    pub fn with_line_dividers(
        self,
        style: TextStyle,
        columns: &[[Option<usize>; 2]],
        dividers: &[usize],
    ) -> Self {
        self.with_paired_lines(style, columns, dividers, &[])
    }

    /// Place consecutive lines side by side on AppKit. Each index names
    /// the first cell of a non-overlapping pair, in reading order.
    pub fn with_paired_lines(
        mut self,
        style: TextStyle,
        columns: &[[Option<usize>; 2]],
        dividers: &[usize],
        pairs: &[usize],
    ) -> Self {
        assert!(pairs.windows(2).all(|w| w[1].saturating_sub(w[0]) >= 2));
        assert!(pairs.iter().all(|&i| i < columns.len().saturating_sub(1)));
        let mut sides = pairs.iter().flat_map(|&i| [(i, 0), (i + 1, 1)]).peekable();
        assert!(dividers.windows(2).all(|w| w[0] < w[1]));
        assert!(dividers.iter().all(|&i| columns[i] == [None, None]));
        let mut start = 0;
        let mut digits = 1;
        let mut lines = Vec::with_capacity(columns.len());
        for line in self.slice(0).split_inclusive('\n') {
            let pair = columns[lines.len()];
            for number in pair.into_iter().flatten() {
                digits = digits.max(number.checked_ilog10().unwrap_or(0) + 1);
            }
            let side = sides
                .next_if(|&(i, _)| i == lines.len())
                .map(|(_, side)| side);
            lines.push(NumberedLine {
                side,
                utf16: start,
                columns: pair,
            });
            start += line.encode_utf16().count();
        }
        assert_eq!(lines.len(), columns.len(), "one pair per logical line");
        let width = u32::from(style.size) * digits * 2 / 3 + 8;
        self.numbers = Some(Rc::new(LineNumbers {
            lines: lines.into_boxed_slice(),
            dividers: dividers.into(),
            look: NumberedLook::default(),
            style,
            column_width: u16::try_from(width)
                .unwrap_or(u16::MAX / 2)
                .clamp(40, u16::MAX / 2),
        }));
        self
    }

    pub fn line_numbers(&self) -> Option<&Rc<LineNumbers>> {
        self.numbers.as_ref()
    }

    /// Reveal the beginning when this buffer replaces a document, for example
    /// after prepending history. Appends keep the current selection and viewport.
    pub fn start_at_top(mut self, enabled: bool) -> Self {
        self.from_start = enabled;
        self
    }

    #[cfg(any(test, all(target_os = "macos", feature = "native")))]
    pub(crate) fn introduces_fragment(&self, previous: Option<&Self>) -> bool {
        let contains = |snapshot: &Self| {
            snapshot
                .data
                .borrow()
                .last
                .as_ref()
                .is_some_and(|fragment| {
                    fragment.bytes != 0 && fragment.start.0 + fragment.bytes <= snapshot.end
                })
        };
        contains(self) && !previous.is_some_and(|old| self.same_document(old) && contains(old))
    }

    pub(crate) fn retained_fragment(&self, previous: &Self) -> Option<RetainedFragment> {
        let data = self.data.borrow();
        let before = previous.data.borrow();
        let last = data.last.as_ref()?;
        let other = before.last.as_ref()?;
        if last.bytes == 0
            || !last.source.ptr_eq(&other.source)
            || last.start.0 + last.bytes > self.end
            || other.start.0 + other.bytes > previous.end
        {
            return None;
        }
        Some(RetainedFragment {
            old: other.start,
            new: last.start,
            bytes: last.bytes.min(other.bytes),
            units: last.units.min(other.units),
        })
    }

    /// Byte and UTF-16 lengths of an identical final attributed fragment.
    /// The rest of the document may have changed independently.
    pub fn shared_fragment(&self, previous: &Self) -> Option<(usize, usize)> {
        let part = self.retained_fragment(previous)?;
        (part.new.0 + part.bytes == self.end && part.old.0 + part.bytes == previous.end)
            .then_some((part.bytes, part.units))
    }

    /// Translate a UTF-16 range inside an unchanged prefix, embedded fragment
    /// or suffix. Reject selections crossing a rewrite and unrelated documents.
    pub fn remap_utf16(&self, previous: &Self, range: Range<usize>) -> Option<Range<usize>> {
        if !self.same_document(previous) || range.end > previous.units || range.start > range.end {
            return None;
        }
        if self.appended_since(previous).is_some() {
            return Some(range);
        }
        if let Some(body) = self.retained_fragment(previous) {
            if range.start >= body.old.1 && range.end <= body.old.1 + body.units {
                let start = body.new.1 + (range.start - body.old.1);
                return Some(start..start + range.len());
            }
        }
        let shared = self.shared_fragment(previous);
        let skip = shared.map_or(0, |(bytes, _)| bytes);
        let old = previous.range(0..previous.end - skip);
        let new = self.range(0..self.end - skip);
        if self.from_start && self.units > previous.units && new.ends_with(&*old) {
            let shift = self.units - previous.units;
            return Some(range.start + shift..range.end + shift);
        }
        let prefix: usize = old
            .chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf16())
            .sum();
        if range.end <= prefix {
            return Some(range);
        }
        let tail = shared.map_or_else(
            || {
                old.chars()
                    .rev()
                    .zip(new.chars().rev())
                    .take_while(|(a, b)| a == b)
                    .map(|(c, _)| c.len_utf16())
                    .sum()
            },
            |(_, units)| units,
        );
        let start = self.units - tail + range.start.checked_sub(previous.units - tail)?;
        Some(start..start + range.len())
    }

    pub fn identity(&self) -> DocumentId {
        self.data.borrow().identity.clone()
    }

    pub fn same_document(&self, previous: &Self) -> bool {
        Rc::ptr_eq(
            &self.data.borrow().identity.0,
            &previous.data.borrow().identity.0,
        )
    }

    pub fn starts_at_top(&self) -> bool {
        self.from_start
    }

    pub fn text(&self) -> String {
        self.slice(0).to_string()
    }

    pub fn utf16_len(&self) -> usize {
        self.units
    }

    /// The run list is copied for inspection. Native drawing borrows just the new runs.
    pub fn runs(&self) -> Vec<TextRun> {
        self.suffix_runs(0).to_vec()
    }

    /// Byte offset of the newly appended suffix, or None for a replacement.
    pub fn appended_since(&self, previous: &Self) -> Option<usize> {
        let same_gutter = match (&self.numbers, &previous.numbers) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        (same_gutter && Rc::ptr_eq(&self.data, &previous.data) && self.end >= previous.end)
            .then_some(previous.end)
    }

    #[cfg(any(test, all(target_os = "ios", feature = "native")))]
    pub(crate) fn same_text(&self, other: &Self) -> bool {
        self.end == other.end
            && (Rc::ptr_eq(&self.data, &other.data) || *self.slice(0) == *other.slice(0))
    }

    #[cfg(any(test, all(target_os = "ios", feature = "native")))]
    pub(crate) fn matching_prefix(&self, old: &Self) -> (usize, usize) {
        if !self.same_document(old) {
            return (0, 0);
        }
        let new_runs = self.suffix_runs(0);
        let old_runs = old.suffix_runs(0);
        let before = old.slice(0);
        let after = self.slice(0);
        let mut end = (0, 0);
        for (new, old) in new_runs.iter().zip(old_runs.iter()) {
            if new != old || before[end.0..new.bytes.end] != after[end.0..new.bytes.end] {
                break;
            }
            end = (new.bytes.end, new.utf16.end);
        }
        end
    }

    pub(crate) fn suffix_runs(&self, start: usize) -> Ref<'_, [TextRun]> {
        self.runs_in(start..self.end)
    }

    pub(crate) fn runs_in(&self, bytes: Range<usize>) -> Ref<'_, [TextRun]> {
        self.ensure_prefix(bytes.end);
        Ref::map(self.data.borrow(), |data| {
            let runs = &data.runs[..self.run_count.min(data.runs.len())];
            &runs[runs.partition_point(|run| run.bytes.start < bytes.start)
                ..runs.partition_point(|run| run.bytes.start < bytes.end)]
        })
    }

    pub(crate) fn slice(&self, start: usize) -> Ref<'_, str> {
        self.range(start..self.end)
    }

    pub(crate) fn range(&self, bytes: Range<usize>) -> Ref<'_, str> {
        self.ensure_prefix(bytes.end);
        Ref::map(self.data.borrow(), |data| &data.text[bytes])
    }

    fn ensure_prefix(&self, end: usize) {
        assert!(end <= self.end);
        if end > self.data.borrow().text.len() {
            self.materialize();
        }
    }

    fn materialize(&self) {
        if self.data.borrow().pending.is_some() {
            self.data.borrow_mut().materialize();
        }
    }

    #[cfg(any(
        test,
        all(feature = "native", any(target_os = "macos", target_os = "ios"))
    ))]
    pub(crate) fn fragment_at(&self, start: usize) -> Option<(TextSnapshot, usize, usize)> {
        let data = self.data.borrow();
        let prefix = data.text.len();
        if start < prefix || start >= self.end {
            return None;
        }
        Some((data.pending.clone()?, prefix, data.utf16))
    }

    /// Number of UTF-8 bytes visible in this revision.
    pub fn byte_len(&self) -> usize {
        self.end
    }
}

#[cfg(any(test, all(target_os = "ios", feature = "native")))]
pub(crate) fn uncovered<A>(actions: &[TextAction<A>], end: usize) -> Vec<Range<usize>> {
    let mut spans: Vec<_> = actions.iter().map(|a| &a.utf16).collect();
    spans.sort_unstable_by_key(|span| span.start);
    let mut gaps = Vec::new();
    let mut next = 0;
    for span in spans {
        if next < span.start {
            gaps.push(next..span.start);
        }
        next = next.max(span.end);
    }
    if next < end {
        gaps.push(next..end);
    }
    gaps
}

#[test]
fn document_line_numbers_leave_unicode_text_and_selection_offsets_unchanged() {
    let mut buffer = TextBuffer::default();
    buffer.push("🍊\n\nlast");
    let plain = buffer.snapshot();
    let numbered = plain.clone().with_line_numbers(
        TextStyle::default(),
        &[[Some(14), None], [None, None], [None, Some(123456)]],
    );
    let numbers = numbered.line_numbers().expect("gutter");
    assert_eq!(
        numbers.lines.iter().map(|l| l.utf16).collect::<Vec<_>>(),
        [0, 3, 4]
    );
    assert!(numbers.column_width > 40);
    assert_eq!(numbered.text(), plain.text());
    assert_eq!(numbered.remap_utf16(&plain, 0..2), Some(0..2));
    assert_eq!(numbered.appended_since(&plain), None);
    assert_eq!(
        numbered.appended_since(&numbered.clone()),
        Some(plain.byte_len())
    );
    buffer.push("\n");
    let next = buffer.snapshot();
    assert!(next.line_numbers().is_none());
    assert_eq!(next.appended_since(&numbered), None);
}

#[test]
fn document_text_distinguishes_pages_and_frozen_stream_prefixes() {
    let mut buffer = TextBuffer::default();
    buffer.push("Café 🍊");
    let first = buffer.snapshot();
    buffer.push("!");
    let latest = buffer.snapshot();
    assert!(!latest.same_text(&first));
    assert_eq!(latest.appended_since(&first), Some("Café 🍊".len()));
    assert!(first.appended_since(&latest).is_none());
    let mut rebuilt = TextBuffer::default();
    rebuilt.push("Café 🍊");
    assert!(first.same_text(&rebuilt.snapshot()));
    rebuilt.push("?");
    assert!(!latest.same_text(&rebuilt.snapshot()));
}

#[test]
fn text_actions_leave_status_and_error_text_accessible() {
    let spans = [7..10, 2..4, 7..10, 1..5].map(|r| TextAction::new(r, "Action", ()));
    assert_eq!(uncovered(&spans, 17), [0..1, 5..7, 10..17]);
}

#[test]
fn document_revisions_rebase_frozen_fragments_in_both_coordinate_systems() {
    let id = DocumentId::default();
    let mut answer = TextBuffer::default();
    answer.push_styled("é🍊", TextStyle::default());
    let frozen = answer.snapshot();
    answer.push(" later");
    let mut first = TextBuffer::for_document(&id);
    first.push("🍊\n");
    first.push_snapshot(&frozen);
    let first = first.snapshot();
    assert_eq!(first.text(), "🍊\né🍊");
    assert_eq!(first.runs()[0].bytes, 5..11);
    assert_eq!(first.runs()[0].utf16, 3..6);
    let mut next = TextBuffer::for_document(&id);
    next.push_snapshot(&first);
    next.push_snapshot(&next.snapshot());
    let next = next.snapshot();
    assert_eq!(next.text(), first.text().repeat(2));
    assert_eq!(next.runs()[1].utf16, 9..12);
    assert!(next.same_document(&first));
    assert_eq!(next.appended_since(&first), None);
    assert!(!next.same_document(&frozen));
}

#[test]
fn extending_a_frozen_fragment_requires_an_unbroken_prefix() {
    let mut source = TextBuffer::default();
    source.push("🍊");
    let start = source.snapshot();
    let mut left = TextBuffer::default();
    left.push("x");
    left.push_snapshot(&start);
    let old = left.snapshot();
    source.push_styled(" café", TextStyle::default());
    let grown = source.snapshot();
    assert!(left.extend_snapshot(&grown));
    assert!(!left.extend_snapshot(&start));
    assert_eq!(left.snapshot().text(), "x🍊 café");
    assert_eq!(left.snapshot().runs()[0].utf16, 3..8);
    let mut right = TextBuffer::default();
    right.push("new header ");
    right.push_snapshot(&grown);
    assert_eq!(
        right.snapshot().shared_fragment(&left.snapshot()),
        Some((10, 7))
    );
    assert!(right.snapshot().shared_fragment(&old).is_none());
    left.push("!");
    assert!(!left.extend_snapshot(&grown));
    assert!(right.snapshot().shared_fragment(&left.snapshot()).is_none());
}

#[test]
fn document_ranges_move_with_the_answer_and_reject_rewrites() {
    let id = DocumentId::default();
    let version = |s: &str| {
        let mut text = TextBuffer::for_document(&id);
        text.push(s);
        text.snapshot()
    };
    let old = version("Q\nRunning\nlet x = 🍊");
    let new = version("Q\nDone 🍊 now\nlet x = 🍊");
    let end = old.utf16_len();
    let last = new.utf16_len();
    assert_eq!(new.remap_utf16(&old, end - 2..end), Some(last - 2..last));
    assert_eq!(new.remap_utf16(&old, 0..1), Some(0..1));
    assert_eq!(new.remap_utf16(&old, 1..end), None);
    assert_eq!(new.remap_utf16(&old, 0..end + 1), None);
    assert_eq!(
        new.remap_utf16(&TextBuffer::default().snapshot(), 0..0),
        None
    );
}

#[test]
fn text_fragment_selection_tracks_an_answer_between_two_edits() {
    let id = DocumentId::default();
    let compose = |header: &str, answer: &TextSnapshot, footer: &str| {
        let mut buffer = TextBuffer::for_document(&id);
        buffer.push(header);
        buffer.push_snapshot(answer);
        buffer.push(footer);
        buffer.snapshot()
    };
    let mut answer = TextBuffer::default();
    answer.push_styled("é🍊x", TextStyle::default());
    let old = compose("old", &answer.snapshot(), "...");
    answer.push(" tail");
    let new = compose("🍊", &answer.snapshot(), "done");
    assert_eq!(new.remap_utf16(&old, 4..6), Some(3..5));
    assert_eq!(new.remap_utf16(&old, 6..7), Some(5..6));
    assert_eq!(new.remap_utf16(&old, 2..4), None);
    assert_eq!(new.remap_utf16(&old, 6..8), None);
    assert_eq!(new.shared_fragment(&old), None);
    let mut unrelated = TextBuffer::default();
    unrelated.push("é🍊x");
    assert_eq!(
        compose("!", &unrelated.snapshot(), "?").remap_utf16(&old, 4..6),
        None
    );
}

#[test]
fn text_fragment_preparation_skips_headers_tails_and_replacements() {
    let identity = DocumentId::default();
    let mut body = TextBuffer::default();
    body.push("🍊");
    let mut first = TextBuffer::for_document(&identity);
    first.push("header");
    let header = first.snapshot();
    first.push_snapshot(&body.snapshot());
    let initial = first.snapshot();
    assert!(!header.introduces_fragment(None));
    assert!(initial.introduces_fragment(Some(&header)));
    assert!(initial.introduces_fragment(None));
    let mut next = TextBuffer::for_document(&identity);
    next.push("new header");
    next.push_snapshot(&body.snapshot());
    next.push("footer");
    assert!(!next.snapshot().introduces_fragment(Some(&initial)));
    let mut rewrite = TextBuffer::for_document(&identity);
    let mut other = TextBuffer::default();
    other.push("reparsed");
    rewrite.push_snapshot(&other.snapshot());
    assert!(!rewrite.snapshot().introduces_fragment(Some(&initial)));
    let mut new_document = TextBuffer::default();
    new_document.push_snapshot(&other.snapshot());
    assert!(new_document.snapshot().introduces_fragment(Some(&initial)));
}

#[test]
fn text_activity_changes_keep_frozen_answer_storage_shared() {
    let mut body = TextBuffer::default();
    body.push_styled(&"résumé 🍊\n".repeat(10_000), TextStyle::default());
    let id = DocumentId::default();
    let compose = |header: &str| {
        let mut buffer = TextBuffer::for_document(&id);
        buffer.push_styled(header, TextStyle::default());
        buffer.push_snapshot(&body.snapshot());
        buffer.snapshot()
    };
    let old = compose("Running\n");
    let new = compose("Ran\n");
    assert_eq!(new.remap_utf16(&old, 15..17), Some(11..13));
    assert_eq!(new.data.borrow().text.len(), 4);
    assert_eq!(old.data.borrow().text, "Running\n");
    assert_eq!(new.data.borrow().runs.len(), 1);
    body.push("later");
    assert_eq!(new.runs()[1].utf16, 4..100_004);
    assert_eq!(new.text(), format!("Ran\n{}", "résumé 🍊\n".repeat(10_000)));
}

#[test]
fn text_fragment_append_rebases_without_flattening_and_has_no_cycle() {
    let mut answer = TextBuffer::default();
    answer.push("before");
    let mut transcript = TextBuffer::default();
    transcript.push("🍊\n");
    transcript.push_snapshot(&answer.snapshot());
    let old = transcript.snapshot();
    answer.push_styled("café", TextStyle::default());
    assert!(transcript.extend_snapshot(&answer.snapshot()));
    let new = transcript.snapshot();
    let start = new.appended_since(&old).unwrap();
    let (tail, bytes, units) = new.fragment_at(start).unwrap();
    assert_eq!(&*tail.slice(start - bytes), "café");
    let run = tail.suffix_runs(start - bytes)[0].clone();
    assert_eq!(run.utf16.start + units, old.utf16_len());
    assert_eq!(new.data.borrow().text.len(), "🍊\n".len());
    assert_eq!(old.byte_len(), start);
    drop(tail);

    let weak = Rc::downgrade(&transcript.0);
    answer.push_snapshot(&new);
    assert_eq!(answer.snapshot().text(), "beforecafé🍊\nbeforecafé");
    assert_eq!(old.text(), "🍊\nbefore");
    drop((answer, transcript, new, old));
    assert!(weak.upgrade().is_none());
}

#[test]
fn document_replacement_keeps_only_identical_runs_and_gaps() {
    let id = DocumentId::default();
    let render = |gap: &str, underline: bool| {
        let mut text = TextBuffer::for_document(&id);
        text.push_styled("🍊", TextStyle::default());
        text.push(gap);
        let style = TextStyle {
            underline,
            ..Default::default()
        };
        text.push_styled("reply", style);
        text.snapshot()
    };
    let old = render("a", false);
    assert_eq!(render("b", false).matching_prefix(&old), (4, 2));
    assert_eq!(render("a", true).matching_prefix(&old), (4, 2));
    assert_eq!(render("a", false).matching_prefix(&old), (10, 8));
}
