use super::{
    local_inbox::{type_field, write},
    mac::{
        control, draft, enter, find_control, press, save_view, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSEventModifierFlags as Mod, NSTextField};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

struct Scene {
    dir: PathBuf,
    deadline: Instant,
}
impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let capture = |name: &str| {
            save_view(
                &w.contentView().expect("content"),
                &self.dir.join(format!("{name}.png")),
            )
        };
        let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
        let ready = [
            "draft",
            "settings-add-theme",
            "theme-editor-name",
            "theme-role-canvas",
            "settings-theme-library",
            "theme-library",
            "theme-duplicate",
            "theme-editor-name",
            "theme-editor-save",
            "theme-role-canvas",
            "theme-role-filter",
            "theme-role-value",
            "theme-editor-save",
            "settings-theme-library",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        match step {
            0 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                write(&chat, "Review the garden plan");
                assert!(shortcut(w, ",", 43, false));
            }
            1 => {
                capture("original");
                press(w, "settings-add-theme");
            }
            2 => {
                let field = control(w, "theme-editor-name")
                    .downcast::<NSTextField>()
                    .expect("theme name");
                assert!(field.currentEditor().is_some(), "Theme name is not focused");
                type_field(w, "theme-editor-name", "Cancel me");
                type_field(w, "theme-role-canvas", "#292557");
            }
            3 => {
                capture("preview");
                escape();
            }
            4 => {
                capture("cancelled");
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "settings-add-theme")));
                press(w, "settings-theme-library");
            }
            5 => {
                capture("library");
                enter(w);
            }
            6 => press(w, "theme-duplicate"),
            7 => {
                type_field(w, "theme-editor-name", "Forest");
                type_field(w, "theme-role-canvas", "invalid");
            }
            8 => press(w, "theme-editor-save"),
            9 => {
                capture("invalid");
                type_field(w, "theme-role-canvas", "#163925");
                press(w, "theme-editor-advanced");
            }
            10 => {
                type_field(w, "theme-role-filter", "sidebar-label");
                enter(w);
            }
            11 => type_field(w, "theme-role-value", "#ffcf86"),
            12 => {
                capture("advanced");
                press(w, "theme-editor-save");
            }
            13 => {
                capture("saved");
                press(w, "settings-close");
            }
            14 => {
                assert_eq!(draft(w).string().to_string(), "Review the garden plan");
                capture("chat");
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
                "Appearance stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(155)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Appearance step");
            return;
        }
        if result.is_ok() {
            println!("AppKit Appearance settings passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&dir)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false));
    let model = desktop_with_files(
        None,
        Some(&dir),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            dir,
            deadline: Instant::now() + Duration::from_secs(15),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
