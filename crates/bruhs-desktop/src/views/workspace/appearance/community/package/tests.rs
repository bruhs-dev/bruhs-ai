use super::super::Registry;
use super::{check_directory, convert, inflates_too_far, Extension, FILE_LIMIT};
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
    package_with_themes(1, files)
}

/// A package whose manifest lists `count` themes, all reading `themes/ink.json`.
fn package_with_themes<'a>(
    count: usize,
    files: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let themes: Vec<_> = (0..count)
        .map(|index| {
            let label = match index {
                0 => "Evening Paper".to_owned(),
                _ => format!("Evening Paper {index}"),
            };
            json!({"label": label, "uiTheme": "vs-dark", "path": "./themes/ink.json"})
        })
        .collect();
    let manifest = json!({
        "name": "ink", "publisher": "paper", "version": "1.0.0", "license": "MIT",
        "contributes": {"themes": themes}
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
    let colors = theme.file.modes[&bruhs_models::theme::Mode::Dark].clone();
    assert_eq!(colors[&bruhs_models::theme::Role::Sidebar], "#334455");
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
    let expected = local.installed_palette(mode).unwrap().roles["field"];
    assert_eq!(expected, [0x81, 0xaa, 0x43, 255]);
    assert_eq!(
        packaged[0].installed_palette(mode).unwrap().roles["field"],
        expected,
        "packaged input lost its workbench color"
    );
    assert_eq!(packaged[0].file.modes, local.file.modes);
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
    assert_eq!(themes[0].file.modes, expected.file.modes);
}

#[test]
fn vscode_theme_package_bounds_includes_even_when_layers_have_no_colors() {
    let selected = selection();
    for depth in [16, 17] {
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
        if depth == 16 {
            assert_eq!(
                result.unwrap()[0].file.modes[&bruhs_models::theme::Mode::Dark]
                    [&bruhs_models::theme::Role::Canvas],
                "#181818"
            );
        } else {
            assert!(result.unwrap_err().contains("deeply"));
        }
    }
}

// The limits come from measuring the 200 most-downloaded Open VSX theme
// packages (see `community::limits`); these cases pin the measured shapes.
#[test]
fn measured_theme_packages_fit_and_larger_ones_are_refused() {
    let selected = selection();
    let mut body = r##"{"colors":{"editor.background":"#111"}}"##.to_owned();
    body.extend(std::iter::repeat_n(' ', 300 * 1024 - body.len()));
    assert!(convert(&selected, &archive(&body, "{}")).is_ok());

    let theme = r##"{"colors":{"editor.background":"#222"}}"##;
    let many = package_with_themes(100, [("extension/themes/ink.json", theme)]);
    assert_eq!(convert(&selected, &many).unwrap().len(), 100);
    let too_many = package_with_themes(1025, [("extension/themes/ink.json", theme)]);
    assert!(convert(&selected, &too_many)
        .unwrap_err()
        .contains("too many themes"));

    assert!(!inflates_too_far(100 * 2000, 2000));
    assert!(inflates_too_far(100 * 2000 + 1, 2000));
    // Small entries sit within the grace size whatever their ratio.
    assert!(!inflates_too_far(50 * 1024, 10));

    let directory = |entries: u16| {
        let mut bytes = vec![0u8; 64];
        let at = u32::try_from(bytes.len()).unwrap();
        bytes.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        bytes.extend_from_slice(&entries.to_le_bytes());
        bytes.extend_from_slice(&entries.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&at.to_le_bytes());
        bytes.extend_from_slice(&0u16.to_le_bytes());
        check_directory(&bytes)
    };
    assert!(directory(16_384).is_ok());
    assert!(directory(16_385).is_err());
}

#[test]
fn registry_lists_only_licenses_that_leave_the_converted_theme_unencumbered() {
    let registry = Registry {
        origin: "https://registry.invalid/".parse().unwrap(),
    };
    let listed = |license: &str| {
        registry
            .parse_extension(json!({
                "namespace": "paper", "name": "ink", "version": "1.0.0", "license": license,
                "files": {
                    "download": "https://registry.invalid/ink.vsix",
                    "manifest": "https://registry.invalid/package.json",
                    "sha256": "https://registry.invalid/ink.sha256"
                }
            }))
            .unwrap()
            .is_some()
    };
    for license in ["MIT", "MIT-0", "Zlib", "BSL-1.0", "Apache-2.0", "CC0-1.0"] {
        assert!(listed(license), "{license}");
    }
    for license in ["MPL-2.0", "GPL-3.0-only", "SEE LICENSE IN LICENSE.txt", ""] {
        assert!(!listed(license), "{license}");
    }
}
