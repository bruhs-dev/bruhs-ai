use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use unicode_normalization::UnicodeNormalization;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AttributesFile {
    Missing,
    Present(Vec<u8>),
}

#[derive(Debug, Clone)]
pub(super) struct Inputs {
    pub git_version: Vec<u8>,
    pub creation_mask: u32,
    pub config: Vec<u8>,
    pub attributes: Vec<(PathBuf, AttributesFile)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Profile {
    pub digest: String,
    pub active_filters: BTreeSet<Vec<u8>>,
}

const CHECKOUT_KEYS: &[&str] = &[
    "core.autocrlf",
    "core.eol",
    "core.safecrlf",
    "core.symlinks",
    "core.filemode",
    "core.ignorecase",
    "core.precomposeunicode",
    "core.protecthfs",
    "core.protectntfs",
    "core.sharedrepository",
    "core.attributesfile",
    "core.sparsecheckout",
    "core.sparsecheckoutcone",
    "core.worktree",
    "attr.tree",
    "core.repositoryformatversion",
];

fn shapes_checkout(key: &[u8]) -> bool {
    let Ok(key) = std::str::from_utf8(key) else {
        return filter_variable(key).is_some();
    };
    CHECKOUT_KEYS.contains(&key)
        || key.starts_with("extensions.")
        || filter_variable(key.as_bytes()).is_some()
}

fn filter_variable(key: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = key.strip_prefix(b"filter.")?;
    let dot = rest.iter().rposition(|&b| b == b'.')?;
    let (driver, variable) = (&rest[..dot], &rest[dot + 1..]);
    (!driver.is_empty() && matches!(variable, b"smudge" | b"process" | b"required"))
        .then_some((driver, variable))
}

pub(super) fn git_bool(value: Option<&[u8]>) -> Option<bool> {
    let Some(value) = value else {
        return Some(true);
    };
    let value = value.to_ascii_lowercase();
    match value.as_slice() {
        b"yes" | b"on" | b"true" | b"1" => Some(true),
        b"no" | b"off" | b"false" | b"0" | b"" => Some(false),
        _ => None,
    }
}

fn config_null_list_entries(list: &[u8]) -> impl Iterator<Item = (&[u8], Option<&[u8]>)> {
    list.split(|&b| b == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| match entry.iter().position(|&b| b == b'\n') {
            Some(newline) => (&entry[..newline], Some(&entry[newline + 1..])),
            None => (entry, None),
        })
}

fn hash_field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update(u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
    hash.update(bytes);
}

pub(super) fn profile(inputs: &Inputs) -> Option<Profile> {
    let mut chosen = Vec::new();
    let mut last: BTreeMap<&[u8], Option<&[u8]>> = BTreeMap::new();
    for (key, value) in config_null_list_entries(&inputs.config) {
        if shapes_checkout(key) {
            chosen.push((key, value));
            last.insert(key, value);
        }
    }
    let effective = |key: &str| last.get(key.as_bytes()).copied();
    if effective("core.sparsecheckout").is_some_and(|v| git_bool(v) != Some(false)) {
        return None;
    }
    if effective("core.worktree").is_some() || effective("attr.tree").is_some() {
        return None;
    }
    if effective("extensions.objectformat")
        .is_some_and(|v| !v.is_some_and(|v| v.eq_ignore_ascii_case(b"sha1")))
    {
        return None;
    }
    let mut drivers: BTreeMap<&[u8], (bool, bool)> = BTreeMap::new();
    for (key, value) in &last {
        let Some((driver, variable)) = filter_variable(key) else {
            continue;
        };
        let state = drivers.entry(driver).or_default();
        match variable {
            b"smudge" | b"process" => state.0 |= value.is_some_and(|v| !v.is_empty()),
            _ => state.1 |= git_bool(*value) != Some(false),
        }
    }
    let active_filters = drivers
        .into_iter()
        .filter(|(_, (runs, required))| *runs || *required)
        .map(|(driver, _)| driver.to_vec())
        .collect();

    let mut hash = Sha256::new();
    hash_field(&mut hash, b"bruhs worktree reuse profile 1");
    hash_field(&mut hash, &inputs.git_version);
    hash.update(inputs.creation_mask.to_le_bytes());
    hash.update(
        u64::try_from(chosen.len())
            .unwrap_or(u64::MAX)
            .to_le_bytes(),
    );
    for (key, value) in chosen {
        hash_field(&mut hash, key);
        match value {
            Some(value) => {
                hash.update([1]);
                hash_field(&mut hash, value);
            }
            None => hash.update([0]),
        }
    }
    for (path, file) in &inputs.attributes {
        hash_field(&mut hash, path.as_os_str().as_encoded_bytes());
        match file {
            AttributesFile::Present(bytes) => {
                hash.update([1]);
                hash_field(&mut hash, bytes);
            }
            AttributesFile::Missing => hash.update([0]),
        }
    }
    Some(Profile {
        digest: format!("{:x}", hash.finalize()),
        active_filters,
    })
}

pub(super) fn fold(path: &str) -> String {
    let decomposed: String = path.nfkd().collect();
    decomposed
        .to_uppercase()
        .to_lowercase()
        .nfkd()
        .collect::<String>()
}

pub(super) fn is_attributes_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    fold(name) == ".gitattributes"
}

#[cfg(test)]
mod tests;
