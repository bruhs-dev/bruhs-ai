use super::*;

#[test]
fn a_folder_name_finds_its_directory_when_only_one_matches() {
    let root = bruhs_os::temp::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("Users/me/my-app")).unwrap();
    std::fs::create_dir_all(root.path().join("Users/me/my_app.v2")).unwrap();
    let found = folder_path_in(root.path(), "Users-me-my-app").unwrap();
    assert!(found.ends_with("Users/me/my-app"), "{found}");
    assert!(folder_path_in(root.path(), "Users-me-my-app-v2")
        .unwrap()
        .ends_with("my_app.v2"));
    assert_eq!(folder_path_in(root.path(), "Users-me-gone"), None);

    // Two directories that encode the same: unknown.
    std::fs::create_dir_all(root.path().join("Users/me/my/app")).unwrap();
    assert_eq!(folder_path_in(root.path(), "Users-me-my-app"), None);
}

#[test]
fn a_prompt_is_the_users_query_without_cursors_wrapping() {
    assert_eq!(
        query_of("<timestamp>Friday</timestamp>\n<user_query>\nfix it @a.json\n</user_query>"),
        "fix it @a.json"
    );
    assert_eq!(query_of("<timestamp>Friday</timestamp>\nplain"), "plain");
}
