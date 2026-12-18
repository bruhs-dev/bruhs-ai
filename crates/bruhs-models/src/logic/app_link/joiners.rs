use super::unicode;

const ZWNJ: char = '\u{200c}';
const ZWJ: char = '\u{200d}';
const COMMON_OR_INHERITED: std::ops::Range<u16> = 0..2;

fn within(bounds: &[u32], c: char) -> bool {
    bounds.partition_point(|&bound| bound <= u32::from(c)) % 2 == 1
}

fn visible(c: char) -> bool {
    !unicode::hidden(c)
}

fn script_set(c: char) -> u16 {
    let run = unicode::SCRIPT_STARTS.partition_point(|&start| start <= u32::from(c)) - 1;
    unicode::SCRIPT_RUNS[run]
}

fn single_script(context: &[char]) -> bool {
    let mut shared: Option<Vec<u8>> = None;
    for &c in context {
        let index = script_set(c);
        if COMMON_OR_INHERITED.contains(&index) {
            continue;
        }
        let set = unicode::SCRIPT_SETS[usize::from(index)];
        let next = match shared {
            None => set.to_vec(),
            Some(scripts) => scripts.into_iter().filter(|s| set.contains(s)).collect(),
        };
        if next.is_empty() {
            return false;
        }
        shared = Some(next);
    }
    true
}

fn letter(c: char) -> bool {
    within(unicode::LETTERS, c) && visible(c)
}

fn skip_back(text: &[char], mut end: usize, skip: impl Fn(char) -> bool) -> usize {
    while end > 0 && visible(text[end - 1]) && skip(text[end - 1]) {
        end -= 1;
    }
    end
}

fn skip_forward(text: &[char], mut start: usize, skip: impl Fn(char) -> bool) -> usize {
    while text.get(start).is_some_and(|&c| visible(c) && skip(c)) {
        start += 1;
    }
    start
}

fn conjunct_start(text: &[char], end: usize) -> Option<usize> {
    let attached = |c| within(unicode::ATTACHED_MARKS, c);
    let marks = |c| within(unicode::MARKS, c);
    let base = |after_marks: usize| {
        let at = skip_back(text, after_marks, marks).checked_sub(1)?;
        letter(text[at]).then_some(at)
    };
    let run = skip_back(text, end, attached);
    if (run..end).any(|i| within(unicode::VIRAMAS, text[i])) {
        if let Some(start) = base(run) {
            return Some(start);
        }
    }
    let virama = run.checked_sub(1)?;
    (visible(text[virama]) && within(unicode::VIRAMAS, text[virama]))
        .then(|| base(virama))
        .flatten()
}

pub(super) fn keeps_non_joiner(text: &[char], at: usize) -> bool {
    debug_assert_eq!(text.get(at), Some(&ZWNJ));
    let cursive = skip_back(text, at, |c| within(unicode::TRANSPARENT, c))
        .checked_sub(1)
        .filter(|&start| {
            within(unicode::JOINING_LEFT, text[start])
                && visible(text[start])
                && text
                    .get(at + 1)
                    .is_some_and(|&c| within(unicode::JOINING_RIGHT, c) && visible(c))
                && single_script(&text[start..=at + 1])
        });
    cursive.is_some()
        || conjunct_start(text, at).is_some_and(|start| {
            let end = skip_forward(text, at + 1, |c| within(unicode::ATTACHED_MARKS, c));
            text.get(end).is_some_and(|&c| letter(c)) && single_script(&text[start..=end])
        })
}

pub(super) fn keeps_joiner(text: &[char], at: usize) -> bool {
    debug_assert_eq!(text.get(at), Some(&ZWJ));
    let next = text.get(at + 1).copied();
    let conjunct = conjunct_start(text, at).is_some_and(|start| match next {
        None => single_script(&text[start..=at]),
        Some(c) => {
            (matches!(c, '\t' | '\n') || visible(c))
                && !within(unicode::DEPENDENT_VOWELS, c)
                && single_script(&text[start..=at + 1])
        }
    });
    conjunct
        || at.checked_sub(1).is_some_and(|start| {
            text.get(start..at + 3).is_some_and(|context| {
                letter(context[0])
                    && visible(context[2])
                    && within(unicode::VIRAMAS, context[2])
                    && letter(context[3])
                    && single_script(context)
            })
        })
}

pub(super) fn rgi_flag_length(text: &[char], at: usize) -> Option<usize> {
    let first = text[at];
    unicode::FLAGS
        .iter()
        .filter(|flag| flag.starts_with(first))
        .find_map(|flag| {
            let length = flag.chars().count();
            text.get(at..at + length)
                .is_some_and(|candidate| candidate.iter().copied().eq(flag.chars()))
                .then_some(length)
        })
}
