use super::windows_lookup::{npm_shim_target, split_pathext, Lookup};
use super::Launch;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// What `npm install -g @openai/codex` writes on Windows (cmd-shim 6).
const CODEX_SHIM: &str = "@ECHO off\r\nGOTO start\r\n:find_dp0\r\nSET dp0=%~dp0\r\nEXIT /b\r\n:start\r\nSETLOCAL\r\nCALL :find_dp0\r\n\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n  SET PATHEXT=%PATHEXT:;.JS;=;%\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*\r\n";

/// The shim older npm versions wrote.
const OLD_SHIM: &str = "@IF EXIST \"%~dp0\\node.exe\" (\r\n  \"%~dp0\\node.exe\"  \"%~dp0\\node_modules\\opencode-ai\\bin\\opencode\" %*\r\n) ELSE (\r\n  @SETLOCAL\r\n  @SET PATHEXT=%PATHEXT:;.JS;=;%\r\n  node  \"%~dp0\\node_modules\\opencode-ai\\bin\\opencode.js\" %*\r\n)\r\n";

fn touch(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn lookup(path: Vec<PathBuf>, fallback: Vec<PathBuf>) -> Lookup {
    Lookup {
        path,
        pathext: split_pathext(".COM;.EXE;.BAT;.CMD;.VBS;.JS"),
        fallback,
    }
}

/// The reported bug: npm's global folder has `codex.cmd`, `codex.ps1`
/// and an extensionless `sh` script, but no `codex.exe`.
fn npm_global(dir: &Path) {
    touch(&dir.join("codex"), "#!/bin/sh\n");
    touch(&dir.join("codex.ps1"), "#!/usr/bin/env pwsh\n");
    touch(&dir.join("codex.cmd"), CODEX_SHIM);
    touch(
        &dir.join("node_modules/@openai/codex/bin/codex.js"),
        "#!/usr/bin/env node\n",
    );
}

#[test]
fn npm_shim_runs_its_script_with_node() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let npm = root.path().join("npm");
    let node_dir = root.path().join("nodejs");
    npm_global(&npm);
    touch(&node_dir.join("node.exe"), "");
    let lookup = lookup(vec![node_dir.clone(), npm.clone()], Vec::new());

    assert_eq!(
        lookup.resolve(OsStr::new("codex")),
        Launch {
            program: node_dir.join("node.exe"),
            args: vec![npm
                .join("node_modules")
                .join("@openai")
                .join("codex")
                .join("bin")
                .join("codex.js")
                .into_os_string()],
        }
    );
}

#[test]
fn node_beside_the_shim_wins() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let npm = root.path().join("npm");
    npm_global(&npm);
    touch(&npm.join("node.exe"), "");
    let launch = lookup(vec![npm.clone()], Vec::new()).resolve(OsStr::new("codex"));
    assert_eq!(launch.program, npm.join("node.exe"));
}

#[test]
fn shim_without_node_runs_through_the_cmd_file() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let npm = root.path().join("npm");
    npm_global(&npm);
    let launch = lookup(vec![npm.clone()], Vec::new()).resolve(OsStr::new("codex"));
    assert_eq!(launch, Launch::plain(npm.join("codex.cmd")));
}

#[test]
fn exe_comes_before_cmd_in_the_same_folder_and_path_order_wins() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let first = root.path().join("first");
    let second = root.path().join("second");
    touch(&first.join("claude.cmd"), "@echo off\r\n");
    touch(&first.join("claude.exe"), "");
    touch(&second.join("claude.exe"), "");
    let lookup = lookup(vec![first.clone(), second], Vec::new());
    assert_eq!(
        lookup.resolve(OsStr::new("claude")),
        Launch::plain(first.join("claude.exe"))
    );
}

#[test]
fn a_stale_path_still_finds_the_npm_folder() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let npm = root.path().join("npm");
    npm_global(&npm);
    touch(&npm.join("node.exe"), "");
    let stale = lookup(vec![root.path().join("system32")], vec![npm.clone()]);
    assert_eq!(
        stale.resolve(OsStr::new("codex")).program,
        npm.join("node.exe")
    );
}

#[test]
fn missing_programs_and_paths_stay_as_given() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let lookup = lookup(vec![root.path().to_path_buf()], Vec::new());
    assert_eq!(lookup.resolve(OsStr::new("codex")), Launch::plain("codex"));
    let fixture = root.path().join("bin").join("codex");
    assert_eq!(
        lookup.resolve(fixture.as_os_str()),
        Launch::plain(fixture.clone())
    );
}

#[test]
fn shim_targets_from_both_npm_formats() {
    assert_eq!(
        npm_shim_target(CODEX_SHIM),
        Some("node_modules\\@openai\\codex\\bin\\codex.js")
    );
    assert_eq!(
        npm_shim_target(OLD_SHIM),
        Some("node_modules\\opencode-ai\\bin\\opencode.js")
    );
    assert_eq!(npm_shim_target("@echo off\r\nfoo.exe %*\r\n"), None);
    assert_eq!(
        split_pathext(" .COM;;.EXE;bogus;. "),
        vec![".COM".to_string(), ".EXE".to_string()]
    );
}
