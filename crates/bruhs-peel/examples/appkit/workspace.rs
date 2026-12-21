use super::{
    creation::{capture, replace, row_name, type_field},
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::agent::DEFAULT_AGENT_MODEL;
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSEventModifierFlags as Mod, NSTableView};
use objc2_foundation::{NSRange, NSSize};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Checkout;

impl bruhs_peel::chat::WorktreeHost for Checkout {
    fn repo_placement(
        &self,
        _: &std::path::Path,
    ) -> Option<bruhs_models::logic::run_place::WorkspaceChoice> {
        None
    }
    fn current_branch(&self, _: &std::path::Path) -> Option<String> {
        None
    }
    fn create(
        &self,
        _: &bruhs_peel::chat::WorktreeRequest,
    ) -> Result<bruhs_peel::chat::CreatedWorktree, String> {
        panic!("No worktree creation")
    }
    fn reuse(&self, _: &std::path::Path, _: &std::path::Path) -> Result<Option<String>, String> {
        panic!("No worktree reuse")
    }
    fn capture_cleanup(&self, _: &bruhs_peel::chat::CleanupRequest) -> Option<serde_json::Value> {
        panic!("No thread deletion")
    }
    fn cleanup_results(&self) -> Vec<bruhs_peel::chat::CleanupOutcome> {
        Vec::new()
    }
}

struct Fixture {
    root: bruhs_os::temp::TempDir,
    output: PathBuf,
    scene: String,
    deadline: Instant,
}

impl Fixture {
    fn drive(self, index: usize) {
        let result = std::panic::catch_unwind(|| self.step(index));
        if let Ok(Some(next)) = result {
            let delay = DispatchTime::try_from(Duration::from_millis(130)).expect("driver");
            DispatchQueue::main()
                .after(delay, move || self.drive(next))
                .expect("schedule");
            return;
        }
        drop(self.root);
        if result.is_ok() {
            println!("AppKit Workspace passed {}", self.scene)
        }
        std::process::exit(i32::from(result.is_err()));
    }

    fn step(&self, index: usize) -> Option<usize> {
        let w = test_window();
        assert!(
            Instant::now() < self.deadline,
            "Workspace stalled at {index}"
        );
        let w = &*w;
        let save = |name: &str| capture(w, &self.output, &format!("{}-{name}", self.scene));
        let trigger = if self.scene == "project" {
            "hero-project"
        } else {
            "choose"
        };
        let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
        let label = |key: &str| {
            NSAccessibility::accessibilityLabel(&*control(w, key))
                .unwrap_or_else(|| panic!("Missing label {key}"))
                .to_string()
        };
        let focus = || {
            assert!(
                w.firstResponder().as_deref() == Some(&*draft(w)),
                "Draft lost focus"
            )
        };
        let table = || {
            control(w, "projects")
                .downcast::<NSTableView>()
                .expect("Project choices")
        };
        let check_menu = || {
            let list = table();
            assert_eq!(
                list.numberOfRows(),
                if self.scene == "empty" { 1 } else { 3 }
            );
            assert_eq!(list.selectedRow(), 0);
            assert_eq!(row_name(&list, 0), "Add project");
            if self.scene != "empty" {
                assert!(row_name(&list, 1).contains("Orchard"));
                assert!(row_name(&list, 2).contains("Harbor"));
            }
        };
        const TEXT: &str = "Keep 🍊 here";
        match index {
            0 => {
                if find_control(w, "setup-login").is_none() {
                    return Some(0);
                }
                if self.scene == "project" {
                    assert_eq!(label("hero-project"), "Change project, Orchard");
                    assert_eq!(label("hero-clear-project"), "Start without a project");
                }
                assert_eq!(label("toggle"), "Hide sidebar");
                for key in [
                    "scope",
                    "project-crumb",
                    "terminal-toggle",
                    "panel-toggle",
                    "details-toggle",
                    "model",
                    "effort",
                    "attach",
                    "capture",
                    "stash",
                    "dictate",
                ] {
                    assert!(!label(key).is_empty());
                }
                save("wide-workspace");
                press(w, trigger);
                check_menu();
                save("wide-menu");
                escape();
                w.setContentSize(NSSize::new(680., 720.));
            }
            1 => {
                save("narrow-workspace");
                let edge = super::composer::composer_edge(w);
                let before = edge(w);
                press(w, trigger);
                check_menu();
                save("narrow-menu");
                super::composer::check_covered_edge(&before, &edge(w));
                escape();
                focus();
                replace(&draft(w), TEXT);
                draft(w).setSelectedRange(NSRange::new(5, 2));
                press(w, trigger);
                type_field(w, "project-filter", "Search projects", "none here");
                assert!(find_control(w, "empty-projects").is_some());
                save("no-match");
                escape();
                focus();
                assert_eq!(draft(w).selectedRange(), NSRange::new(5, 2));
                press(w, trigger);
                enter(w);
                assert!(find_control(w, "browse-project").is_some());
                send_key(w, "\t", 48, Mod::empty());
                assert!(
                    find_control(w, "browse-project").is_some(),
                    "Tab escaped the full picker"
                );
                press(w, "cancel-project");
                focus();
                press(w, trigger);
                let field = control(w, "project-filter")
                    .downcast::<objc2_app_kit::NSTextField>()
                    .expect("search");
                let editor = field
                    .currentEditor()
                    .expect("search focus")
                    .downcast::<objc2_app_kit::NSTextView>()
                    .expect("editor");
                use objc2_app_kit::NSTextInputClient;
                // SAFETY: The focused AppKit field editor is empty and owned by this fixture.
                unsafe {
                    editor.setMarkedText_selectedRange_replacementRange(
                        &objc2_foundation::NSString::from_str("mao"),
                        NSRange::new(3, 0),
                        NSRange::new(0, 0),
                    );
                }
                assert!(NSTextInputClient::hasMarkedText(&*editor));
                send_key(w, "\t", 48, Mod::empty());
                assert!(
                    find_control(w, "project-filter").is_some(),
                    "Tab closed a composing field"
                );
                if NSTextInputClient::hasMarkedText(&*editor) {
                    editor.unmarkText();
                }
                escape();
                focus();
                for flags in [Mod::empty(), Mod::Shift] {
                    press(w, trigger);
                    send_key(w, "\t", 48, flags);
                    assert!(
                        find_control(w, "project-filter").is_none(),
                        "Tab should dismiss the heading menu"
                    );
                    focus();
                }
                assert_eq!(draft(w).string().to_string(), TEXT);
                if self.scene == "empty" {
                    return None;
                }
                press(w, trigger);
                send_key(w, "\u{f700}", 126, Mod::Function);
                assert_eq!(table().selectedRow(), 2);
                type_field(w, "project-filter", "Search projects", "harb");
                assert_eq!(table().numberOfRows(), 1);
                assert!(row_name(&table(), 0).contains("Harbor"));
                save("filtered");
                enter(w);
                focus();
                assert_eq!(label("hero-project"), "Change project, Harbor");
                assert_eq!(draft(w).string().to_string(), TEXT);
            }
            2 => {
                save("changed");
                assert!(w.makeFirstResponder(Some(&control(w, "toggle"))));
                assert!(shortcut(w, "b", 11, false));
                assert_eq!(label("toggle"), "Show sidebar");
                save("sidebar-hidden");
                assert!(w.makeFirstResponder(Some(&control(w, "toggle"))));
                assert!(shortcut(w, "b", 11, false));
                assert_eq!(label("toggle"), "Hide sidebar");
                press(w, "scope");
                assert!(find_control(w, "scope-query").is_some());
                escape();
                press(w, "project-crumb");
                assert!(find_control(w, "browse-project").is_some());
                press(w, "cancel-project");
                press(w, "hero-clear-project");
                focus();
                assert!(find_control(w, "choose").is_some());
                assert!(find_control(w, "hero-project").is_none());
                assert_eq!(draft(w).string().to_string(), TEXT);
                save("cleared");
                return None;
            }
            _ => unreachable!(),
        }
        Some(index + 1)
    }
}
pub(super) fn run(output: PathBuf, scene: String) -> std::io::Result<()> {
    assert!(matches!(scene.as_str(), "empty" | "general" | "project"));
    let root = bruhs_os::temp::tempdir()?;
    let path = root.path().join("desktop-state.json");
    let order = if scene == "project" {
        ["Orchard", "Harbor", ""]
    } else {
        ["", "Orchard", "Harbor"]
    };
    let mut threads = vec![];
    for (i, name) in order.iter().enumerate() {
        let folder = root
            .path()
            .join(if name.is_empty() { "General" } else { *name });
        fs::create_dir(&folder)?;
        if scene != "empty" {
            threads.push(serde_json::json!({"id":format!("native-thread-{i:06}"),
            "title":(["New thread","Review release","Check logs"][i]),
            "project_name":name,"project_path":folder.canonicalize()?,"model_id":DEFAULT_AGENT_MODEL,
            "permission_mode":"default","updated_at_ms":4_102_444_800_000_i64,"pinned":false,"messages":[]}));
        }
    }
    let state = serde_json::json!({"threads":threads,"permission_mode":"default","current_model":DEFAULT_AGENT_MODEL});
    fs::write(&path, state.to_string())?;
    use bruhs_models::logic::cli_login::CliSetupStep;
    use bruhs_peel::chat::{Account, AccountOperation, AccountStatus};
    let account = Account::new(|_, op| {
        assert!(!matches!(op, AccountOperation::Login), "No logins");
        std::future::ready(AccountStatus::Needs(CliSetupStep::SignIn))
    });
    let files = FileStore::new(|_, _| unreachable!(), |_| false)
        .with_window_capture(|| panic!("No capture"), |_| unreachable!());
    let services = crate::chat::with_tools(DesktopServices::new(files, crate::chat::dictation()))
        .with_shortcuts(crate::chat::voice_shortcuts())
        .with_voice(crate::chat::hold_to_talk())
        .with_worktrees(Checkout)
        .with_live_store(path.clone())
        .with_desktop_workspace(path);
    let model = desktop_with_files(
        Some(root.path()),
        None,
        DEFAULT_AGENT_MODEL.into(),
        |_| Ok(Default::default()),
        Some(account),
        services,
        |_| panic!("No sends"),
    )?;
    let fixture = Fixture {
        root,
        scene,
        output,
        deadline: Instant::now() + Duration::from_secs(18),
    };
    peel::assume_key_window(true);
    schedule_driver(false, move || fixture.drive(0));
    peel::run("Peel checks", 1280, 820, model)
}
