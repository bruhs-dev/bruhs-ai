//! Encode external records for the textual boundary between Bruhs and an agent.
//! Permissions are decided independently by the host.
use std::fmt::Write as _;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory as _};

fn quote(ch: char) -> bool {
    match ch {
        '\u{200c}' | '\u{200d}' => false,
        '@' | '/' | '<' | '>' | '#' | '!' | '`' | '＠' | '／' | '﹫' | '⟦' | '⟧' => true,
        _ if ch.is_ascii() => ch == '$' || ch.is_ascii_control(),
        _ => matches!(
            ch.general_category(),
            GeneralCategory::CurrencySymbol
                | GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
        ),
    }
}

/// Escape syntax interpreted by the composer or provider in compact JSON.
/// JSON decoding restores every original string, including object keys.
pub fn escape_json(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for ch in json.chars() {
        if quote(ch) {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                write!(out, "\\u{unit:04x}").expect("writing to a String");
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn excerpt(text: &str, limit: usize) -> &str {
    let mut left = limit;
    for (start, ch) in text.char_indices() {
        let cost = if quote(ch) {
            6 * ch.len_utf16()
        } else if matches!(ch, '"' | '\\') {
            2
        } else {
            ch.len_utf16()
        };
        let Some(next) = left.checked_sub(cost) else {
            return &text[..start];
        };
        left = next;
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn prompt_data_round_trips_without_exposing_composer_syntax() {
        let data = json!({"@notes": "€skill $tool /run <tag> ＃ 中文 فارسی 👩‍🏫 \u{2066}line\u{0085}\u{2028}\u{2069} \\u0040"});
        let escaped = escape_json(&data.to_string());
        assert_eq!(serde_json::from_str::<Value>(&escaped).unwrap(), data);
        assert!(!escaped.contains([
            '@', '€', '$', '/', '<', '>', '\u{2066}', '\u{2069}', '\u{0085}', '\u{2028}'
        ]));
        assert!(escaped.contains("中文 فارسی 👩‍🏫"));
    }
}
