use super::mac::{control, draft, find_control, press, save_window, schedule_driver, test_window};
use bruhs_models::logic::run_place::WorkspaceChoice;
use bruhs_peel::chat::{
    desktop_with_files, CleanupOutcome, CleanupRequest, ComposerHints, CreatedWorktree,
    DesktopServices, FileStore, GitHost, GitSummary, PullRequest, PullRequests, Skill,
    WorktreeHost, WorktreeRequest,
};
use objc2::{msg_send, rc::Retained, sel};
use objc2_app_kit::{NSAccessibility, NSApplication, NSTextInputClient, NSTextView, NSWindow};
use objc2_foundation::{MainThreadMarker, NSRange, NSString};
use std::path::{Path, PathBuf};

use bruhs_models::{logic::editor, workspace_trust::WorkspaceTrustStatus};
use bruhs_peel::panel::{Backend, Page, Read, Snapshot};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fake;
static OPENS: AtomicUsize = AtomicUsize::new(0);

impl bruhs_peel::chat::WorkspaceTrustHost for Fake {
    fn inspect(&self, path: &Path) -> WorkspaceTrustStatus {
        WorkspaceTrustStatus {
            path: path.to_str().expect("fixture path").into(),
            trusted: path.file_name().is_some_and(|name| name == "Orchard"),
            ..Default::default()
        }
    }
    fn trust(&self, _: &Path) -> Result<WorkspaceTrustStatus, String> {
        unreachable!()
    }
    fn trusted(&self) -> Result<Vec<String>, String> {
        unreachable!()
    }
    fn revoke(&self, _: &str) -> Result<Vec<String>, String> {
        unreachable!()
    }
}

impl Backend for Fake {
    fn editors(&self) -> Vec<&'static editor::EditorDefinition> {
        ["zed", "cursor"]
            .map(|id| editor::editor_by_id(id).expect("fixture editor"))
            .into()
    }
    fn open_folder(&self, root: &str, id: &str) -> Result<&'static str, String> {
        assert_eq!(Path::new(root).file_name().expect("project"), "Orchard");
        assert_eq!(id, "zed");
        OPENS.fetch_add(1, Ordering::SeqCst);
        Ok("Zed")
    }
    fn read(&self, _: &str, request: Read) -> Result<Page, String> {
        assert!(matches!(request, Read::Diff { .. }));
        Ok(Page::Diff{body:["apple","pear","peach"].iter().map(|file|
            format!("diff --git a/{file}.rs b/{file}.rs\n--- a/{file}.rs\n+++ b/{file}.rs\n@@ -1 +1 @@\n-old\n+new\n")).collect(),
            files:3,truncated:false})
    }
    fn tasks(
        &self,
        after: Option<u64>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Snapshot>>> {
        Box::pin(async move {
            if after.is_some() {
                std::future::pending::<()>().await;
            }
            Snapshot {
                version: 1,
                tasks: Vec::new(),
            }
        })
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

impl WorktreeHost for Fake {
    fn repo_placement(&self, _: &Path) -> Option<WorkspaceChoice> {
        None
    }
    fn current_branch(&self, _: &Path) -> Option<String> {
        Some("main".into())
    }
    fn create(&self, _: &WorktreeRequest) -> Result<CreatedWorktree, String> {
        panic!("unexpected worktree creation")
    }
    fn reuse(&self, _: &Path, _: &Path) -> Result<Option<String>, String> {
        panic!("unexpected worktree reuse")
    }
    fn capture_cleanup(&self, _: &CleanupRequest) -> Option<serde_json::Value> {
        None
    }
    fn cleanup_results(&self) -> Vec<CleanupOutcome> {
        Vec::new()
    }
}

impl GitHost for Fake {
    fn summary(&self, _: &Path) -> GitSummary {
        GitSummary {
            current: Some("main".into()),
            branches: vec!["main".into(), "release/1.2".into(), "peel/composer".into()],
            dirty: 3,
        }
    }

    fn switch_branch(&self, _: &Path, branch: &str) -> Result<(), String> {
        Err(format!("the probe keeps {branch} unchecked"))
    }
}

impl ComposerHints for Fake {
    fn pull_requests(&self, _: &Path, _: &str) -> PullRequests {
        PullRequests {
            pulls: vec![
                PullRequest {
                    number: 128,
                    title: "Composer branch chip".into(),
                    url: "https://example.test/pull/128".into(),
                    state: "open".into(),
                },
                PullRequest {
                    number: 97,
                    title: "Queued row controls".into(),
                    url: "https://example.test/pull/97".into(),
                    state: "merged".into(),
                },
            ],
            error: None,
        }
    }

    fn skills(&self, _: &str, _: Option<&Path>, _: &str) -> Vec<Skill> {
        Vec::new()
    }
}

fn after(step: usize, run: impl FnOnce(usize) + Send + 'static) {
    use dispatch2::{DispatchQueue, DispatchTime};
    let next = DispatchTime::try_from(std::time::Duration::from_millis(16)).expect("frame time");
    DispatchQueue::main()
        .after(next, move || run(step + 1))
        .expect("schedule branch step");
}

fn label(window: &NSWindow, key: &str) -> String {
    NSAccessibility::accessibilityLabel(&*control(window, key))
        .map(|label| label.to_string())
        .unwrap_or_default()
}

fn paste_enabled(window: &NSWindow) -> bool {
    let mtm = MainThreadMarker::new().expect("main thread");
    let menu = NSApplication::sharedApplication(mtm)
        .mainMenu()
        .expect("main menu");
    let edit = menu
        .itemAtIndex(1)
        .and_then(|item| item.submenu())
        .expect("edit menu");
    let paste = edit
        .itemArray()
        .iter()
        .find(|item| item.title().to_string() == "Paste")
        .expect("paste item");
    assert_eq!(paste.action(), Some(sel!(peelPaste:)));
    // SAFETY: The window implements NSMenuItemValidation and the item is a
    // live main-menu item on the main thread.
    unsafe { msg_send![window, validateMenuItem: &*paste] }
}

fn chip(step: usize, directory: PathBuf) {
    if step < 30 {
        return after(step, move |step| chip(step, directory));
    }
    let window = test_window();
    assert_eq!(
        label(&window, "composer-branch"),
        "Switch branch (⌘⇧G), main"
    );
    let dirty = control(&window, "composer-dirty");
    let badge = dirty
        .downcast_ref::<objc2_app_kit::NSButton>()
        .expect("dirty badge");
    let title = badge.attributedTitle();
    assert_eq!(title.string().to_string(), "3 files");
    // SAFETY: The fixture title is nonempty and no effective range is requested.
    let paragraph = unsafe {
        title.attribute_atIndex_effectiveRange(
            objc2_app_kit::NSParagraphStyleAttributeName,
            0,
            std::ptr::null_mut(),
        )
    }
    .expect("badge paragraph style");
    let layout = paragraph
        .downcast_ref::<objc2_app_kit::NSParagraphStyle>()
        .expect("paragraph");
    assert!(
        layout.firstLineHeadIndent() >= 4.,
        "badge title needs leading padding"
    );
    assert!(layout.tailIndent() <= -16., "leave room for the menu arrow");
    let editor: Retained<NSTextView> = draft(&window);
    assert!(window.makeFirstResponder(Some(&editor)));
    assert!(paste_enabled(&window), "Edit > Paste reaches the draft");
    assert!(window.makeFirstResponder(None));
    assert!(
        !paste_enabled(&window),
        "Edit > Paste needs an editable target"
    );
    assert!(
        !NSAccessibility::isAccessibilityExpanded(&*control(&window, "composer-branch")),
        "branch menu should report collapsed"
    );
    save_window(&window, &directory.join("composer-branch.png"));
    press(&window, "details-toggle");
    after(0, move |step| details(step, directory));
}

fn details(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| details(step, directory));
    }
    let window = test_window();
    assert_eq!(label(&window, "detail-branch"), "Choose branch, main");
    assert_eq!(
        label(&window, "detail-environment"),
        "Orchard, Local checkout"
    );
    assert_eq!(label(&window, "detail-changes"), "3 changed files");
    save_window(&window, &directory.join("thread-details.png"));
    assert_eq!(label(&window, "detail-run-script"), "Run Build");
    press(&window, "detail-script-picker");
    after(0, move |step| script_picker(step, directory));
}

fn script_picker(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| script_picker(step, directory));
    }
    let window = test_window();
    let list = control(&window, "detail-script-options");
    assert!(window.firstResponder().as_deref() == Some(&*list));
    save_window(&window, &directory.join("thread-scripts.png"));
    super::mac::send_key(
        &window,
        "\u{1b}",
        53,
        objc2_app_kit::NSEventModifierFlags::empty(),
    );
    let picker = control(&window, "detail-script-picker");
    assert!(window.firstResponder().as_deref() == Some(&*picker));
    press(&window, "detail-script-picker");
    super::mac::send_key(
        &window,
        "\u{f701}",
        125,
        objc2_app_kit::NSEventModifierFlags::Function,
    );
    super::mac::enter(&window);
    after(0, move |step| script_manager(step, directory));
}

fn script_manager(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| script_manager(step, directory));
    }
    let window = test_window();
    let list = control(&window, "script-list");
    assert!(window.firstResponder().as_deref() == Some(&*list));
    super::mac::enter(&window);
    after(0, move |step| script_form(step, directory));
}

fn script_form(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| script_form(step, directory));
    }
    let window = test_window();
    let field = control(&window, "script-name");
    let field = field
        .downcast_ref::<objc2_app_kit::NSTextField>()
        .expect("script name field");
    assert_eq!(field.stringValue().to_string(), "Build");
    assert!(field.currentEditor().is_some());
    let enabled = |key| {
        control(&window, key)
            .downcast_ref::<objc2_app_kit::NSButton>()
            .expect("script switch")
            .isEnabled()
    };
    assert!(!enabled("script-setup"));
    press(&window, "script-create");
    assert!(enabled("script-setup"));
    press(&window, "script-setup");
    press(&window, "script-settle");
    press(&window, "script-stop");
    save_window(&window, &directory.join("thread-script-editor.png"));
    press(&window, "script-create");
    assert!(!enabled("script-setup"));
    press(&window, "script-cancel");
    press(&window, "script-close");
    press(&window, "details-toggle");
    press(&window, "detail-editor-picker");
    after(0, move |step| editor_picker(step, directory));
}

fn editor_picker(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| editor_picker(step, directory));
    }
    let window = test_window();
    let list = control(&window, "detail-editors");
    assert!(window.firstResponder().as_deref() == Some(&*list));
    save_window(&window, &directory.join("thread-editors.png"));
    super::mac::send_key(
        &window,
        "\u{1b}",
        53,
        objc2_app_kit::NSEventModifierFlags::empty(),
    );
    let picker = control(&window, "detail-editor-picker");
    assert!(window.firstResponder().as_deref() == Some(&*picker));
    assert_eq!(OPENS.load(Ordering::SeqCst), 0);
    press(&window, "detail-open-editor");
    super::mac::enter(&window);
    after(0, move |step| opened(step, directory));
}

fn opened(step: usize, directory: PathBuf) {
    if step < 100
        && (OPENS.load(Ordering::SeqCst) == 0
            || find_control(&test_window(), "dismiss-notice").is_none())
    {
        return after(step, move |step| opened(step, directory));
    }
    assert_eq!(OPENS.load(Ordering::SeqCst), 1);
    let window = test_window();
    assert!(find_control(&window, "detail-open-editor").is_none());
    press(&window, "details-toggle");
    let primary = control(&window, "detail-open-editor");
    let primary = primary
        .downcast_ref::<objc2_app_kit::NSButton>()
        .expect("editor button");
    assert_eq!(
        primary.attributedTitle().string().to_string(),
        "Open in Zed"
    );
    assert!(primary.isEnabled());
    save_window(&window, &directory.join("thread-remembered-editor.png"));
    press(&window, "detail-branch");
    after(0, move |step| picker(step, directory));
}

fn picker(step: usize, directory: PathBuf) {
    if step < 10 {
        return after(step, move |step| picker(step, directory));
    }
    let window = test_window();
    let list = control(&window, "detail-branches");
    assert!(find_control(&window, "branch-menu").is_none());
    assert!(list.window().is_some());
    save_window(&window, &directory.join("thread-branches.png"));
    let escape = || {
        super::mac::send_key(
            &window,
            "\u{1b}",
            53,
            objc2_app_kit::NSEventModifierFlags::empty(),
        )
    };
    escape();
    assert!(find_control(&window, "detail-branches").is_none());
    let button = control(&window, "detail-branch");
    assert!(
        window.firstResponder().as_deref() == Some(&*button),
        "Escape should return to the branch button"
    );
    press(&window, "detail-changes");
    after(0, move |step| changes(step, directory));
}

fn changes(step: usize, directory: PathBuf) {
    if step < 20 {
        return after(step, move |step| changes(step, directory));
    }
    let window = test_window();
    assert!(find_control(&window, "detail-branch").is_none());
    assert!(find_control(&window, "panel-scope").is_some());
    save_window(&window, &directory.join("thread-changes.png"));
    press(&window, "panel-close");
    press(&window, "details-toggle");
    press(&window, "detail-environment");
    assert!(find_control(&window, "workspace-menu").is_some());
    super::mac::send_key(
        &window,
        "\u{1b}",
        53,
        objc2_app_kit::NSEventModifierFlags::empty(),
    );
    assert!(find_control(&window, "workspace-menu").is_none());
    press(&window, "composer-branch");
    after(0, move |step| menu(step, directory));
}

fn menu(step: usize, directory: PathBuf) {
    if step < 20 {
        return after(step, move |step| menu(step, directory));
    }
    let window = test_window();
    assert!(
        find_control(&window, "branch-menu").is_some(),
        "the switcher opens"
    );
    assert!(
        NSAccessibility::isAccessibilityExpanded(&*control(&window, "composer-branch")),
        "branch menu should report expanded"
    );
    save_window(&window, &directory.join("composer-branch-menu.png"));
    press(&window, "composer-branch");
    let editor: Retained<NSTextView> = draft(&window);
    assert!(window.makeFirstResponder(Some(&editor)));
    // SAFETY: The editor is a live NSTextView on the main thread and (0, 0) is a valid range in its empty storage.
    unsafe {
        editor.insertText_replacementRange(&NSString::from_str("#"), NSRange::new(0, 0));
    }
    after(0, move |step| pulls(step, directory));
}

fn pulls(step: usize, directory: PathBuf) {
    if step < 30 {
        return after(step, move |step| pulls(step, directory));
    }
    let window = test_window();
    assert!(
        find_control(&window, "branch-menu").is_none(),
        "the switcher closed"
    );
    assert!(
        find_control(&window, "draft-hints").is_some(),
        "# opens pull requests"
    );
    assert!(
        !NSAccessibility::isAccessibilityExpanded(&*control(&window, "composer-branch")),
        "branch menu should report collapsed"
    );
    save_window(&window, &directory.join("composer-pulls.png"));
    println!("AppKit branch chip, switcher, Edit paste routing and # pull requests passed");
    std::process::exit(0);
}

/// Open a project thread with a fake checkout and capture the branch chip,
/// the branch switcher and the # pull request menu in `directory`.
pub fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    std::fs::create_dir(&project)?;
    let project = std::fs::canonicalize(&project)?;
    let data = root.path().join("data");
    std::fs::create_dir(&data)?;
    let store = root.path().join("desktop-state.json");
    let state = serde_json::json!({
        "active_thread_id": "branch",
        "project_actions": {
            "":[{"id":"lint","name":"Lint","command":"pwd"}],
            (project.to_str().expect("project")):[{"id":"build","name":"Build","command":"pwd"}]
        },
        "threads": [{
            "id": "branch", "title": "Composer chips", "project_name": "Orchard",
            "project_path": project, "model_id": "claude-sonnet-4-6",
            "updated_at_ms": 1, "messages": []
        }]
    });
    std::fs::write(&store, serde_json::to_vec(&state)?)?;
    let model = desktop_with_files(
        Some(&data),
        Some(&project),
        "claude-sonnet-4-6".into(),
        |_| panic!("unexpected catalog request"),
        None,
        super::chat::with_tools(DesktopServices::from(FileStore::new(
            |_, _| Err("no uploads"),
            |_| false,
        )))
        .with_panel(Fake)
        .with_workspace_trust(Fake)
        .with_worktrees(Fake)
        .with_live_store(store)
        .with_git(Fake)
        .with_composer_hints(Fake),
        |_| panic!("unexpected submission"),
    )?;
    schedule_driver(true, move || chip(0, directory));
    let status = peel::run("Peel checks", 1280, 900, model);
    drop(root);
    status
}
