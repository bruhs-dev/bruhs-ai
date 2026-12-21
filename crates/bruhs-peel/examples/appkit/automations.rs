use super::{
    creation::{capture, replace, row_name, type_field},
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{
    delivery::writer_catalog::WriterCatalog,
    reactive::{ReactiveCommand, ReactiveRun, ReactiveSnapshot},
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    AutomationHost,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSAccessibility, NSEventModifierFlags as Mod, NSTableView, NSTextView};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const NAME: &str = "Morning orchard report";
const PROMPT: &str = "Summarize yesterday’s harvest and flag any trees that need attention.";
const DRAFT: &str = "Plan the spring harvest";

#[derive(Clone)]
struct Host {
    root: PathBuf,
    saved: Arc<Mutex<ReactiveSnapshot>>,
}
impl AutomationHost for Host {
    fn trusted(&self, project: &str) -> bool {
        self.root == Path::new(project)
    }
    fn models(&self, project: &str) -> Result<WriterCatalog, String> {
        assert!(self.trusted(project));
        Ok(WriterCatalog::saved_model_metadata())
    }
    fn runs(&self, _agent: &str) -> Result<Vec<ReactiveRun>, String> {
        Ok(vec![])
    }
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        Ok(self.saved.lock().expect("synthetic store lock").clone())
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        let ReactiveCommand::SaveScheduledTask {
            automation,
            enabled: false,
            signing_secret: None,
            destination: None,
        } = command
        else {
            panic!("unexpected request")
        };
        assert!(!automation.enabled() && !automation.subscription.auto_run);
        assert_eq!(automation.title(), NAME);
        assert_eq!(automation.agent.instructions, PROMPT);
        assert!(self.trusted(&automation.agent.project_path));
        let mut saved = self.saved.lock().expect("synthetic store lock");
        assert!(saved.subscriptions.is_empty());
        saved.agents.push(automation.agent);
        saved.sources.push(automation.source);
        saved.subscriptions.push(automation.subscription);
        Ok(saved.clone())
    }
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Chat,
    Workflows,
    List,
    Editor,
    Detail,
}

fn advance(step: Step, directory: &Path, host: &Host) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    let ready = match step {
        Step::Chat => "draft",
        Step::Workflows => "automation-empty",
        Step::List => "automation-new",
        Step::Editor => "automation-model",
        Step::Detail => "automation-toggle",
    };
    if find_control(window, ready).is_none() {
        return Some(step);
    }
    let escape = || send_key(window, "\u{1b}", 53, Mod::empty());
    match step {
        Step::Chat => {
            let chat = draft(window);
            assert!(window.makeFirstResponder(Some(&chat)));
            replace(&chat, DRAFT);
            assert!(shortcut(window, "k", 40, false));
            type_field(
                window,
                "command-query",
                "Search commands and threads",
                "permissions, jobs & audit",
            );
            let list = control(window, "command-results")
                .downcast::<NSTableView>()
                .expect("palette");
            assert!(row_name(&list, 0).contains("Agent workflows"));
            enter(window);
            Some(Step::Workflows)
        }
        Step::Workflows => {
            press(window, "automation-tab-grants");
            assert!(find_control(window, "automation-detail").is_some());
            press(window, "automation-tab-scheduled");
            Some(Step::List)
        }
        Step::List => {
            press(window, "automation-new");
            Some(Step::Editor)
        }
        Step::Editor => {
            type_field(window, "automation-title", "Task title", NAME);
            let field = control(window, "automation-prompt")
                .downcast::<NSTextView>()
                .expect("prompt");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*field)
                    .expect("accessible prompt label")
                    .to_string(),
                "Task prompt"
            );
            assert!(window.makeFirstResponder(Some(&field)));
            replace(&field, PROMPT);
            press(window, "automation-daily");
            capture(window, directory, "editor");
            press(window, "automation-review");
            let detail = control(window, "automation-review-detail")
                .downcast::<NSTextView>()
                .expect("review");
            assert!(detail
                .string()
                .to_string()
                .contains("Each event waits for your review"));
            capture(window, directory, "review");
            escape();
            let field = control(window, "automation-prompt")
                .downcast::<NSTextView>()
                .expect("retained prompt");
            assert_eq!(field.string().to_string(), PROMPT);
            assert!(host
                .snapshot()
                .expect("saved tasks")
                .subscriptions
                .is_empty());
            press(window, "automation-review");
            press(window, "automation-confirm");
            Some(Step::Detail)
        }
        Step::Detail => {
            let detail = control(window, "automation-detail")
                .downcast::<NSTextView>()
                .expect("task");
            assert!(detail.string().to_string().contains(NAME));
            assert_eq!(host.snapshot().expect("saved tasks").subscriptions.len(), 1);
            capture(window, directory, "detail");
            escape();
            let list = control(window, "automation-list")
                .downcast::<NSTableView>()
                .expect("tasks");
            let row = row_name(&list, 0);
            assert!(row.contains(NAME) && row.contains("Paused"), "{row}");
            assert_eq!(list.selectedRow(), 0);
            capture(window, directory, "list");
            enter(window);
            assert!(find_control(window, "automation-toggle").is_some());
            press(window, "automation-chat");
            assert_eq!(draft(window).string().to_string(), DRAFT);
            None
        }
    }
}

fn drive(
    root: bruhs_os::temp::TempDir,
    directory: PathBuf,
    host: Host,
    step: Step,
    deadline: Instant,
) {
    let result = std::panic::catch_unwind(|| {
        assert!(
            Instant::now() < deadline,
            "automation check stalled at {step:?}"
        );
        advance(step, &directory, &host)
    });
    if let Ok(Some(next)) = result {
        let delay = DispatchTime::try_from(Duration::from_millis(80)).expect("driver delay");
        DispatchQueue::main()
            .after(delay, move || drive(root, directory, host, next, deadline))
            .expect("schedule check");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit scheduled tasks passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&directory)?;
    let host = Host {
        root: project.canonicalize()?,
        saved: Arc::default(),
    };
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(root.path().join("desktop.json"))
        .with_automations(host.clone());
    let model = desktop_with_files(
        None,
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        drive(
            root,
            directory,
            host,
            Step::Chat,
            Instant::now() + Duration::from_secs(12),
        )
    });
    peel::run("Peel checks", 1280, 820, model)
}
