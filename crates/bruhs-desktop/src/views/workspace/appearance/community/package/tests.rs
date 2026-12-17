use super::super::Registry;
use super::{convert, Extension, FILE_LIMIT};
use bruhs_ui::theme::ThemeMode;
use serde_json::json;
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, ZipWriter};

fn selection() -> Extension {
    let registry = Registry {
        origin: "https://registry.invalid/".parse().unwrap(),
    };
    registry
        .parse_extension(json!({
            "namespace": "paper", "name": "ink", "version": "1.0.0", "license": "MIT",
            "files": {
                "download": "https://registry.invalid/ink.vsix",
                "manifest": "https://registry.invalid/package.json",
                "sha256": "https://registry.invalid/ink.sha256"
            }
        }))
        .unwrap()
        .unwrap()
}

fn archive(theme: &str, base: &str) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let manifest = json!({
        "name": "ink", "publisher": "paper", "version": "1.0.0", "license": "MIT",
        "contributes": {"themes": [{
            "label": "Evening Paper", "uiTheme": "vs-dark", "path": "./themes/ink.json"
        }]}
    })
    .to_string();
    for (path, body) in [
        ("extension/package.json", manifest.as_str()),
        ("extension/themes/ink.json", theme),
        ("extension/base.json", base),
    ] {
        zip.start_file(
            path,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn vscode_theme_extension_inherits_the_canvas_and_overrides_the_sidebar() {
    let package = archive(
        r##"{"include":"../base.json","colors":{"sideBar.background":"#345"}}"##,
        r##"{"colors":{"editor.background":"#123","sideBar.background":"#f00"}}"##,
    );
    let themes = convert(&selection(), &package).unwrap();
    assert_eq!(themes.len(), 1);
    let theme = &themes[0];
    assert_eq!(theme.file.name, "Evening Paper");
    let palette = theme.palette(ThemeMode::Dark).unwrap();
    assert_eq!(palette.surface[0], 0x112233);
    assert_eq!(palette.surface[1], 0x334455);
}

#[test]
fn vscode_theme_extension_rejects_broken_inheritance_and_invalid_json() {
    let selected = selection();
    for (include, base) in [
        ("missing.json", "{}"),
        ("../base.json", r#"{"include":"themes/ink.json"}"#),
        ("../base.json", "{"),
    ] {
        let entry = json!({
            "include": include,
            "colors": {"editor.background": "#222"}
        });
        assert!(
            convert(&selected, &archive(&entry.to_string(), base)).is_err(),
            "{entry} {base}"
        );
    }
    assert!(convert(&selected, &archive("{", "{}")).is_err());
    assert!(convert(&selected, b"not a theme package").is_err());
}

#[test]
fn vscode_theme_extension_enforces_the_expanded_file_limit() {
    let selected = selection();
    let mut body = r##"{"colors":{"editor.background":"#111"}}"##.to_owned();
    body.extend(std::iter::repeat_n(' ', FILE_LIMIT - body.len()));
    assert!(convert(&selected, &archive(&body, "{}")).is_ok());
    body.push(' ');
    assert!(convert(&selected, &archive(&body, "{}")).is_err());
}
