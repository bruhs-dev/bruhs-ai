//! Fenced Markdown metadata and syntax colors shared by the editor and its language menu.
use super::{language::language, markdown::MarkdownEdit};
#[cfg(feature = "gpui")]
use crate::theme;
use bruhs_models::syntax::{self, TokenKind};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fence {
    pub header: Range<usize>,
    pub tag: Range<usize>,
    pub body: Range<usize>,
    pub closing: Range<usize>,
}

/// Larger drafts keep the single block chooser to bound native controls.
pub const MAX_INLINE_HEADERS: usize = 64;

/// Discover fenced code blocks without laying out the full Markdown projection.
pub fn blocks(source: &str) -> impl Iterator<Item = Fence> + '_ {
    use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    Parser::new_ext(source, options)
        .into_offset_iter()
        .filter_map(move |(event, range)| {
            if matches!(
                event,
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_)))
            ) {
                Fence::parse(source, range)
            } else {
                None
            }
        })
}

impl Fence {
    pub fn parse(source: &str, range: Range<usize>) -> Option<Self> {
        let raw = &source[range.clone()];
        let (first, _) = raw.split_once('\n')?;
        let marker = first.as_bytes().first().copied()?;
        if !matches!(marker, b'`' | b'~') {
            return None;
        }
        let width = first.bytes().take_while(|b| *b == marker).count();
        let info = &first[width..];
        let trimmed = info.trim_start();
        let tag_start = range.start + first.len() - trimmed.len();
        let tag_len = trimmed.split_whitespace().next().map_or(0, str::len);
        let header_end = range.start + first.len();
        let end = raw.trim_end_matches(['\r', '\n']);
        let last = end.rsplit('\n').next()?;
        let mut closing = range.end..range.end;
        let quoted = source[..range.start]
            .rsplit('\n')
            .next()
            .is_some_and(|prefix| prefix.contains('>'));
        let line = if quoted {
            last.trim_start_matches([' ', '\t', '>'])
        } else {
            last.trim_start()
        };
        let delimiter = line.trim_end();
        if end.len() > first.len()
            && delimiter.len() >= width
            && delimiter.bytes().all(|b| b == marker)
        {
            closing = range.start + end.len() - last.len()..range.end;
        }
        Some(Self {
            header: range.start..header_end,
            tag: tag_start..tag_start + tag_len,
            body: header_end + 1..closing.start,
            closing,
        })
    }
}

impl Fence {
    pub fn language_edit<'a>(&self, source: &'a str, value: &'a str) -> (Range<usize>, &'a str) {
        let current = &source[self.tag.clone()];
        if language(current).is_some_and(|l| l.id == value) {
            return (self.tag.clone(), current);
        }
        if value.is_empty() {
            if source[self.tag.end..self.header.end].trim().is_empty() {
                let marker_len = opening_marker(&source[self.header.clone()]).map_or(0, str::len);
                return (self.header.start + marker_len..self.header.end, "");
            }
            // Keep a plain-text identifier so the remaining metadata stays metadata.
            return (self.tag.clone(), "text");
        }
        (self.tag.clone(), value)
    }

    fn content_end(&self, source: &str) -> usize {
        self.body.end
            - usize::from(!self.closing.is_empty() && source[self.body.clone()].ends_with('\n'))
    }
    pub fn covers(&self, source: &str, selection: &Range<usize>) -> bool {
        self.body.start <= selection.start && selection.end <= self.content_end(source)
    }
}

pub fn newline(source: &str, selection: Range<usize>, fences: &[Fence]) -> Option<MarkdownEdit> {
    let at = selection.start;
    let line_start = source[..at].rfind('\n').map_or(0, |p| p + 1);
    let before = &source[line_start..at];
    if let Some(fence) = fences.iter().find(|f| f.covers(source, &selection)) {
        let end = fence.content_end(source);
        let content = &source[fence.body.start..end];
        // Two empty lines followed by Enter return to a paragraph after the block.
        if selection.is_empty() && at == end {
            if let Some((earlier, last)) = content.rsplit_once('\n') {
                if let Some((kept, previous)) = earlier.rsplit_once('\n') {
                    if last.trim().is_empty() && previous.trim().is_empty() {
                        let cut = fence.body.start + kept.len();
                        let closing = if fence.closing.is_empty() {
                            opening_marker(&source[fence.header.clone()])?
                        } else {
                            source[fence.closing.clone()].trim_end_matches('\n')
                        };
                        let separator = if kept.is_empty() { "" } else { "\n" };
                        let text = format!("{separator}{closing}\n");
                        let caret = cut + text.len();
                        return Some(MarkdownEdit::insert(cut..fence.closing.end, text, caret));
                    }
                }
            }
        }
        let indent = &before[..before.len() - before.trim_start_matches([' ', '\t']).len()];
        let mut text = format!("\n{indent}");
        let caret = at + text.len();
        if fence.body.is_empty() && !fence.closing.is_empty() {
            text.push('\n');
        }
        return Some(MarkdownEdit::insert(selection, text, caret));
    }
    if !selection.is_empty() || (!source[at..].is_empty() && !source[at..].starts_with('\n')) {
        return None;
    }
    if let Some(fence) = fences
        .iter()
        .find(|f| f.closing.start == line_start && !f.closing.is_empty())
    {
        // Typing a closing delimiter inside an already closed block leaves its
        // original closer directly underneath the newly typed line.
        let tail = &source[at..];
        if let Some(after) = tail.strip_prefix('\n') {
            let next = after.lines().next().unwrap_or("");
            let marker = opening_marker(&source[fence.header.clone()])?;
            if next.trim_end() == marker {
                let end = at + 1 + next.len();
                let replacement = if source[end..].starts_with('\n') {
                    ""
                } else {
                    "\n"
                };
                return Some(MarkdownEdit::insert(at..end, replacement.into(), at + 1));
            }
            return Some(MarkdownEdit::insert(at..at, String::new(), at + 1));
        }
        return Some(MarkdownEdit::insert(at..at, "\n".into(), at + 1));
    }
    let marker = opening_marker(before)?;
    if marker.starts_with('`') && before[marker.len()..].contains('`') {
        return None;
    }
    Some(MarkdownEdit::insert(at..at, format!("\n{marker}"), at + 1))
}

fn opening_marker(line: &str) -> Option<&str> {
    let first = line.as_bytes().first().copied()?;
    if !matches!(first, b'`' | b'~') {
        return None;
    }
    let count = line.bytes().take_while(|b| *b == first).count();
    (count >= 3).then(|| &line[..count])
}

pub fn indent(
    source: &str,
    selection: Range<usize>,
    fences: &[Fence],
    outdent: bool,
) -> Option<MarkdownEdit> {
    let fence = fences.iter().find(|f| f.covers(source, &selection))?;
    if selection.is_empty() && !outdent {
        let text = if fence.body.is_empty() && !fence.closing.is_empty() {
            "  \n"
        } else {
            "  "
        };
        return Some(MarkdownEdit::insert(
            selection.clone(),
            text.into(),
            selection.start + 2,
        ));
    }
    let start = source[..selection.start].rfind('\n').map_or(0, |p| p + 1);
    let last = selection
        .end
        .saturating_sub(usize::from(!selection.is_empty()))
        .max(start);
    let end = source.as_bytes()[last..]
        .iter()
        .position(|b| *b == b'\n')
        .map_or(source.len(), |i| last + i)
        .min(fence.content_end(source));
    let mut text = String::new();
    let mut shifts = Vec::new();
    let mut pos = start;
    for (i, line) in source[start..end].split('\n').enumerate() {
        if i > 0 {
            text.push('\n');
        }
        let remove = if outdent {
            if line.starts_with("  ") {
                2
            } else {
                usize::from(line.starts_with([' ', '\t']))
            }
        } else {
            0
        };
        let added = if !outdent && !line.is_empty() {
            text.push_str("  ");
            2
        } else {
            0
        };
        text.push_str(&line[remove..]);
        shifts.push((pos, remove, added));
        pos += line.len() + 1;
    }
    let shift = |offset: usize| {
        shifts
            .iter()
            .filter(|(at, _, _)| *at <= offset)
            .fold(offset, |value, (at, remove, add)| {
                value + add - remove.min(&(offset - at))
            })
    };
    Some(MarkdownEdit {
        range: start..end,
        text,
        selection: shift(selection.start)..shift(selection.end),
    })
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum TokenColor {
    Comment,
    String,
    Keyword,
    Constant,
    Name,
    Type,
}
#[cfg(feature = "gpui")]
impl TokenColor {
    pub fn color(self) -> gpui::Hsla {
        match self {
            Self::Comment => theme::rambutan_500(),
            Self::String => theme::pandan_400(),
            Self::Keyword => theme::mangosteen_400(),
            Self::Constant => theme::persimmon_400(),
            Self::Name => theme::blueberry_400(),
            Self::Type => theme::durian_400(),
        }
    }
}

impl From<TokenKind> for TokenColor {
    fn from(kind: TokenKind) -> Self {
        match kind {
            TokenKind::Comment => Self::Comment,
            TokenKind::String => Self::String,
            TokenKind::Keyword => Self::Keyword,
            TokenKind::Constant => Self::Constant,
            TokenKind::Name => Self::Name,
            TokenKind::Type => Self::Type,
        }
    }
}

pub type Token = (Range<usize>, TokenColor);

/// Run on the background executor. Each block starts its own scanner state,
/// preserving multiline strings and comments without leaking into the next fence.
pub fn highlight(source: &str, fences: &[Fence]) -> Vec<Token> {
    let mut raw = Vec::new();
    for fence in fences {
        let tag = &source[fence.tag.clone()];
        let Some(lang) = language(tag) else {
            continue;
        };
        if lang.id.is_empty() || fence.body.is_empty() {
            continue;
        }
        syntax::highlight_code(
            lang.id,
            &source[fence.body.clone()],
            fence.body.start,
            &mut raw,
        );
    }
    raw.into_iter()
        .map(|(range, kind)| (range, TokenColor::from(kind)))
        .collect()
}

#[cfg(test)]
mod tests;
