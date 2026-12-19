use super::HoverReveal;
use std::ops::Range;

/// The text a copy of `selection` puts on the clipboard: the selection
/// without the reveals' shown text and the line break that opens a shown
/// line. `None` when the selection holds no shown text, so the host copies
/// as usual. Offsets count UTF-16 units.
pub fn copied_without_reveals(
    text: &str,
    selection: Range<usize>,
    reveals: &[HoverReveal],
) -> Option<String> {
    let mut units = Vec::with_capacity(text.len());
    let mut at = 0;
    for ch in text.chars() {
        units.push((at, ch));
        at += ch.len_utf16();
    }
    let breaks = |at: usize| {
        units
            .binary_search_by_key(&at, |&(unit, _)| unit)
            .is_ok_and(|i| units[i].1 == '\n')
    };
    let mut hidden: Vec<Range<usize>> = reveals
        .iter()
        .filter(|r| !r.shown.is_empty())
        .map(|r| {
            let start = r
                .shown
                .start
                .checked_sub(1)
                .filter(|&before| breaks(before))
                .unwrap_or(r.shown.start);
            start..r.shown.end
        })
        .collect();
    hidden.sort_unstable_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(hidden.len());
    for range in hidden {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    if !merged
        .iter()
        .any(|range| range.start.max(selection.start) < range.end.min(selection.end))
    {
        return None;
    }
    let first = units.partition_point(|&(unit, _)| unit < selection.start);
    let mut ranges = merged.iter().peekable();
    let mut copied = String::new();
    for &(unit, ch) in &units[first..] {
        if unit >= selection.end {
            break;
        }
        while ranges.next_if(|range| range.end <= unit).is_some() {}
        if !ranges.peek().is_some_and(|range| range.start <= unit) {
            copied.push(ch);
        }
    }
    Some(copied)
}
