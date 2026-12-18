use super::*;

fn ed(id: &str) -> &'static EditorDefinition {
    editor_by_id(id).expect("editor exists")
}

#[test]
fn goto_style_appends_path_line() {
    assert_eq!(
        editor_args(ed("vscode"), "code", "/p/a.rs", Some(12)),
        (
            "code".to_string(),
            vec!["-g".to_string(), "/p/a.rs:12".to_string()]
        )
    );
    assert_eq!(
        editor_args(ed("cursor"), "cursor", "/p", None),
        ("cursor".to_string(), vec!["/p".to_string()])
    );
}

#[test]
fn line_column_style_uses_line_flag() {
    assert_eq!(
        editor_args(ed("idea"), "idea", "/p/a.rs", Some(12)),
        (
            "idea".to_string(),
            vec![
                "--line".to_string(),
                "12".to_string(),
                "/p/a.rs".to_string()
            ]
        )
    );
    assert_eq!(
        editor_args(ed("idea"), "idea", "/p", None),
        ("idea".to_string(), vec!["/p".to_string()])
    );
}

#[test]
fn direct_path_without_line_is_bare() {
    assert_eq!(
        editor_args(ed("zed"), "zed", "/p", None),
        ("zed".to_string(), vec!["/p".to_string()])
    );
    assert_eq!(
        editor_args(ed("zed"), "zeditor", "/p/a.rs", Some(3)),
        ("zeditor".to_string(), vec!["/p/a.rs:3".to_string()])
    );
}

#[test]
fn kiro_keeps_base_args() {
    assert_eq!(
        editor_args(ed("kiro"), "kiro", "/p/a.rs", Some(1)),
        (
            "kiro".to_string(),
            vec!["ide".to_string(), "-g".to_string(), "/p/a.rs:1".to_string()]
        )
    );
}

#[test]
fn table_is_unique_and_matches_the_web_picker() {
    assert!(editor_by_id("emacs-of-doom").is_none());
    assert!(editor_by_id(DEFAULT_EDITOR_ID).is_some());
    // Web `state::EDITOR_CHOICES`, in order.
    let choices: Vec<(&str, &str, &str)> = EDITORS
        .iter()
        .map(|e| (e.id, e.label, e.family.label()))
        .collect();
    assert_eq!(
        choices,
        vec![
            ("cursor", "Cursor", "VS Code family"),
            ("vscode", "VS Code", "VS Code family"),
            ("vscode-insiders", "VS Code Insiders", "VS Code family"),
            ("vscodium", "VSCodium", "VS Code family"),
            ("windsurf", "Windsurf", "VS Code family"),
            ("trae", "Trae", "VS Code family"),
            ("kiro", "Kiro", "VS Code family"),
            ("antigravity", "Antigravity", "VS Code family"),
            ("zed", "Zed", "Other"),
            ("idea", "IntelliJ IDEA", "JetBrains"),
            ("pycharm", "PyCharm", "JetBrains"),
            ("webstorm", "WebStorm", "JetBrains"),
            ("goland", "GoLand", "JetBrains"),
            ("rider", "Rider", "JetBrains"),
            ("clion", "CLion", "JetBrains"),
            ("phpstorm", "PhpStorm", "JetBrains"),
            ("rubymine", "RubyMine", "JetBrains"),
        ]
    );
    let mut ids: Vec<&str> = EDITORS.iter().map(|e| e.id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), EDITORS.len(), "editor ids are unique");
}
