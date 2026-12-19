/// The existing lowercase-substring semantics, including contextual Unicode casing.
// Keep the ASCII flags at their pre-fragment offsets; native scan controls
// measure this layout alongside the Unicode rejection path.
#[repr(C)]
pub struct LowercaseQuery {
    text: String,
    ascii: bool,
    has_i: bool,
    has_k: bool,
    ascii_sources: bool,
    ascii_fragment: std::ops::Range<u16>,
}

impl LowercaseQuery {
    pub fn matcher(&self) -> Matcher<'_> {
        Matcher {
            query: self,
            normalized: String::new(),
        }
    }
    pub fn new(query: &str) -> Self {
        let text = query.to_lowercase();
        let ascii = text.is_ascii();
        let ascii_fragment = if ascii {
            0..0
        } else {
            Self::ascii_fragment_range(&text)
        };
        let probe = if ascii {
            &text
        } else {
            &text[usize::from(ascii_fragment.start)..usize::from(ascii_fragment.end)]
        };
        let has_i = probe.contains('i');
        let has_k = probe.contains('k');
        Self {
            ascii,
            has_i,
            has_k,
            ascii_sources: ascii && (has_i || has_k),
            ascii_fragment,
            text,
        }
    }

    fn ascii_fragment_range(text: &str) -> std::ops::Range<u16> {
        text.split(|ch: char| !ch.is_ascii())
            .max_by_key(|fragment| fragment.len())
            .filter(|fragment| !fragment.is_empty())
            .and_then(|fragment| {
                let start = text.find(fragment)?;
                let end = start.checked_add(fragment.len())?;
                Some(u16::try_from(start).ok()?..u16::try_from(end).ok()?)
            })
            // Public query bounds fit this compact span. Larger internal queries
            // keep the original path if their optional span cannot be represented.
            .unwrap_or(0..0)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn matches_fields_with(&self, fields: &[&str], output: &mut String) -> bool {
        if self.is_empty() {
            return true;
        }
        // Choose once for the list instead of testing query flags for each field.
        if self.ascii_sources {
            fields
                .iter()
                .any(|field| self.matches_ascii_sources(field, output))
        } else if self.ascii {
            fields.iter().any(|field| self.matches_ascii(field))
        } else {
            fields
                .iter()
                .any(|field| !field.is_ascii() && self.matches_unicode(field))
        }
    }

    // Paired release prototypes require inlining here to retain ASCII throughput.
    #[inline(always)]
    fn matches_with(&self, field: &str, output: &mut String) -> bool {
        if self.is_empty() {
            return true;
        }
        if self.ascii_sources {
            self.matches_ascii_sources(field, output)
        } else if self.ascii {
            self.matches_ascii(field)
        } else {
            !field.is_ascii() && self.matches_unicode(field)
        }
    }

    #[inline(always)]
    fn matches_ascii_sources(&self, field: &str, output: &mut String) -> bool {
        // The mapping test below guards this bound on ASCII match lengths.
        if field.len() < self.text.len() {
            return false;
        }
        let unicode = !field.is_ascii();
        // The test below checks these ASCII-producing sources against all of std's mappings.
        let dotted_i = unicode && self.has_i && field.contains('İ');
        let kelvin = unicode && self.has_k && field.contains('K');
        // A relevant Unicode source already proves a one-byte needle is present.
        if self.text.len() == 1 && (dotted_i || kelvin) {
            return true;
        }
        if dotted_i || kelvin {
            Self::normalize_ascii_sources(field, output);
            self.matches_ascii(output)
        } else {
            self.matches_ascii(field)
        }
    }

    #[inline(never)]
    fn matches_unicode(&self, field: &str) -> bool {
        if !self.ascii_fragment.is_empty() {
            let fragment = &self.text
                [usize::from(self.ascii_fragment.start)..usize::from(self.ascii_fragment.end)];
            // A whole-query match requires its ASCII fragment. Relevant Unicode
            // sources defer to std instead of allocating a normalized probe.
            let ambiguous =
                (self.has_i && field.contains('İ')) || (self.has_k && field.contains('K'));
            if !ambiguous && !field.contains(fragment) && !Self::matches_ascii_text(field, fragment)
            {
                return false;
            }
        }
        field.to_lowercase().contains(&self.text)
    }

    #[inline(always)]
    fn matches_ascii(&self, field: &str) -> bool {
        Self::matches_ascii_text(field, &self.text)
    }

    #[inline(always)]
    fn matches_ascii_text(field: &str, text: &str) -> bool {
        let needle = text.as_bytes();
        let hay = field.as_bytes();
        let Some(last_start) = hay.len().checked_sub(needle.len()) else {
            return false;
        };
        let mut previous_end = 0;
        for start in memchr::memchr2_iter(
            needle[0],
            needle[0].to_ascii_uppercase(),
            &hay[..=last_start],
        ) {
            let end = start + needle.len();
            if hay[start..end].eq_ignore_ascii_case(needle) {
                return true;
            }
            // Overlapping failed windows could repeatedly compare the same bytes.
            // Resume the built-in search after the candidate just ruled out.
            // An ASCII candidate and start + 1 are UTF-8 boundaries.
            if start < previous_end {
                return Self::matches_ascii_overlap(&field[start + 1..], text);
            }
            previous_end = end;
        }
        false
    }

    // Keep the overlapping-window fallback out of ordinary scan prologues.
    #[inline(never)]
    fn matches_ascii_overlap(field: &str, text: &str) -> bool {
        field.to_ascii_lowercase().contains(text)
    }

    // Other Unicode casing cannot change containment of an ASCII needle.
    #[inline(never)]
    fn normalize_ascii_sources(field: &str, output: &mut String) {
        let bytes = field.as_bytes();
        let dotted = "İ".as_bytes();
        let kelvin = "K".as_bytes();
        // Reuse capacity only within this matcher; later fields must overwrite
        // every previous byte before the normalized text is searched.
        output.clear();
        output.reserve(field.len());
        let mut copied = 0;
        // Search final bytes, then verify the complete UTF-8 encodings.
        for end in memchr::memchr2_iter(dotted[1], kelvin[2], bytes) {
            let (start, replacement) = if end >= 1 && &bytes[end - 1..=end] == dotted {
                (end - 1, "i\u{307}")
            } else if end >= 2 && &bytes[end - 2..=end] == kelvin {
                (end - 2, "k")
            } else {
                continue;
            };
            debug_assert!(field.is_char_boundary(start) && field.is_char_boundary(end + 1));
            output.push_str(&field[copied..start]);
            output.push_str(replacement);
            copied = end + 1;
        }
        output.push_str(&field[copied..]);
    }
}

/// Scratch belongs to one read call and is released with its matcher.
/// Keeping it separate preserves the immutable query layout.
pub struct Matcher<'q> {
    query: &'q LowercaseQuery,
    normalized: String,
}
impl Matcher<'_> {
    // Preserve the direct matcher's inline boundary through this mutable facade.
    #[inline(always)]
    pub fn matches(&mut self, field: &str) -> bool {
        self.query.matches_with(field, &mut self.normalized)
    }
    pub fn matches_fields(&mut self, fields: &[&str]) -> bool {
        self.query.matches_fields_with(fields, &mut self.normalized)
    }
}

#[cfg(test)]
mod tests;
