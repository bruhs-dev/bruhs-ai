use super::{
    creation::{capture, replace, row_name, type_field},
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::{
    delivery::writer_catalog::WriterCatalog,
    reactive::{ReactiveCommand, ReactiveRun, ReactiveSnapshot, TaskCheckout, TaskConversation},
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    AutomationHost,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEventModifierFlags as Mod, NSTableView, NSTextView,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[path = "automations/scheduled.rs"]
mod scheduled;

const NAME: &str = "Morning orchard report";
const PROMPT: &str = "Summarize yesterday’s harvest and flag any trees that need attention.";
const REPLY: &str = "Which trees need attention first?";
const DRAFT: &str = "Plan the spring harvest";

#[derive(Clone)]
pub(super) struct Host {
    root: PathBuf,
    saved: Arc<Mutex<ReactiveSnapshot>>,
}
pub(super) fn scheduled_host(root: PathBuf) -> Host {
    Host {
        root,
        saved: Arc::new(Mutex::new(ReactiveSnapshot {
            selected_task_threads: Some(Default::default()),
            ..Default::default()
        })),
    }
}
impl AutomationHost for Host {
    fn trusted(&self, project: &str) -> bool {
        self.root == Path::new(project)
    }
    fn task_threads(
        &self,
        project: &str,
        query: &str,
    ) -> Result<Vec<bruhs_models::reactive::TaskThreadChoice>, String> {
        assert!(self.trusted(project));
        let model = WriterCatalog::saved_model_metadata().models[0].id.clone();
        Ok([
            ("june", "June notes"),
            ("early", "Harvest · early"),
            ("late", "Harvest · late 🍎"),
        ]
        .into_iter()
        .filter(|(_, title)| title.to_lowercase().contains(&query.to_lowercase()))
        .map(|(id, title)| bruhs_models::reactive::TaskThreadChoice {
            thread_id: bruhs_models::ids::ThreadId::try_from(id).expect("synthetic thread ID"),
            agent_id: id.into(),
            title: title.into(),
            desktop_model: Some(model.clone()),
            agent_model: None,
            checkout: TaskCheckout::Project,
        })
        .collect())
    }
    fn base_branches(&self, project: &str) -> Result<Vec<String>, String> {
        assert!(self.trusted(project));
        Ok(vec![
            "main".into(),
            "release/🍎".into(),
            "release/winter".into(),
        ])
    }
    fn models(&self, project: &str) -> Result<WriterCatalog, String> {
        assert!(self.trusted(project));
        Ok(WriterCatalog::saved_model_metadata())
    }
    fn scheduled_thread_runs(
        &self,
        agent: &str,
        thread: &str,
        before: Option<&str>,
    ) -> Result<Vec<ReactiveRun>, String> {
        assert!(before.is_none());
        let saved = self.snapshot()?;
        assert_eq!(agent, saved.agents[0].id);
        assert_eq!(thread, "synthetic-thread");
        Ok(saved.runs.into_iter().rev().collect())
    }
    fn runs(&self, agent: &str) -> Result<Vec<ReactiveRun>, String> {
        let snapshot = self.snapshot()?;
        assert_eq!(agent, snapshot.agents[0].id);
        let run = |subscription: &str, result: &str| {
            serde_json::from_value(serde_json::json!({
                "id":subscription,"agent_id":agent,"subscription_id":subscription,
                "status":"completed","thread_id":"synthetic-thread","prompt":"private input",
                "created_at":1000,"updated_at":2000,"not_before":1000,"result":result
            }))
            .expect("fixture run")
        };
        Ok(vec![
            run(&snapshot.subscriptions[0].id, "The orchard is ready."),
            run("other", "private sibling result"),
        ])
    }
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        Ok(self.saved.lock().expect("synthetic store lock").clone())
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        let mut saved = self.saved.lock().expect("synthetic store lock");
        if let ReactiveCommand::Apply {
            change: bruhs_models::reactive::ReactiveChange::DeleteSubscription { id },
        } = command
        {
            assert_eq!(id, saved.subscriptions[0].id);
            saved.subscriptions.remove(0);
            return Ok(saved.clone());
        }
        if let ReactiveCommand::ChatInTaskThread {
            task_id,
            thread_id,
            message,
        } = command
        {
            assert_eq!(saved.runs.len(), 1);
            assert_eq!(saved.task_threads.get(&task_id), Some(&thread_id));
            assert_eq!(message, REPLY);
            let run=serde_json::from_value(serde_json::json!({
                "id":"reply", "agent_id":saved.agents[0].id, "subscription_id":task_id,
                "thread_id":thread_id, "owner_message":message, "prompt":message,
                "trigger":{"type":"chat"}, "status":"queued", "created_at":1780315200001_i64,"updated_at":1780315200001_i64,"not_before":1780315200001_i64
            })).expect("synthetic reply");
            saved.runs.push(run);
            return Ok(saved.clone());
        }
        if let ReactiveCommand::RunScheduledTask { id, run_id } = command {
            assert!(saved.runs.is_empty());
            assert_eq!(id, saved.subscriptions[0].id);
            assert!(!saved.subscriptions[0].enabled);
            let run = serde_json::from_value(serde_json::json!({
                "id":run_id,"agent_id":saved.agents[0].id,"subscription_id":id,
                "trigger":{"type":"manual_task"},"status":"queued","thread_id":"synthetic-thread",
                "prompt":PROMPT,"created_at":1780315200000_i64,"updated_at":1780315200000_i64,"not_before":1780315200000_i64
            }))
            .expect("manual run");
            saved.task_threads.insert(
                id,
                bruhs_models::ids::ThreadId::try_from("synthetic-thread").expect("fixture thread"),
            );
            saved.runs.push(run);
            return Ok(saved.clone());
        }
        if let ReactiveCommand::SetAutomationEnabled { id, enabled } = command {
            assert_eq!(id, saved.subscriptions[0].id);
            assert_ne!(saved.subscriptions[0].enabled, enabled);
            saved.subscriptions[0].enabled = enabled;
            if enabled {
                saved.agents[0].enabled = true;
                saved.sources[0].enabled = true;
            }
            return Ok(saved.clone());
        }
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
        assert_eq!(
            automation.subscription.task_conversation,
            TaskConversation::Continue
        );
        assert_eq!(
            automation.subscription.task_checkout,
            TaskCheckout::Worktree {
                base_branch: "release/winter".into(),
                start_from_remote: false
            }
        );
        assert_eq!(automation.agent.instructions, PROMPT);
        assert!(self.trusted(&automation.agent.project_path));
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
    Small,
    Branches,
    Threads,
    Detail,
    QuickReview,
    QuickResume,
    QuickPause,
    QuickHistory,
    Running,
    History,
    Paused,
    Manual,
    Thread,
    Draft,
    Sent,
    Replied,
    Reopened,
    Deleted,
}

fn advance(step: Step, directory: &Path, host: &Host) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    let ready = match step {
        Step::Chat => "draft",
        Step::Workflows => "automation-empty",
        Step::List => "automation-new",
        Step::Editor => "automation-model",
        Step::Small => "automation-choose-base",
        Step::Branches => "automation-branches",
        Step::Threads => "automation-threads",
        Step::Detail | Step::Running | Step::Paused | Step::Manual => "automation-toggle",
        Step::QuickReview => "automation-confirm",
        Step::History | Step::QuickHistory => "automation-detail",
        Step::Thread | Step::Draft | Step::Sent | Step::Replied => "automation-message",
        Step::Reopened | Step::QuickResume | Step::QuickPause => "automation-list",
        Step::Deleted => "automation-empty",
    };
    if find_control(window, ready).is_none() || find_control(window, "automation-loading").is_some()
    {
        return Some(step);
    }
    if find_control(window, "automation-thread-loading").is_some() {
        return Some(step);
    }
    let escape = || send_key(window, "\u{1b}", 53, Mod::empty());
    let title = |key| {
        control(window, key)
            .downcast::<NSButton>()
            .expect("action")
            .title()
            .to_string()
    };
    let enabled = || host.snapshot().expect("saved state").subscriptions[0].enabled;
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
            let tabs = ["automation-tab-grants", "automation-tab-scheduled"];
            super::limits::semantics::check_selected(window, &tabs, tabs[0]);
            press(window, tabs[1]);
            super::limits::semantics::check_selected(window, &tabs, tabs[1]);
            let refresh = control(window, "automation-reload");
            assert!(window.makeFirstResponder(Some(&refresh)));
            capture(window, directory, "workflows");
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
            press(window, "automation-every");
            type_field(window, "automation-time", "Every (minutes)", "1.25");
            press(window, "automation-once");
            press(window, "automation-every");
            let interval = control(window, "automation-time")
                .downcast::<objc2_app_kit::NSTextField>()
                .expect("interval");
            assert_eq!(interval.stringValue().to_string(), "1.25");
            press(window, "automation-daily");
            type_field(window, "automation-time", "Times (HH:MM)", "08:15, 16:45");
            let friday = control(window, "automation-fri")
                .downcast::<NSButton>()
                .expect("Friday");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*friday)
                    .expect("accessible Friday label")
                    .to_string(),
                "Friday"
            );
            assert!(window.makeFirstResponder(Some(&friday)));
            send_key(window, "\u{f703}", 124, Mod::empty());
            assert!(
                window.firstResponder().as_deref() == Some(&*control(window, "automation-sat"))
            );
            send_key(window, " ", 49, Mod::empty());
            capture(window, directory, "editor");
            let base = control(window, "automation-base");
            assert!(window.makeFirstResponder(Some(&base)));
            type_field(window, "automation-base", "Base branch", "bad..name");
            press(window, "automation-review");
            control(window, "automation-form-error");
            assert!(window.makeFirstResponder(Some(&base)));
            type_field(window, "automation-base", "Base branch", "release");
            window.setContentSize(objc2_foundation::NSSize::new(640., 480.));
            Some(Step::Small)
        }
        Step::Small => {
            let base = control(window, "automation-base");
            assert!(window.makeFirstResponder(Some(&base)));
            send_key(window, "\t", 48, Mod::Shift);
            let chooser = control(window, "automation-choose-base")
                .downcast::<NSButton>()
                .expect("branch picker button");
            assert!(window.firstResponder().as_deref() == Some(&*chooser));
            super::creation::assert_visible(&chooser, "base branch button");
            super::creation::assert_visible(&control(window, "automation-review"), "review");
            assert_eq!(title("automation-choose-base"), "Choose base branch");
            let required = chooser.cell().expect("branch button cell").cellSize().width;
            assert!(
                chooser.bounds().size.width >= required,
                "Choose base branch needs {required} points"
            );
            capture(window, directory, "short");
            send_key(window, " ", 49, Mod::empty());
            type_field(
                window,
                "automation-search-base",
                "Search base branches",
                "RELEASE/",
            );
            Some(Step::Branches)
        }
        Step::Branches => {
            let list = control(window, "automation-branches")
                .downcast::<NSTableView>()
                .expect("branch list");
            assert_eq!(list.numberOfRows(), 2);
            assert_eq!(list.selectedRow(), 0);
            send_key(window, "\u{f701}", 125, Mod::empty());
            assert_eq!(list.selectedRow(), 1);
            capture(window, directory, "branches");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            enter(window);
            assert!(find_control(window, "automation-branches").is_none());
            let destination = control(window, "automation-destination");
            assert!(window.makeFirstResponder(Some(&destination)));
            send_key(window, " ", 49, Mod::empty());
            let modes = control(window, "automation-destinations")
                .downcast::<NSTableView>()
                .expect("destination list");
            assert_eq!(modes.numberOfRows(), 4);
            assert_eq!(modes.selectedRow(), 0);
            send_key(window, "\u{f701}", 125, Mod::empty());
            assert_eq!(modes.selectedRow(), 1);
            let last = modes.rectOfRow(3);
            let visible = modes.visibleRect();
            assert!(
                visible.origin.y <= modes.rectOfRow(0).origin.y + 1.
                    && last.origin.y + last.size.height
                        <= visible.origin.y + visible.size.height + 1.,
                "All four conversation modes must be visible"
            );
            capture(window, directory, "destinations");
            enter(window);
            assert!(title("automation-destination").contains(TaskConversation::Continue.label()));
            window.setContentSize(objc2_foundation::NSSize::new(640., 480.));
            let thread = control(window, "automation-thread");
            assert!(window.makeFirstResponder(Some(&thread)));
            send_key(window, " ", 49, Mod::empty());
            type_field(
                window,
                "automation-thread-query",
                "Search project threads",
                "HARVEST",
            );
            Some(Step::Threads)
        }
        Step::Threads => {
            let list = control(window, "automation-threads")
                .downcast::<NSTableView>()
                .expect("thread list");
            assert_eq!(list.numberOfRows(), 2);
            assert_eq!(list.selectedRow(), 0);
            send_key(window, "\u{f701}", 125, Mod::empty());
            assert_eq!(list.selectedRow(), 1);
            assert_eq!(
                list.accessibilityLabel()
                    .expect("thread list label")
                    .to_string(),
                "Project threads"
            );
            let cell = list
                .viewAtColumn_row_makeIfNecessary(0, 1, true)
                .expect("selected thread");
            assert!(
                cell.subviews().to_vec().iter().any(|child| {
                    child
                        .downcast_ref::<objc2_app_kit::NSTextField>()
                        .is_some_and(|label| {
                            label.isAccessibilityElement()
                                && label.stringValue().to_string().contains("Harvest · late")
                        })
                }),
                "Missing accessible thread title"
            );
            capture(window, directory, "threads");
            enter(window);
            assert!(title("automation-thread").contains("Harvest · late"));
            assert!(find_control(window, "automation-base").is_none());
            press(window, "automation-review");
            let review = control(window, "automation-review-detail")
                .downcast::<NSTextView>()
                .expect("review");
            assert!(review.string().to_string().contains("Harvest · late 🍎"));
            assert!(review.string().to_string().contains(PROMPT));
            capture(window, directory, "thread-review");
            assert!(host
                .snapshot()
                .expect("synthetic tasks")
                .subscriptions
                .is_empty());
            escape();
            press(window, "automation-thread");
            press(window, "automation-thread-clear");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            let remote = control(window, "automation-prefer-remote");
            assert_eq!(title("automation-prefer-remote"), "✓ Prefer remote");
            assert!(window.makeFirstResponder(Some(&remote)));
            send_key(window, " ", 49, Mod::empty());
            assert_eq!(title("automation-prefer-remote"), "Prefer remote");
            capture(window, directory, "local");
            press(window, "automation-checkout-existing");
            let path = control(window, "automation-path");
            assert!(window.makeFirstResponder(Some(&path)));
            type_field(
                window,
                "automation-path",
                "Checkout path",
                "/synthetic/registered",
            );
            capture(window, directory, "checkout");
            press(window, "automation-checkout-project");
            control(window, "automation-shared");
            press(window, "automation-checkout-worktree");
            press(window, "automation-review");
            let detail = control(window, "automation-review-detail")
                .downcast::<NSTextView>()
                .expect("review");
            assert!(detail
                .string()
                .to_string()
                .contains("Each event waits for your review"));
            assert!(detail
                .string()
                .to_string()
                .contains("Mon, Tue, Wed, Thu, Fri, Sat at 08:15, 16:45"));
            assert!(detail
                .string()
                .to_string()
                .contains("release/winter (use local)"));
            assert!(detail
                .string()
                .to_string()
                .contains(TaskConversation::Continue.label()));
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
            assert!(window.makeFirstResponder(Some(&list)));
            let switch = scheduled::check_list(window, false, None);
            let target = switch.cell().expect("exposed switch cell");
            let _ = target.accessibilityPerformPress();
            Some(Step::QuickReview)
        }
        Step::QuickReview => {
            assert_eq!(title("automation-confirm"), "Resume");
            assert!(!enabled());
            let cancel = control(window, "automation-cancel");
            assert!(window.firstResponder().as_deref() == Some(&*cancel));
            capture(window, directory, "list-resume-review");
            escape();
            assert!(!enabled());
            assert!(
                window.firstResponder().as_deref() == Some(&*control(window, "automation-list"))
            );
            scheduled::check_list(window, false, None);
            send_key(window, " ", 49, Mod::empty());
            assert_eq!(title("automation-confirm"), "Resume");
            assert!(!enabled());
            press(window, "automation-confirm");
            Some(Step::QuickResume)
        }
        Step::QuickResume => {
            assert!(enabled());
            assert!(
                window.firstResponder().as_deref() == Some(&*control(window, "automation-list"))
            );
            let switch = scheduled::check_list(window, true, None);
            capture(window, directory, "active-list");
            scheduled::click(window, &switch);
            assert_eq!(title("automation-confirm"), "Pause");
            assert!(enabled());
            escape();
            assert!(enabled());
            scheduled::check_list(window, true, None);
            scheduled::pause_from_menu(window);
            assert_eq!(title("automation-confirm"), "Pause");
            assert!(enabled());
            press(window, "automation-confirm");
            Some(Step::QuickPause)
        }
        Step::QuickPause => {
            assert!(!enabled());
            assert!(
                window.firstResponder().as_deref() == Some(&*control(window, "automation-list"))
            );
            scheduled::check_list(window, false, None);
            send_key(window, "\r", 36, Mod::Shift);
            Some(Step::QuickHistory)
        }
        Step::QuickHistory => {
            let history = control(window, "automation-detail")
                .downcast::<NSTextView>()
                .expect("direct history");
            let text = history.string().to_string();
            assert!(text.contains("The orchard is ready.") && !text.contains("private"));
            capture(window, directory, "list-history");
            escape();
            assert!(
                window.firstResponder().as_deref() == Some(&*control(window, "automation-list"))
            );
            enter(window);
            assert_eq!(title("automation-toggle"), "Resume");
            press(window, "automation-toggle");
            assert_eq!(title("automation-confirm"), "Resume");
            capture(window, directory, "resume");
            escape();
            assert!(!enabled());
            press(window, "automation-toggle");
            press(window, "automation-confirm");
            Some(Step::Running)
        }
        Step::Running => {
            assert!(enabled());
            assert_eq!(title("automation-toggle"), "Pause");
            capture(window, directory, "running");
            press(window, "automation-history");
            Some(Step::History)
        }
        Step::History => {
            let detail = control(window, "automation-detail")
                .downcast::<NSTextView>()
                .expect("history");
            assert_eq!(
                NSAccessibility::accessibilityLabel(&*detail)
                    .expect("history label")
                    .to_string(),
                "History"
            );
            let text = detail.string().to_string();
            assert!(
                text.contains("The orchard is ready.") && !text.contains("private"),
                "{text}"
            );
            assert_eq!(title("automation-history"), "Details");
            assert!(find_control(window, "automation-toggle").is_none());
            capture(window, directory, "history");
            press(window, "automation-history");
            press(window, "automation-toggle");
            assert_eq!(title("automation-confirm"), "Pause");
            capture(window, directory, "pause");
            assert!(enabled());
            press(window, "automation-confirm");
            Some(Step::Paused)
        }
        Step::Paused => {
            assert!(!enabled());
            assert_eq!(title("automation-toggle"), "Resume");
            window.setContentSize(objc2_foundation::NSSize::new(640., 480.));
            let action = control(window, "automation-run");
            assert_eq!(title("automation-run"), "Run now");
            assert!(window.makeFirstResponder(Some(&action)));
            send_key(window, " ", 49, Mod::empty());
            assert_eq!(title("automation-confirm"), "Run now");
            let detail = control(window, "automation-review-detail")
                .downcast::<NSTextView>()
                .expect("review");
            let text = detail.string().to_string();
            assert!(text.contains(NAME) && text.contains("leave the schedule paused"));
            capture(window, directory, "run-review");
            escape();
            assert!(host.snapshot().expect("synthetic tasks").runs.is_empty());
            press(window, "automation-run");
            let confirm = control(window, "automation-confirm");
            assert!(window.makeFirstResponder(Some(&confirm)));
            send_key(window, " ", 49, Mod::empty());
            Some(Step::Manual)
        }
        Step::Manual => {
            assert!(!enabled());
            assert_eq!(host.snapshot().expect("synthetic tasks").runs.len(), 1);
            let detail = control(window, "automation-detail")
                .downcast::<NSTextView>()
                .expect("run receipt");
            let text = detail.string().to_string();
            assert!(text.contains("Queued") && !text.contains("private input"));
            capture(window, directory, "run-receipt");
            escape();
            scheduled::check_list(window, false, Some("Queued"));
            capture(window, directory, "compact-queued");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            scheduled::check_list(window, false, Some("Queued"));
            capture(window, directory, "queued");
            window.setContentSize(objc2_foundation::NSSize::new(640., 480.));
            enter(window);
            press(window, "automation-open-thread");
            Some(Step::Thread)
        }
        Step::Thread => {
            let field = control(window, "automation-message")
                .downcast::<NSTextView>()
                .expect("composer");
            assert!(window.firstResponder().as_deref() == Some(&*field));
            replace(&field, REPLY);
            capture(window, directory, "thread-draft");
            escape();
            let open = control(window, "automation-open-thread");
            assert!(window.firstResponder().as_deref() == Some(&*open));
            send_key(window, " ", 49, Mod::empty());
            Some(Step::Draft)
        }
        Step::Draft => {
            let field = control(window, "automation-message")
                .downcast::<NSTextView>()
                .expect("restored draft");
            assert_eq!(field.string().to_string(), REPLY);
            assert!(window.makeFirstResponder(Some(&field)));
            enter(window);
            Some(Step::Sent)
        }
        Step::Sent => {
            if title("automation-thread-send") == "Sending…" {
                return Some(step);
            }
            assert_eq!(host.snapshot().expect("sent reply").runs.len(), 2);
            assert!(!enabled());
            let transcript = control(window, "automation-messages")
                .downcast::<NSTextView>()
                .expect("conversation")
                .string()
                .to_string();
            assert_eq!(transcript.matches(REPLY).count(), 1, "{transcript}");
            assert!(transcript.contains(PROMPT));
            assert!(!transcript.contains("private sibling result"));
            assert_eq!(transcript.matches("Waiting for a reply").count(), 2);
            capture(window, directory, "thread-reply");
            let field = control(window, "automation-message")
                .downcast::<NSTextView>()
                .expect("composer");
            assert!(window.firstResponder().as_deref() == Some(&*field));
            replace(&field, "Which row?");
            let mut saved = host.saved.lock().expect("synthetic store");
            for run in &mut saved.runs {
                run.status = bruhs_models::reactive::RunStatus::Completed;
            }
            saved.runs[1].result = Some("Check the three trees near the gate.".into());
            drop(saved);
            Some(Step::Replied)
        }
        Step::Replied => {
            let transcript = control(window, "automation-messages")
                .downcast::<NSTextView>()
                .expect("updated conversation")
                .string()
                .to_string();
            if !transcript.contains("near the gate") {
                return Some(step);
            }
            assert!(!transcript.contains("Waiting for a reply"));
            assert_eq!(transcript.matches(REPLY).count(), 1);
            let field = control(window, "automation-message")
                .downcast::<NSTextView>()
                .expect("draft after update");
            assert_eq!(field.string().to_string(), "Which row?");
            assert!(window.firstResponder().as_deref() == Some(&*field));
            capture(window, directory, "thread-updated");
            press(window, "automation-thread-back");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
            press(window, "automation-chat");
            assert_eq!(draft(window).string().to_string(), DRAFT);
            assert!(shortcut(window, ",", 43, false));
            press(window, "settings-scheduled");
            Some(Step::Reopened)
        }
        Step::Reopened => {
            let rows = control(window, "automation-list")
                .downcast::<NSTableView>()
                .expect("reopened tasks");
            assert_eq!(rows.numberOfRows(), 1);
            let row = row_name(&rows, 0);
            assert!(row.contains(NAME) && row.contains("Paused"), "{row}");
            scheduled::check_list(window, false, Some("Draft ready"));
            capture(window, directory, "settings-reopened");
            window.setContentSize(objc2_foundation::NSSize::new(640., 480.));
            scheduled::check_list(window, false, Some("Draft ready"));
            capture(window, directory, "compact-reopened");
            assert!(window.makeFirstResponder(Some(&rows)));
            enter(window);
            press(window, "automation-delete");
            let cancel = control(window, "automation-cancel");
            assert!(window.firstResponder().as_deref() == Some(&*cancel));
            capture(window, directory, "delete-review");
            enter(window);
            assert!(find_control(window, "automation-confirm").is_none());
            assert_eq!(
                host.snapshot()
                    .expect("synthetic store")
                    .subscriptions
                    .len(),
                1
            );
            press(window, "automation-delete");
            press(window, "automation-confirm");
            Some(Step::Deleted)
        }
        Step::Deleted => {
            let saved = host.snapshot().expect("synthetic store");
            assert!(saved.subscriptions.is_empty());
            assert_eq!(saved.agents.len(), 1);
            assert_eq!(saved.runs.len(), 2);
            capture(window, directory, "delete-empty");
            window.setContentSize(objc2_foundation::NSSize::new(1280., 820.));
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
    let host = scheduled_host(project.canonicalize()?);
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
            Instant::now() + Duration::from_secs(20),
        )
    });
    peel::run("Peel checks", 1280, 820, model)
}
