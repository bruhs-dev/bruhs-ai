//! Preferred spellings for composer dictation. Project entries take precedence.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceDictionary(pub BTreeMap<String, Vec<String>>);

impl VoiceDictionary {
    pub fn add(&mut self, input: &str, alias_for: Option<&str>) -> Result<(), String> {
        let words: Vec<_> = input
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .collect();
        if words.is_empty() {
            return Err("Enter a word or phrase.".into());
        }
        if words
            .iter()
            .any(|v| v.chars().count() > 50 || v.chars().any(char::is_control))
        {
            return Err("Each entry must be a single line of up to 50 characters.".into());
        }
        let mut next = self.clone();
        if let Some(term) = alias_for {
            let aliases = next
                .0
                .get_mut(term)
                .ok_or("Choose a dictionary entry first.")?;
            for alias in words {
                if !aliases.iter().any(|word| word.eq_ignore_ascii_case(alias))
                    && !term.eq_ignore_ascii_case(alias)
                {
                    aliases.push(alias.into());
                }
            }
            if aliases.len() > 8 {
                return Err("Each word can have up to eight aliases.".into());
            }
        } else {
            for term in words {
                next.0.entry(term.into()).or_default();
            }
            if next.0.len() > 100 {
                return Err("A dictionary can contain up to 100 entries.".into());
            }
        }
        *self = next;
        Ok(())
    }

    /// Highest-priority scope first. Aliases reserve spellings but never leave as hints.
    pub fn preferred_terms(scopes: &[&Self], hints: &[&str]) -> Vec<String> {
        use std::collections::HashSet;
        use unicode_normalization::UnicodeNormalization as _;
        let key = |s: &str| s.trim().nfc().collect::<String>().to_lowercase();
        let known: HashSet<_> = scopes
            .iter()
            .flat_map(|scope| &scope.0)
            .flat_map(|(term, aliases)| std::iter::once(term).chain(aliases))
            .map(|word| key(word))
            .collect();
        let mut used = HashSet::new();
        let mut terms = Vec::new();
        for hint in hints {
            let term = hint.split_whitespace().collect::<Vec<_>>().join(" ");
            let id = key(&term);
            if !term.is_empty()
                && term.encode_utf16().count() <= 50
                && !known.contains(&id)
                && used.insert(id)
            {
                terms.push(term);
            }
        }
        for scope in scopes {
            for (term, aliases) in &scope.0 {
                if used.insert(key(term)) {
                    terms.push(term.clone());
                    used.extend(aliases.iter().map(|alias| key(alias)));
                }
            }
        }
        terms.truncate(100);
        terms
    }

    pub fn apply(&self, project: Option<&Self>, text: &str) -> String {
        Self::apply_scopes(std::iter::once(self).chain(project), text)
    }
    pub fn apply_scopes<'a>(scopes: impl IntoIterator<Item = &'a Self>, text: &str) -> String {
        let mut spellings = BTreeMap::new();
        for dictionary in scopes {
            for (term, aliases) in &dictionary.0 {
                for spelling in aliases.iter().chain(std::iter::once(term)) {
                    if !spelling.is_empty() {
                        spellings.insert(spelling.to_lowercase(), term.as_str());
                    }
                }
            }
        }
        if spellings.is_empty() {
            return text.to_owned();
        }
        // Index spellings by their first lowercased character so each word
        // boundary checks only candidates sharing that leading character.
        let mut ascii_buckets: [Vec<(&str, &str, bool)>; 128] = std::array::from_fn(|_| Vec::new());
        let mut unicode_buckets: BTreeMap<char, Vec<(&str, &str, bool)>> = BTreeMap::new();
        for (spelling, &term) in &spellings {
            let s = spelling.as_str();
            let Some(first) = s.chars().next() else {
                continue;
            };
            let entry = (s, term, s.is_ascii());
            if let Ok(byte) = u8::try_from(first) {
                if byte < 128 {
                    ascii_buckets[usize::from(byte)].push(entry);
                } else {
                    unicode_buckets.entry(first).or_default().push(entry);
                }
            } else {
                unicode_buckets.entry(first).or_default().push(entry);
            }
        }
        for bucket in &mut ascii_buckets {
            bucket.sort_by_key(|(s, _, _)| std::cmp::Reverse(s.len()));
        }
        for bucket in unicode_buckets.values_mut() {
            bucket.sort_by_key(|(s, _, _)| std::cmp::Reverse(s.len()));
        }
        let mut out = String::with_capacity(text.len());
        let mut pos = 0usize;
        let mut prev_is_word = false;
        while pos < text.len() {
            let Some(ch) = text[pos..].chars().next() else {
                break;
            };
            if !prev_is_word {
                let first_lower = if ch.is_ascii() {
                    Some(ch.to_ascii_lowercase())
                } else {
                    ch.to_lowercase().next()
                };
                let candidates = first_lower.and_then(|first| {
                    if let Ok(byte) = u8::try_from(first) {
                        if byte < 128 {
                            let bucket = &ascii_buckets[usize::from(byte)];
                            return (!bucket.is_empty()).then_some(bucket.as_slice());
                        }
                    }
                    unicode_buckets.get(&first).map(Vec::as_slice)
                });
                let mut matched = None;
                if let Some(bucket) = candidates {
                    let rest = &text[pos..];
                    let rest_bytes = rest.as_bytes();
                    for &(needle, replacement, needle_ascii) in bucket {
                        let len = if needle_ascii
                            && rest_bytes.len() >= needle.len()
                            && rest_bytes[..needle.len()].is_ascii()
                        {
                            rest_bytes[..needle.len()]
                                .eq_ignore_ascii_case(needle.as_bytes())
                                .then_some(needle.len())
                        } else {
                            match_ci_prefix(rest, needle)
                        };
                        if let Some(len) = len {
                            let end = pos + len;
                            if !text[end..].chars().next().is_some_and(is_word_char) {
                                matched = Some((end, replacement));
                                break;
                            }
                        }
                    }
                }
                if let Some((end, replacement)) = matched {
                    out.push_str(replacement);
                    prev_is_word = text[pos..end].chars().next_back().is_some_and(is_word_char);
                    pos = end;
                    continue;
                }
            }
            out.push(ch);
            prev_is_word = is_word_char(ch);
            pos += ch.len_utf8();
        }
        out
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// If `text` begins with `needle_lower` (compared case-insensitively on Unicode
/// scalar values), return the matched byte length in `text`.
fn match_ci_prefix(text: &str, needle_lower: &str) -> Option<usize> {
    let mut target = needle_lower.chars();
    let mut next_target = target.next()?;
    for (idx, ch) in text.char_indices() {
        let mut lcs = ch.to_lowercase();
        while let Some(lc) = lcs.next() {
            if lc != next_target {
                return None;
            }
            match target.next() {
                Some(n) => next_target = n,
                None => {
                    // Ensure the lowercased expansion of `ch` has no extra trailing chars.
                    return lcs.next().is_none().then_some(idx + ch.len_utf8());
                }
            }
        }
    }
    None
}

fn match_cue(rest: &str, cue_words: &[String], prev_is_word: bool) -> Option<usize> {
    let first = cue_words.first()?;
    let first_starts_word = first.chars().next().is_some_and(is_word_char);
    if first_starts_word && prev_is_word {
        return None;
    }
    let mut pos = match_ci_prefix(rest, first)?;
    for word in &cue_words[1..] {
        let mut ws_len = 0usize;
        for ch in rest[pos..].chars() {
            if ch.is_whitespace() {
                ws_len += ch.len_utf8();
            } else {
                break;
            }
        }
        if ws_len == 0 {
            return None;
        }
        pos += ws_len;
        let len = match_ci_prefix(&rest[pos..], word)?;
        pos += len;
    }
    let last_ends_word = cue_words
        .last()
        .and_then(|w| w.chars().next_back())
        .is_some_and(is_word_char);
    if last_ends_word && rest[pos..].chars().next().is_some_and(is_word_char) {
        return None;
    }
    Some(pos)
}

const ANY_LANGUAGE_HESITATIONS: &[&str] = &["uh", "uhm", "ehm", "hm", "m"];

fn language_hesitations(language: Option<&str>) -> &'static [&'static str] {
    match language.and_then(|code| code.split(['-', '_']).next()) {
        Some("en") => &["um", "erm"],
        Some("de") => &["äh", "ähm", "öh", "öhm"],
        Some("fr") => &["euh", "heu"],
        Some("es") => &["em"],
        Some("pt") => &["ahn", "hã"],
        Some("ru") => &["э", "эм", "хм", "м"],
        _ => &[],
    }
}

fn lowercase_with_letter_runs_squeezed(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for ch in word.chars().flat_map(char::to_lowercase) {
        if !out.ends_with(ch) {
            out.push(ch);
        }
    }
    out
}

fn is_hesitation(word: &str, sounds: &[&str]) -> bool {
    let letters = word.chars().count();
    let is_acronym = letters > 1 && !word.chars().any(char::is_lowercase);
    if is_acronym {
        return false;
    }
    let collapsed = lowercase_with_letter_runs_squeezed(word);
    let could_be_a_unit = collapsed.chars().count() == 1 && letters < 3;
    if could_be_a_unit {
        return false;
    }
    sounds.contains(&collapsed.as_str())
}

fn move_sentence_end_onto_text_before(out: &mut String, end: char) {
    let kept = out.trim_end_matches([' ', '\t', ',']).len();
    out.truncate(kept);
    if out.ends_with(|c: char| !matches!(c, '\n' | '.' | '!' | '?' | '…')) {
        out.push(end);
    }
}

/// Remove standalone speech hesitations while retaining dictated paragraphs, code and the cleanup cue.
///
/// Some hesitation sounds are dropped whatever the language: none of them
/// is a word in a language Bruhs dictates. Others are only safe once the
/// dictated language is known, because the same spelling is a word
/// elsewhere: "um" is a German preposition and the Portuguese "one", "heu"
/// is German hay. "er" is left out in English since "err" collapses to it,
/// and "ah"/"eh" are interjections that carry meaning. Languages written
/// without spaces between words have none: a hesitation there cannot be
/// told from the start of the next word.
///
/// Words compare lowercased with each run of one letter squeezed, so
/// "uhhh" and "hmmm" match "uh" and "hm". An all-capitals word such as "UH"
/// or "HM" is an acronym, and a lone repeated letter needs three or more
/// ("mmm") so units like "mm" and "м" stay. "uh-huh" and "um's" are words,
/// not hesitations, and one right after an opening quote, bracket or colon
/// is quoted or labelled on purpose. When a hesitation ends a sentence, the
/// sentence's mark moves onto the text before.
pub fn without_fillers(text: &str, language: Option<&str>, correction: &str) -> String {
    let sounds: Vec<&str> = ANY_LANGUAGE_HESITATIONS
        .iter()
        .chain(language_hesitations(language))
        .copied()
        .collect();
    let cue_words: Vec<String> = correction
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();

    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    let mut prev: Option<char> = None;
    while let Some(ch) = text[pos..].chars().next() {
        let prev_is_word = prev.is_some_and(is_word_char);
        if !cue_words.is_empty() {
            if let Some(len) = match_cue(&text[pos..], &cue_words, prev_is_word) {
                out.push_str(&text[pos..pos + len]);
                prev = text[pos..pos + len].chars().next_back();
                pos += len;
                continue;
            }
        }
        if is_word_char(ch) && !prev_is_word {
            let len = text[pos..]
                .find(|c: char| !is_word_char(c))
                .unwrap_or(text.len() - pos);
            let word = &text[pos..pos + len];
            let next = text[pos + len..].chars().next();
            let quoted_or_labelled = out
                .trim_end_matches([' ', '\t'])
                .ends_with(['"', '“', '\'', '‘', '(', '[', '{', ':']);
            let part_of_a_hyphenated_or_contracted_word =
                prev == Some('-') || matches!(next, Some('-' | '\'' | '’'));
            let joined = quoted_or_labelled || part_of_a_hyphenated_or_contracted_word;
            if !joined && is_hesitation(word, &sounds) {
                pos += len;
                match next {
                    Some(',') => pos += 1,
                    Some(end @ ('.' | '!' | '?' | '…')) => {
                        pos += end.len_utf8();
                        move_sentence_end_onto_text_before(&mut out, end);
                    }
                    _ => {}
                }
                prev = Some(' ');
                continue;
            }
            out.push_str(word);
            prev = word.chars().next_back();
            pos += len;
            continue;
        }
        out.push(ch);
        prev = Some(ch);
        pos += ch.len_utf8();
    }
    out.trim()
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stretched_hesitations_collapse_to_the_same_sound() {
        assert_eq!(
            without_fillers("Ummm, so uhhhh the plan, hmmm, works.", Some("en"), ""),
            "so the plan, works."
        );
    }

    #[test]
    fn a_trailing_hesitation_leaves_the_sentence_punctuation_behind() {
        assert_eq!(
            without_fillers("I think so, hmm.", Some("en-US"), ""),
            "I think so."
        );
        assert_eq!(without_fillers("Hmm. Okay", Some("en"), ""), "Okay");
    }

    #[test]
    fn words_that_look_like_hesitations_stay_in_the_language_that_uses_them() {
        assert_eq!(
            without_fillers("Er kommt um acht, ähm, nach Hause.", Some("de_AT"), ""),
            "Er kommt um acht, nach Hause."
        );
        assert_eq!(
            without_fillers("Comprei um carro, ahn, ontem.", Some("pt-BR"), ""),
            "Comprei um carro, ontem."
        );
        assert_eq!(
            without_fillers("To err is human, erm, they say.", Some("en"), ""),
            "To err is human, they say."
        );
    }

    #[test]
    fn units_acronyms_contractions_and_backchannels_are_not_hesitations() {
        assert_eq!(
            without_fillers("Use a 5 mm bit, UH said uh-huh, um's fine", Some("en"), ""),
            "Use a 5 mm bit, UH said uh-huh, um's fine"
        );
        assert_eq!(
            without_fillers("Эм, длина 5 мм, хммм, верно", Some("ru"), ""),
            "длина 5 мм, верно"
        );
        assert_eq!(
            without_fillers(
                "Euh, bonjour hmm.\n\nEuh attends, euh salut",
                Some("fr"),
                "euh attends"
            ),
            "bonjour.\n\nEuh attends, salut"
        );
    }

    #[test]
    fn without_a_language_only_sounds_that_are_no_word_anywhere_go() {
        assert_eq!(
            without_fillers("Uhm, um carro, mmm, ehm.", None, ""),
            "um carro."
        );
    }

    #[test]
    fn a_quoted_or_labelled_hesitation_is_deliberate_text_and_stays() {
        assert_eq!(
            without_fillers("He said \"hmm.\" Note: um, (uh) later", Some("en"), ""),
            "He said \"hmm.\" Note: um, (uh) later"
        );
    }

    #[test]
    fn the_correction_cue_survives_for_the_correction_step() {
        assert_eq!(
            without_fillers("um, um actually, uh it works", Some("en"), "um actually"),
            "um actually, it works"
        );
    }

    #[test]
    fn cloud_vocabulary_reserves_project_terms_and_limits_the_combined_list() {
        let mut personal = VoiceDictionary::default();
        for index in 0..100 {
            personal.add(&format!("Personal {index}"), None).unwrap();
        }
        let mut project = VoiceDictionary::default();
        project.add("Montréal", None).unwrap();
        project.add("Montreal", Some("Montréal")).unwrap();
        let words = VoiceDictionary::preferred_terms(
            &[&project, &personal],
            &["Montre\u{301}al", "montreal", "Project Name"],
        );
        assert_eq!(&words[..2], ["Project Name", "Montréal"]);
        assert_eq!(words.len(), 100);
    }

    #[test]
    fn project_aliases_override_device_spellings_without_rewriting_substrings() {
        let mut device = VoiceDictionary::default();
        device.add("Bruhs, C++, New York", None).unwrap();
        device.add("brews", Some("Bruhs")).unwrap();
        let mut project = VoiceDictionary::default();
        project.add("BRUHS", None).unwrap();
        project.add("brews", Some("BRUHS")).unwrap();
        assert_eq!(
            device.apply(Some(&project), "brews in new york, cold brewski and c++."),
            "BRUHS in New York, cold brewski and C++."
        );
        assert_eq!(device.apply(None, "brews"), "Bruhs");
        assert_eq!(
            VoiceDictionary::preferred_terms(
                &[&project, &device],
                &["sorry", "BReWs", " NY   office "]
            ),
            ["sorry", "NY office", "BRUHS", "C++", "New York"]
        );
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct HostDictionaries {
    pub environment: VoiceDictionary,
    pub project: VoiceDictionary,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DictionaryRequest {
    pub project: Option<String>,
    pub edit: Option<DictionaryEdit>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DictionaryEdit {
    #[serde(default)]
    pub for_project: bool,
    #[serde(flatten)]
    pub operation: DictionaryOperation,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum DictionaryOperation {
    Add {
        words: String,
        alias_for: Option<String>,
    },
    Remove {
        term: String,
    },
}
