use super::*;
use std::collections::{BTreeMap, BTreeSet};
use theme::Theme;

fn relabel(file: &mut Theme, name: String) -> bool {
    let mut renamed = file.clone();
    renamed.name = name;
    renamed.id.clear();
    if renamed.validate().is_err() {
        return false;
    }
    *file = renamed;
    true
}

fn disambiguate(parsed: Vec<(PathBuf, Theme)>) -> Vec<Theme> {
    let mut counts = BTreeMap::new();
    for (_, file) in &parsed {
        *counts.entry(file.id.clone()).or_insert(0usize) += 1;
    }
    let mut used = BTreeSet::new();
    parsed
        .into_iter()
        .map(|(path, mut file)| {
            if counts[&file.id] > 1 {
                if let Some(name) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(theme::vscode::display_name)
                    .filter(|s| !s.eq_ignore_ascii_case(&file.name))
                {
                    relabel(&mut file, name);
                }
            }
            if used.contains(&file.id) {
                for n in 2..100 {
                    let suffix = format!(" {n}");
                    let mut len = suffix.len();
                    let prefix = file
                        .name
                        .chars()
                        .take_while(|c| {
                            len += c.len_utf16();
                            len <= theme::document::MAX_NAME
                        })
                        .collect::<String>();
                    let mut next = file.clone();
                    if relabel(&mut next, format!("{prefix}{suffix}")) && !used.contains(&next.id) {
                        file = next;
                        break;
                    }
                }
            }
            used.insert(file.id.clone());
            file
        })
        .collect()
}

fn family(name: &str) -> Option<String> {
    let mut out = String::new();
    let mut matched = false;
    let mut start = 0;
    for (index, ch) in name.char_indices().chain([(name.len(), ' ')]) {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            continue;
        }
        let word = &name[start..index];
        if word.eq_ignore_ascii_case("light") || word.eq_ignore_ascii_case("dark") {
            matched = true;
            out.push(' ');
        } else {
            out.push_str(word);
        }
        out.push(ch);
        start = index + ch.len_utf8();
    }
    (matched && out.bytes().any(|b| b.is_ascii_alphanumeric()))
        .then(|| out.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub(super) fn group(parsed: Vec<(PathBuf, Theme)>) -> Vec<Theme> {
    let files = disambiguate(parsed);
    let mut groups = BTreeMap::<String, Vec<usize>>::new();
    let mut ids = BTreeSet::new();
    for (index, file) in files.iter().enumerate() {
        ids.insert(file.id.clone());
        if file.modes.len() == 1 {
            if let Some(name) = family(&file.name) {
                groups.entry(name).or_default().push(index);
            }
        }
    }
    let mut result: Vec<_> = files.into_iter().map(Some).collect();
    for (name, indices) in groups {
        let [first, second] = indices.as_slice() else {
            continue;
        };
        let (Some(a), Some(b)) = (&result[*first], &result[*second]) else {
            continue;
        };
        if a.css != b.css || a.modes.keys().eq(b.modes.keys()) {
            continue;
        }
        let mut pair = Theme::new(name, a.modes.clone());
        pair.css = a.css.clone();
        pair.modes.extend(b.modes.clone());
        for file in [a, b] {
            for mode in file.modes.keys() {
                if let Some(variables) = file.earlier_css_variables.get(mode) {
                    pair.earlier_css_variables.insert(*mode, variables.clone());
                }
            }
        }
        if pair.validate().is_err()
            || (pair.id != a.id && pair.id != b.id && ids.contains(&pair.id))
        {
            continue;
        }
        ids.insert(pair.id.clone());
        result[*first] = Some(pair);
        result[*second] = None;
    }
    result.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests;
