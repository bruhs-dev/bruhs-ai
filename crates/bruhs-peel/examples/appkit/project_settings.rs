use super::{
    creation::{capture, row_name},
    local_inbox::type_field,
    mac::{control, enter, find_control, press, schedule_driver, send_key, shortcut, test_window},
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSEventModifierFlags as Mod, NSTableView, NSTextField};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[path = "project_settings/artwork.rs"]
mod artwork;

struct Scene {
    _root: bruhs_os::temp::TempDir,
    path: PathBuf,
    project: PathBuf,
    dir: PathBuf,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "settings-search",
            "settings-project-list",
            "settings-project-name",
            "settings-project-action-add-button",
            "script-name",
            "settings-project-edit",
            "script-command",
            "settings-project-list",
            "project-clone-show",
            "project-clone-remote",
            "project-clone-error",
            "draft",
            "browse-project",
            "folders",
            "folder-create",
            "draft",
            "browse-project",
            "folders",
            "folders",
            "folder-create",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let list = |key| {
            control(w, key)
                .downcast::<NSTableView>()
                .expect("project list")
        };
        let esc = || send_key(w, "\u{1b}", 53, Mod::empty());
        match step {
            0 => assert!(shortcut(w, ",", 43, false)),
            1 => {
                type_field(w, "settings-search", "default project folder");
                enter(w);
            }
            2 => {
                let rows = list("settings-project-list");
                assert!(row_name(&rows, 0).contains("Orchard"));
                assert!(w.makeFirstResponder(Some(&rows)));
                send_key(w, "\u{f701}", 125, Mod::empty());
                capture(w, &self.dir, "directory");
                enter(w);
            }
            3 => {
                capture(w, &self.dir, "selected");
                artwork::check(w, &self.dir);
                type_field(w, "settings-project-name", "Orchard tools");
                press(w, "settings-project-name-save");
                press(w, "settings-project-grouping-override");
                let rules = list("settings-project-rules");
                assert!(w.firstResponder().as_deref() == Some(&*rules));
                send_key(w, "\u{f701}", 125, Mod::empty());
                capture(w, &self.dir, "grouping");
                enter(w);
                assert!(
                    w.firstResponder().as_deref()
                        == Some(&*control(w, "settings-project-grouping-override"))
                );
            }
            4 => {
                press(w, "settings-project-action-add-button");
            }
            5 => {
                type_field(w, "script-name", "Check orchard");
                type_field(w, "script-command", "echo synthetic");
                type_field(w, "script-shortcut", "mod+alt+shift+8");
                capture(w, &self.dir, "action");
                press(w, "script-save");
            }
            6 => {
                let rows = list("settings-project-actions");
                assert!(row_name(&rows, 0).contains("Check orchard"));
                capture(w, &self.dir, "saved");
                press(w, "settings-project-edit");
            }
            7 => {
                assert_eq!(
                    control(w, "script-command")
                        .downcast::<NSTextField>()
                        .expect("command field")
                        .stringValue()
                        .to_string(),
                    "echo synthetic"
                );
                press(w, "script-delete");
                capture(w, &self.dir, "delete");
                esc();
                assert!(find_control(w, "settings-project-edit").is_some());
                assert!(
                    w.firstResponder().as_deref() == Some(&*control(w, "settings-project-edit"))
                );
                esc();
            }
            8 => {
                let rows = list("settings-project-list");
                assert!(w.firstResponder().as_deref() == Some(&*rows));
                assert!(row_name(&rows, 0).contains("Orchard tools"));
                let root: serde_json::Value =
                    serde_json::from_slice(&fs::read(&self.path).expect("synthetic workspace"))
                        .expect("valid workspace state");
                let path = self.project.to_str().expect("project path");
                if root["project_actions"][path][0]["name"] != "Check orchard" {
                    return Some(step);
                }
                assert_eq!(root["project_list"]["titles"][path], "Orchard tools");
                assert_eq!(root["project_defaults"][path]["artwork"]["emoji"], "🚀");
                assert_eq!(
                    root["project_list"]["grouping"]["overrides"][path],
                    "repository"
                );
                capture(w, &self.dir, "restored");
                press(w, "settings-clone-host-folders");
                type_field(
                    w,
                    "settings-project-start-folder",
                    self._root.path().to_str().expect("folder"),
                );
                capture(w, &self.dir, "group-clones");
                press(w, "settings-close");
                press(w, "project-crumb");
            }
            9 => {
                capture(w, &self.dir, "folders");
                let clone_pixel = || super::composer::button_sample(w, "project-clone-show");
                let idle = clone_pixel();
                send_key(w, "\u{f700}", 126, Mod::empty());
                send_key(w, "\u{f700}", 126, Mod::empty());
                capture(w, &self.dir, "clone-selected");
                let active = clone_pixel();
                println!("Project source keyboard highlight {idle:?} to {active:?}");
                assert!(
                    idle.iter()
                        .zip(active)
                        .any(|(old, new)| old.abs_diff(new) > 12),
                    "keyboard focus was invisible in project sources"
                );
                enter(w);
            }
            10 => {
                capture(w, &self.dir, "clone");
                type_field(w, "project-clone-remote", "invalid");
                enter(w);
            }
            11 => {
                capture(w, &self.dir, "clone-error");
                type_field(
                    w,
                    "project-clone-remote",
                    "https://example.invalid/team/garden.git",
                );
                press(w, "project-clone-submit");
            }
            12 => {
                assert!(self
                    ._root
                    .path()
                    .join("example.invalid/team/garden")
                    .is_dir());
                assert!(find_control(w, "project-clone-remote").is_none());
                capture(w, &self.dir, "cloned");
                press(w, "project-crumb");
            }
            13 => {
                press(w, "browse-project");
            }
            14 => {
                let path = self._root.path().join("Café 🍊");
                assert!(!path.exists());
                type_field(w, "project-path", path.to_str().expect("fixture path"));
            }
            15 => {
                assert!(!self._root.path().join("Café 🍊").exists());
                let submit = control(w, "use-folder")
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("project action");
                assert_eq!(submit.title().to_string(), "Create & Add");
                capture(w, &self.dir, "create");
                enter(w);
            }
            16 => {
                assert!(self._root.path().join("Café 🍊").is_dir());
                let crumb = control(w, "project-crumb")
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("project action");
                assert_eq!(crumb.title().to_string(), "Café 🍊");
                capture(w, &self.dir, "created");
                press(w, "project-crumb");
            }
            17 => press(w, "browse-project"),
            18 => {
                let key = "project-path";
                let root = self._root.path();
                let field = control(w, key)
                    .downcast::<NSTextField>()
                    .expect("path input");
                type_field(w, key, root.join("or").to_str().expect("path"));
                {
                    use objc2_app_kit::{NSTextInputClient, NSTextView};
                    use objc2_foundation::{NSRange, NSString};
                    let editor = field
                        .currentEditor()
                        .expect("focused path")
                        .downcast::<NSTextView>()
                        .expect("field editor");
                    let range = NSRange::new(editor.string().length(), 0);
                    // SAFETY: This fixture owns the focused editor and appends marked text at the end of its UTF-16 value.
                    unsafe {
                        editor.setMarkedText_selectedRange_replacementRange(
                            &NSString::from_str("ch"),
                            NSRange::new(2, 0),
                            range,
                        );
                    }
                    assert!(NSTextInputClient::hasMarkedText(&*editor));
                    assert!(
                        !shortcut(w, "\r", 36, false),
                        "composition became a submission"
                    );
                    assert!(!root.join("or").exists());
                    if NSTextInputClient::hasMarkedText(&*editor) {
                        editor.unmarkText();
                    }
                    type_field(w, key, root.join("or").to_str().expect("path"));
                }
                send_key(w, "\t", 48, Mod::empty());
                assert_eq!(
                    field.stringValue().to_string(),
                    format!("{}/Orchard", root.display())
                );
                capture(w, &self.dir, "completion");
                send_key(w, "\u{f701}", 125, Mod::empty());
                send_key(w, "\u{f701}", 125, Mod::empty());
                send_key(w, "\t", 48, Mod::empty());
            }
            19 => {
                let key = "project-path";
                let root = self._root.path();
                let field = control(w, key)
                    .downcast::<NSTextField>()
                    .expect("path input");
                assert_eq!(
                    field.stringValue().to_string(),
                    format!(
                        "{}/",
                        root.join("Orchard West")
                            .canonicalize()
                            .expect("selected folder")
                            .display()
                    )
                );
                capture(w, &self.dir, "entered");
                type_field(w, key, root.join("Orch").to_str().expect("path"));
            }
            20 => {
                send_key(w, "\u{f701}", 125, Mod::empty());
                assert!(!self._root.path().join("Orch").exists());
                capture(w, &self.dir, "direct-submit");
                assert!(
                    shortcut(w, "\r", 36, false),
                    "Command-Return must handle the typed folder"
                );
            }
            21 => {
                assert!(self._root.path().join("Orch").is_dir());
                let crumb = control(w, "project-crumb")
                    .downcast::<objc2_app_kit::NSButton>()
                    .expect("project action");
                assert_eq!(crumb.title().to_string(), "Orch");
                capture(w, &self.dir, "submitted");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Project settings stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(95)).expect("driver interval"),
                    move || self.drive(next),
                )
                .expect("schedule driver");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit Project settings passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir_in(bruhs_os::BaseDirs::new().expect("home").home_dir())?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir(root.path().join("Orchard West"))?;
    let project = project.canonicalize()?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "threads":[],
            "project_actions":{"":[{"id":"global","name":"Check environment","command":"echo environment"}]}
        }))?,
    )?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_code(super::code::Fixture)
        .with_desktop_workspace(path.clone())
        .with_live_store(path.clone());
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_: &Path| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Scene {
            _root: root,
            path,
            project,
            dir,
            deadline: Instant::now() + Duration::from_secs(35),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 900, model)
}
