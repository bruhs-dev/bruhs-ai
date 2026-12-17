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
    package_files([
        ("extension/themes/ink.json", theme),
        ("extension/base.json", base),
    ])
}

fn package_files<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let manifest = json!({
        "name": "ink", "publisher": "paper", "version": "1.0.0", "license": "MIT",
        "contributes": {"themes": [{
            "label": "Evening Paper", "uiTheme": "vs-dark", "path": "./themes/ink.json"
        }]}
    })
    .to_string();
    let mut write_entry = |path: &str, body: &str| {
        zip.start_file(
            path,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    };
    write_entry("extension/package.json", &manifest);
    for (path, body) in files {
        write_entry(path, body);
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

#[test]
fn vscode_theme_package_keeps_the_same_input_surface_as_local_import() {
    let theme = json!({
        "name": "Evening Paper",
        "type": "dark",
        "colors": {
            "editor.background": "#100d18",
            "input.background": "#81aa43",
            "button.background": "#74209f"
        }
    })
    .to_string();
    let local = super::InstalledTheme::parse(&theme).unwrap();
    let packaged = convert(&selection(), &archive(&theme, "{}")).unwrap();
    let mode = ThemeMode::Dark;
    let expected = local.installed_palette(mode).unwrap().roles["input"];
    assert_eq!(expected, [0x81, 0xaa, 0x43, 255]);
    assert_eq!(
        packaged[0].installed_palette(mode).unwrap().roles["input"],
        expected,
        "packaged input lost its workbench color"
    );
    assert_eq!(packaged[0].file.colors, local.file.colors);
}

#[test]
fn vscode_theme_package_resolves_each_key_before_trying_other_color_roles() {
    let base = json!({"colors": {
        "editor.background": "#101417",
        "input.background": "#5e8b92",
        "sideBar.background": "#1a2333",
        "terminal.background": "#001122"
    }});
    let child = json!({
        "include": "../base.json",
        "colors": {
            "input.border": "#ffffcc",
            "input.background": format!("{:>129}", "#fff"),
            "sideBar.background": "#0a335a",
            "terminal.background": false,
            "dropdown.border": "#ff8899",
            "example.unrelated": "#c32050"
        },
        "tokenColors": [{"scope":"string", "settings":{"foreground":"#fafafa"}}]
    });
    let themes = convert(
        &selection(),
        &archive(&child.to_string(), &base.to_string()),
    )
    .unwrap();
    let expected = super::InstalledTheme::parse(
        &json!({
            "type": "dark",
            "colors": {
                "editor.background": "#101417",
                "input.background": "#5e8b92",
                "sideBar.background": "#0a335a",
                "terminal.background": "#001122"
            }
        })
        .to_string(),
    )
    .unwrap();
    assert_eq!(themes[0].file.colors, expected.file.colors);
}

#[test]
fn vscode_theme_package_bounds_includes_even_when_layers_have_no_colors() {
    let selected = selection();
    for depth in [8, 9] {
        let mut entries = Vec::new();
        for index in 0..depth {
            let path = if index == 0 {
                "extension/themes/ink.json".to_owned()
            } else {
                format!("extension/themes/{index}.json")
            };
            let data = if index + 1 == depth {
                json!({"colors":{"editor.background":"#181818"}})
            } else {
                json!({"include":format!("{}.json", index + 1)})
            };
            entries.push((path, data.to_string()));
        }
        let bytes = package_files(entries.iter().map(|(p, body)| (p.as_str(), body.as_str())));
        let result = convert(&selected, &bytes);
        if depth == 8 {
            assert_eq!(result.unwrap()[0].file.colors["canvas"], "#181818");
        } else {
            assert!(result.unwrap_err().contains("deeply"));
        }
    }
}
