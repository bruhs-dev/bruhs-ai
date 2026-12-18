use super::*;

#[test]
fn branch_names_follow_check_ref_format() {
    // Probed against `git check-ref-format --branch`.
    for ok in [
        "main",
        "feature/x-1.2_ok",
        "semi;colon",
        "héllo",
        "a$b",
        "FETCH_HEAD",
        "refs/heads/x",
        "a.b",
        "a/b.c",
    ] {
        assert_eq!(validate_branch_name(ok), Ok(()), "{ok}");
    }
    for (bad, err) in [
        ("", BranchNameError::Empty),
        ("-bad", BranchNameError::LeadingDash),
        ("-", BranchNameError::LeadingDash),
        ("HEAD", BranchNameError::Reserved("HEAD")),
        ("@", BranchNameError::Reserved("@")),
        (".", BranchNameError::TrailingDot),
        ("..", BranchNameError::DoubleDot),
        ("a..b", BranchNameError::DoubleDot),
        (".a", BranchNameError::DotComponent),
        ("a/.b", BranchNameError::DotComponent),
        ("a/.", BranchNameError::TrailingDot),
        ("a.", BranchNameError::TrailingDot),
        ("a.lock", BranchNameError::LockComponent),
        ("foo.lock", BranchNameError::LockComponent),
        ("a/b.lock/c", BranchNameError::LockComponent),
        ("a//b", BranchNameError::EmptyComponent),
        ("/a", BranchNameError::EmptyComponent),
        ("a/", BranchNameError::EmptyComponent),
        ("a@{b", BranchNameError::AtBrace),
        ("@{-1}", BranchNameError::AtBrace),
        ("has space", BranchNameError::InvalidCharacter(' ')),
        ("a~b", BranchNameError::InvalidCharacter('~')),
        ("a^b", BranchNameError::InvalidCharacter('^')),
        ("a:b", BranchNameError::InvalidCharacter(':')),
        ("a?", BranchNameError::InvalidCharacter('?')),
        ("a*", BranchNameError::InvalidCharacter('*')),
        ("a[b", BranchNameError::InvalidCharacter('[')),
        ("x\\y", BranchNameError::InvalidCharacter('\\')),
        ("a\nb", BranchNameError::InvalidCharacter('\n')),
        ("a\u{7f}", BranchNameError::InvalidCharacter('\u{7f}')),
    ] {
        assert_eq!(validate_branch_name(bad), Err(err), "{bad:?}");
        assert!(!is_valid_branch(bad));
    }
}

#[test]
fn branch_name_newtype_validates_on_deserialize() {
    let name = BranchName::try_from("feature/x").unwrap();
    assert_eq!(serde_json::to_string(&name).unwrap(), "\"feature/x\"");
    assert_eq!(
        serde_json::from_str::<BranchName>("\"feature/x\"").unwrap(),
        name
    );
    assert!(serde_json::from_str::<BranchName>("\".\"").is_err());
    assert_eq!(name.as_str(), "feature/x");
}

#[test]
fn parses_porcelain_z_with_branch_header() {
    let out = "## main...origin/main [ahead 2, behind 1]\0 M src/a.rs\0A  src/b.rs\0?? notes.md\0R  new.rs\0old.rs\0";
    let s = parse_porcelain(out);
    assert_eq!(s.branch.as_deref(), Some("main"));
    assert_eq!((s.ahead, s.behind), (2, 1));
    let rows: Vec<(&str, FileStatus, bool)> = s
        .dirty
        .iter()
        .map(|d| (d.path.as_str(), d.status, d.staged))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("src/a.rs", FileStatus::Modified, false),
            ("src/b.rs", FileStatus::Added, true),
            ("notes.md", FileStatus::Untracked, false),
            ("new.rs", FileStatus::Renamed, true),
        ]
    );
}

#[test]
fn z_paths_are_taken_verbatim() {
    let out =
        "## main\0 M has space.rs\0?? \"quoted\".md\0R  to -> name.rs\0from\nline.rs\0 D gone.rs\0";
    let paths: Vec<String> = parse_porcelain(out)
        .dirty
        .into_iter()
        .map(|d| d.path)
        .collect();
    assert_eq!(
        paths,
        vec!["has space.rs", "\"quoted\".md", "to -> name.rs", "gone.rs"]
    );
}

#[test]
fn detached_unborn_and_both_columns() {
    let s = parse_porcelain("## HEAD (no branch)\0");
    assert_eq!(s.branch, None);
    assert!(s.dirty.is_empty());
    let s = parse_porcelain("## feature/x\0MM both.rs\0UU conflict.rs\0C  copy.rs\0orig.rs\0");
    assert_eq!(s.branch.as_deref(), Some("feature/x"));
    assert_eq!((s.ahead, s.behind), (0, 0));
    assert_eq!(
        (s.dirty[0].status, s.dirty[0].staged),
        (FileStatus::Modified, true)
    );
    assert_eq!(s.dirty[1].status, FileStatus::Unmerged);
    assert_eq!(
        (s.dirty[2].path.as_str(), s.dirty[2].status),
        ("copy.rs", FileStatus::Copied)
    );
    assert_eq!(s.dirty.len(), 3);
    let s = parse_porcelain("## No commits yet on main\0?? a\0");
    assert_eq!(s.branch.as_deref(), Some("main"));
    assert_eq!(
        parse_porcelain("## Initial commit on dev\0")
            .branch
            .as_deref(),
        Some("dev")
    );
    assert_eq!(parse_porcelain(""), GitStatus::default());
}

#[test]
fn status_json_shape_matches_the_web_contract() {
    // bruhs-core `status_json_shape_matches_the_web_contract`.
    let s = GitStatus {
        branch: Some("main".into()),
        ahead: 1,
        behind: 0,
        dirty: vec![DirtyFile {
            path: "a.rs".into(),
            status: FileStatus::Modified,
            staged: false,
        }],
    };
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(
        v,
        serde_json::json!({
            "branch": "main", "ahead": 1, "behind": 0,
            "dirty": [{ "path": "a.rs", "status": "M", "staged": false }]
        })
    );
    assert_eq!(serde_json::from_value::<GitStatus>(v).unwrap(), s);
    for letter in ['M', 'T', 'A', 'D', 'R', 'C', 'U', '?', '!'] {
        let status = FileStatus::from_letter(letter).unwrap();
        let json = serde_json::to_string(&status).unwrap();
        assert_eq!(json, format!("\"{letter}\""));
        assert_eq!(serde_json::from_str::<FileStatus>(&json).unwrap(), status);
    }
    assert!(serde_json::from_str::<FileStatus>("\"MM\"").is_err());
    assert!(serde_json::from_str::<FileStatus>("\" \"").is_err());
}
