//! The checkout profile: everything outside the tree that decides which bytes,
//! names and permissions `git worktree add` writes, reduced to one digest.
//! The module documentation of `checkout_cache` lists each input and the
//! manual page it comes from.
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use unicode_normalization::UnicodeNormalization;

/// Contents of one attributes file outside the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AttributesFile {
    Missing,
    Present(Vec<u8>),
}

/// What the profile digest is computed from. Built by `describe` from Git and
/// the process, and directly by tests.
#[derive(Debug, Clone)]
pub(super) struct Inputs {
    /// `git version` output: built-in conversions such as `text=auto`
    /// detection belong to the Git build.
    pub git_version: Vec<u8>,
    /// Permission bits the process umask removes from new files.
    pub creation_mask: u32,
    /// Raw `git config --null --list` output in effective order.
    pub config: Vec<u8>,
    /// `$GIT_DIR/info/attributes`, then the global and system files.
    pub attributes: Vec<(PathBuf, AttributesFile)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Profile {
    pub digest: String,
    /// Filter drivers whose checkout output comes from a program, or that
    /// make a missing program an error. A tree path naming one of these
    /// is never served from the cache.
    pub active_filters: BTreeSet<Vec<u8>>,
}

/// Config keys that change what a checkout writes, as Git prints them (section
/// and variable lowercase). Families are matched in [`shapes_checkout`].
const CHECKOUT_KEYS: &[&str] = &[
    // gitattributes(5) "eol": line endings when `eol` is unspecified.
    "core.autocrlf",
    "core.eol",
    // git-config(1): checks conversions that modify work tree files.
    "core.safecrlf",
    // git-config(1): symlinks become plain files when false.
    "core.symlinks",
    // git-config(1): whether the executable bit is honored.
    "core.filemode",
    // git-config(1): path spelling workarounds and refused paths.
    "core.ignorecase",
    "core.precomposeunicode",
    "core.protecthfs",
    "core.protectntfs",
    // git-config(1): modes of files Git creates.
    "core.sharedrepository",
    // gitattributes(5): location of the global attributes file.
    "core.attributesfile",
    // git-sparse-checkout(1), git-worktree(1): refused when set, kept in the
    // digest so a change is never missed.
    "core.sparsecheckout",
    "core.sparsecheckoutcone",
    "core.worktree",
    "attr.tree",
    // git-config(1): repository format version that `extensions.*` needs.
    "core.repositoryformatversion",
];

fn shapes_checkout(key: &[u8]) -> bool {
    let Ok(key) = std::str::from_utf8(key) else {
        // Section and variable names are ASCII. Only a subsection, as in a
        // filter driver name, can hold other bytes.
        return filter_variable(key).is_some();
    };
    CHECKOUT_KEYS.contains(&key)
        // git-config(1) "extensions.*": the object format and per worktree
        // config change the index and which config a new worktree reads.
        || key.starts_with("extensions.")
        || filter_variable(key.as_bytes()).is_some()
}

/// The driver and variable of `filter.<driver>.smudge`, `.process` or
/// `.required`. The clean command only runs on check in (gitattributes(5)
/// "filter"), so it does not shape a checkout.
fn filter_variable(key: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = key.strip_prefix(b"filter.")?;
    let dot = rest.iter().rposition(|&b| b == b'.')?;
    let (driver, variable) = (&rest[..dot], &rest[dot + 1..]);
    (!driver.is_empty() && matches!(variable, b"smudge" | b"process" | b"required"))
        .then_some((driver, variable))
}

/// Boolean spellings from git-config(1) "Values": case insensitive, and a
/// variable without `= value` is true. Anything else is unknown.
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

/// Entries of `git config --null --list`: `key\nvalue\0`, or `key\0` for a
/// variable defined without a value (git-config(1) `--null`).
fn entries(list: &[u8]) -> impl Iterator<Item = (&[u8], Option<&[u8]>)> {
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

/// The profile of a checkout environment, or `None` when Git would write
/// something the cache cannot reproduce.
pub(super) fn profile(inputs: &Inputs) -> Option<Profile> {
    let mut chosen = Vec::new();
    let mut last: BTreeMap<&[u8], Option<&[u8]>> = BTreeMap::new();
    for (key, value) in entries(&inputs.config) {
        if shapes_checkout(key) {
            chosen.push((key, value));
            last.insert(key, value);
        }
    }
    let effective = |key: &str| last.get(key.as_bytes()).copied();
    // git-sparse-checkout(1): skip-worktree entries are left out of the work
    // tree, and git-worktree(1) lets new worktrees share that setting.
    if effective("core.sparsecheckout").is_some_and(|v| git_bool(v) != Some(false)) {
        return None;
    }
    // git-worktree(1): core.worktree should never be shared. When it is, the
    // files would not land in the new worktree at all.
    // git-config(1) attr.tree: attributes come from a tree that
    // `check-attr --source` cannot model.
    if effective("core.worktree").is_some() || effective("attr.tree").is_some() {
        return None;
    }
    // gitformat-index(5): object names and the checksum are SHA-1 sized only
    // in SHA-1 repositories. The index rewriter handles those.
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
            // gitattributes(5): an empty or missing command passes content
            // through, and so does a missing driver.
            b"smudge" | b"process" => state.0 |= value.is_some_and(|v| !v.is_empty()),
            // A required driver without a program is an error in Git.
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

/// A spelling key at least as coarse as APFS name matching. APFS volumes
/// compare names without regard to Unicode normalization, and the default
/// variant also without regard to case. Compatibility decomposition and a
/// round trip through upper case fold more than APFS does (`ß` and `ss`, the
/// Kelvin sign and `k`), which only costs a cache miss.
pub(super) fn fold(path: &str) -> String {
    let decomposed: String = path.nfkd().collect();
    decomposed
        .to_uppercase()
        .to_lowercase()
        .nfkd()
        .collect::<String>()
}

/// Whether a changed path is an attributes file: its last component folds
/// to `.gitattributes`, since APFS opens it under any spelling.
pub(super) fn is_attributes_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    fold(name) == ".gitattributes"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(config: &str) -> Inputs {
        Inputs {
            git_version: b"git version 2.51.2".to_vec(),
            creation_mask: 0o022,
            config: config.replace('|', "\0").into_bytes(),
            attributes: vec![(
                PathBuf::from("/repo/.git/info/attributes"),
                AttributesFile::Missing,
            )],
        }
    }

    fn digest(inputs: &Inputs) -> String {
        profile(inputs).expect("reusable profile").digest
    }

    #[test]
    fn checkout_cache_profile_follows_inputs_that_change_written_files() {
        let base = inputs("core.autocrlf\nfalse|user.name\nA|");
        let original = digest(&base);
        let mut other = base.clone();
        other.git_version = b"git version 2.52.0".to_vec();
        assert_ne!(digest(&other), original, "Git build");
        let mut other = base.clone();
        other.creation_mask = 0o077;
        assert_ne!(digest(&other), original, "umask");
        let mut other = base.clone();
        other.attributes[0].1 = AttributesFile::Present(b"*.txt eol=crlf\n".to_vec());
        assert_ne!(digest(&other), original, "info/attributes");
        let mut other = base;
        other.attributes[0].1 = AttributesFile::Present(Vec::new());
        assert_ne!(digest(&other), original, "empty file is not a missing file");
        for config in [
            "core.autocrlf\ntrue|user.name\nA|",
            "core.autocrlf\nfalse|core.symlinks\nfalse|",
            "core.autocrlf\nfalse|filter.lfs.smudge\ngit-lfs smudge %f|",
            "core.autocrlf\nfalse|extensions.worktreeconfig\ntrue|",
            "core.autocrlf|",
        ] {
            assert_ne!(digest(&inputs(config)), original, "{config}");
        }
    }

    #[test]
    fn checkout_cache_profile_ignores_settings_checkout_never_reads() {
        let original = digest(&inputs("core.autocrlf\nfalse|"));
        for config in [
            "core.autocrlf\nfalse|user.name\nB|",
            "core.autocrlf\nfalse|core.editor\nvim|branch.main.remote\norigin|",
            "core.autocrlf\nfalse|checkout.workers\n8|",
            "core.autocrlf\nfalse|filter.lint.clean\nlint --fix|",
            "core.autocrlf\nfalse|core.hookspath\n/dev/null|core.fsmonitor\nfalse|",
        ] {
            assert_eq!(digest(&inputs(config)), original, "{config}");
        }
    }

    #[test]
    fn checkout_cache_profile_refuses_settings_that_move_or_skip_files() {
        for config in [
            "core.sparsecheckout\ntrue|",
            "core.sparsecheckout|",
            "core.sparsecheckout\nmaybe|",
            "core.worktree\n/elsewhere|",
            "attr.tree\nHEAD|",
            "extensions.objectformat\nsha256|",
        ] {
            assert!(profile(&inputs(config)).is_none(), "{config}");
        }
        for config in [
            "core.sparsecheckout\nfalse|",
            "core.sparsecheckout\ntrue|core.sparsecheckout\nOff|",
            "extensions.objectformat\nSHA1|",
        ] {
            assert!(profile(&inputs(config)).is_some(), "{config}");
        }
    }

    #[test]
    fn checkout_cache_profile_names_filters_that_run_or_must_run() {
        let found = profile(&inputs(
            "filter.lfs.process\ngit-lfs filter-process|filter.lint.clean\nlint|\
             filter.crypt.required|filter.empty.smudge\n|filter.off.required\nfalse|\
             filter.a.b.smudge\ncat|filter.later.smudge\ncat|filter.later.smudge\n|",
        ))
        .unwrap()
        .active_filters;
        let names: Vec<&[u8]> = found.iter().map(Vec::as_slice).collect();
        assert_eq!(names, [b"a.b".as_slice(), b"crypt", b"lfs"]);
    }

    #[test]
    fn checkout_cache_profile_reads_git_booleans() {
        assert_eq!(git_bool(None), Some(true));
        for yes in ["yes", "ON", "True", "1"] {
            assert_eq!(git_bool(Some(yes.as_bytes())), Some(true), "{yes}");
        }
        for no in ["no", "Off", "FALSE", "0", ""] {
            assert_eq!(git_bool(Some(no.as_bytes())), Some(false), "{no}");
        }
        assert_eq!(git_bool(Some(b"2")), None);
    }

    #[test]
    fn checkout_cache_fold_matches_names_apfs_treats_as_one() {
        for (a, b) in [
            ("README", "readme"),
            ("caf\u{e9}", "cafe\u{301}"),
            ("Stra\u{df}e", "STRASSE"),
            ("\u{212a}elvin", "kelvin"),
            ("\u{3a3}\u{3c3}", "\u{3c3}\u{3c2}"),
        ] {
            assert_eq!(fold(a), fold(b), "{a:?} and {b:?}");
        }
        assert_ne!(fold("a"), fold("b"));
        assert!(is_attributes_file("src/.gitattributes"));
        assert!(is_attributes_file(".GitAttributes"));
        assert!(!is_attributes_file("docs/gitattributes.md"));
    }
}
