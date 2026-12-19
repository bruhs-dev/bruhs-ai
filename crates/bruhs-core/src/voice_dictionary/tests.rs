use super::*;

#[test]
fn reads_leave_new_hosts_empty_and_failed_edits_preserve_other_scopes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("store.sqlite3");
    let project = dir.path().join("Orchard").to_string_lossy().into_owned();
    let request = |project: Option<&str>, edit| DictionaryRequest {
        project: project.map(str::to_string),
        edit,
    };
    let add = |for_project, words: &str| {
        Some(DictionaryEdit {
            for_project,
            operation: DictionaryOperation::Add {
                words: words.into(),
                alias_for: None,
            },
        })
    };
    assert!(execute_in(&path, request(Some(&project), None))
        .unwrap()
        .project
        .0
        .is_empty());
    assert!(!path.exists());
    assert!(matches!(
        execute_in(&path, request(None, add(true, "Apple"))),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        execute_in(&path, request(Some("relative"), None)),
        Err(Error::Invalid(_))
    ));
    execute_in(&path, request(None, add(false, "Orchard"))).unwrap();
    execute_in(&path, request(Some(&project), add(true, "Apple"))).unwrap();
    assert!(execute_in(&path, request(Some(&project), add(true, ""))).is_err());
    let local = execute_in(&path, request(Some(&project), None)).unwrap();
    assert!(local.project.0.contains_key("Apple"));
    assert!(local.environment.0.contains_key("Orchard"));
    assert!(execute_in(&path, request(None, None))
        .unwrap()
        .project
        .0
        .is_empty());
}
