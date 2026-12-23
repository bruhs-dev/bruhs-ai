//! Small string helpers.

/// Whether a trimmed project icon consists of one portable emoji or symbol.
pub fn project_symbol(value: &str) -> bool {
    use unicode_segmentation::UnicodeSegmentation;
    value.len() <= 64 && value.graphemes(true).count() == 1 && !value.chars().any(char::is_control)
}

/// Up to two initials from the checkout folder, independent of its display name.
pub fn project_initials(path: &str, display_name: &str) -> String {
    use unicode_segmentation::UnicodeSegmentation;

    let folder = path
        .rsplit(|ch| ch == '/' || (ch == '\\' && !path.starts_with('/')))
        .find(|part| !part.is_empty())
        .unwrap_or(display_name);
    let mut glyphs = folder.graphemes(true);
    let is_letter = |glyph: &&str| glyph.chars().any(char::is_alphanumeric);
    let Some(first) = glyphs.find(is_letter) else {
        return "PR".to_owned();
    };
    let second_letter = glyphs.clone().next().filter(is_letter);
    let next_word = glyphs.skip_while(is_letter).find(is_letter);
    let mut initials = first.to_owned();
    if let Some(second) = next_word.or(second_letter) {
        initials.push_str(second);
    }
    initials.to_uppercase().graphemes(true).take(2).collect()
}

/// Cut `s` to at most `max` bytes without splitting a UTF-8 sequence.
/// Moved from bruhs-core `git.rs`.
pub fn truncate_utf8(s: &mut String, max: usize) {
    if s.len() <= max {
        return;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
}

/// A thread title as shown: inline-code backticks dropped when they come in
/// pairs (titles are often a first prompt such as "Fix `parse` in
/// `lib.rs`"), or when the title was cut short ("…") through a pair. Any
/// other odd backtick count is left alone, since one may be literal.
pub fn plain_title(title: &str) -> std::borrow::Cow<'_, str> {
    let ticks = title.matches('`').count();
    if ticks == 0 || (ticks % 2 == 1 && !title.ends_with('…')) {
        return std::borrow::Cow::Borrowed(title);
    }
    std::borrow::Cow::Owned(title.replace('`', ""))
}

/// A thread rename, trimmed; `None` keeps the old title (a blank or
/// unchanged draft). Moved from the web's `chat_header.rs` for desktop.
pub fn resolve_rename(draft: &str, original: &str) -> Option<String> {
    let trimmed = draft.trim();
    if trimmed.is_empty() || trimmed == original {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Older desktop turns copied their terminal error into the assistant's text.
pub fn is_legacy_agent_error_text(text: &str, error: Option<&str>) -> bool {
    error.is_some_and(|error| text.strip_prefix("Agent error: ") == Some(error))
}

/// `raw` as one percent-encoded URL component: unreserved characters
/// (letters, digits, `-`, `_`, `.`, `~`) as they are, every other byte as
/// `%XX`. Both apps build path and query segments with it.
pub fn url_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests;
