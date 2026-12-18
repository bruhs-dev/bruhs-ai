use super::*;

fn unix_host() -> Host {
    Host {
        windows: false,
        extensions: Vec::new(),
        home: Some(PathBuf::from("/home/u")),
    }
}

#[test]
fn bare_names_search_path_entries_in_order() {
    let found = candidates(
        OsStr::new("tool"),
        Some(OsStr::new("/a:rel:~/bin::/b")),
        Some(Path::new("/cwd")),
        &unix_host(),
    )
    .unwrap();
    let expected: Vec<PathBuf> = [
        "/a/tool",
        "/cwd/rel/tool",
        "/home/u/bin/tool",
        "/cwd/tool",
        "/b/tool",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    assert_eq!(found, expected);
}

#[test]
fn names_with_a_directory_part_use_the_current_directory() {
    let host = unix_host();
    let found = candidates(OsStr::new("./x/tool"), None, Some(Path::new("/w")), &host);
    assert_eq!(found.unwrap(), vec![PathBuf::from("/w/x/tool")]);
    let found = candidates(OsStr::new("/abs/tool"), None, None, &host);
    assert_eq!(found.unwrap(), vec![PathBuf::from("/abs/tool")]);
    // Without a current directory a relative name searches PATH.
    let found = candidates(OsStr::new("x/tool"), Some(OsStr::new("/p")), None, &host);
    assert_eq!(found.unwrap(), vec![PathBuf::from("/p/x/tool")]);
    assert_eq!(
        candidates(OsStr::new("tool"), None, None, &host),
        Err(WhichError::NoPath)
    );
}

#[test]
fn windows_extensions_follow_the_bare_name() {
    let host = Host {
        windows: true,
        extensions: path_extensions(Some(".COM;.EXE;bad;;.CMD".into())),
        home: None,
    };
    assert_eq!(host.extensions, [".COM", ".EXE", ".CMD"]);
    let found = candidates(OsStr::new("/p/code"), None, None, &host).unwrap();
    let names: Vec<_> = found
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        ["/p/code", "/p/code.COM", "/p/code.EXE", "/p/code.CMD"]
    );
    let found = candidates(OsStr::new("/p/code.exe"), None, None, &host).unwrap();
    assert_eq!(found, vec![PathBuf::from("/p/code.exe")]);
}

#[cfg(unix)]
#[test]
fn finds_only_executable_files() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::temp::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::write(&plain, "").unwrap();
    let tool = dir.path().join("tool");
    std::fs::write(&tool, "").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir(dir.path().join("folder")).unwrap();
    let host = unix_host();
    assert!(host.is_executable_file(&tool));
    assert!(!host.is_executable_file(&plain));
    assert!(!host.is_executable_file(&dir.path().join("folder")));
    assert!(!host.is_executable_file(&dir.path().join("missing")));
    assert_eq!(which(&tool), Ok(tool));
    assert_eq!(which(&plain), Err(WhichError::NotFound));
}
