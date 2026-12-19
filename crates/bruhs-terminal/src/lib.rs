//! Shared terminal protocols and read-only projections of an already parsed PTY.
pub mod input;
use alacritty_terminal::{
    event::EventListener,
    grid::Dimensions,
    term::{cell::Flags, Term},
};

/// Only the viewport. Keep blank rows and combining marks, omit hidden
/// characters, scrollback outside the viewport, hyperlinks and OSC payloads.
pub fn visible_text<T: EventListener>(term: &Term<T>, limit: usize) -> Option<String> {
    if term.screen_lines().checked_mul(term.columns())? > limit {
        return None;
    }
    let content = term.renderable_content();
    let offset = i32::try_from(content.display_offset).ok()?;
    let mut rows = vec![String::new(); term.screen_lines()];
    let mut remaining = limit.checked_sub(rows.len().saturating_sub(1))?;
    for indexed in content.display_iter {
        let cell = indexed.cell;
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let row = usize::try_from(indexed.point.line.0.checked_add(offset)?).ok()?;
        let line = rows.get_mut(row)?;
        let start = line.len();
        if cell.flags.contains(Flags::HIDDEN) || cell.c.is_control() {
            line.push(' ');
            if cell.flags.contains(Flags::WIDE_CHAR) {
                line.push(' ');
            }
        } else {
            line.push(cell.c);
            for ch in cell.zerowidth().unwrap_or_default() {
                if line.len() - start >= remaining {
                    return None;
                }
                if !ch.is_control() {
                    line.push(*ch);
                }
            }
        }
        remaining = remaining.checked_sub(line.len() - start)?;
    }
    for line in &mut rows {
        line.truncate(line.trim_end_matches(' ').len());
    }
    Some(rows.join("\n"))
}

#[cfg(test)]
mod tests;
