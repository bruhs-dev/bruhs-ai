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
