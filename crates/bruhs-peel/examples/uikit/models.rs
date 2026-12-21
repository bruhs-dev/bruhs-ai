use super::{
    connections::{hold, select},
    control, editor,
    preferences::{activate, button, spoken},
    row, DRAFT,
};
use crate::catalog::{history, threads};
use bruhs_models::{
    agent::AgentProvider,
    mobile::{MobileAction, MobileScope, MobileThreadState},
    runtime_models::ModelChoice,
};
use bruhs_peel::companion::{
    commands::Outcome,
    pages::{Data, Drafts, Request},
    paired::{Catalog, Computer, Failure, Launch, Paired},
};
use objc2::{sel, MainThreadOnly};
use objc2_foundation::{NSIndexPath, NSObjectProtocol, NSString};
use objc2_ui_kit::*;
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

static HISTORY: AtomicUsize = AtomicUsize::new(0);
static LOOKUPS: AtomicUsize = AtomicUsize::new(0);
static CHANGES: AtomicUsize = AtomicUsize::new(0);
const CURRENT: &str = "gpt-5.4";

pub(super) fn mode() -> Option<&'static str> {
    ["model-current", "model-empty", "model-failed", "model-busy"]
        .into_iter()
        .find(|m| std::env::args().any(|arg| arg.strip_prefix("--") == Some(*m)))
}

fn choices() -> Vec<ModelChoice> {
    [
        ("claude-sonnet", "Claude Sonnet", AgentProvider::Claude),
        (CURRENT, "GPT-5.4", AgentProvider::Codex),
        ("cursor/default", "Computer default", AgentProvider::Cursor),
        (
            "codex-review",
            "Code review for the weekend guide",
            AgentProvider::Codex,
        ),
    ]
    .into_iter()
    .map(|(id, label, provider)| ModelChoice {
        id: id.into(),
        label: label.into(),
        provider,
    })
    .collect()
}

pub(super) fn app(mode: &'static str) -> Paired {
    let laptop = move || {
        Computer::new("Test laptop".into(), move || {
            let mut connection = crate::ios::read_only();
            connection.device.scopes.insert(MobileScope::Prompt);
            connection.drafts = Some(Drafts {
                values: Default::default(),
                save: Arc::new(move |id, draft| {
                    assert_eq!(mode, "model-current");
                    assert_eq!(id, "phone-1");
                    assert_eq!(draft, DRAFT);
                    Ok(())
                }),
            });
            connection.read = Arc::new(move |request| {
                assert!(matches!(request, Request::ThreadModels(ref id) if id == "phone-1"));
                let count = LOOKUPS.fetch_add(1, Ordering::SeqCst);
                assert!(count < 2 && mode != "model-busy", "unexpected model lookup");
                match (mode, count) {
                    ("model-failed", 0) => Err(Failure::Unavailable),
                    ("model-empty", 0) => Ok(Data::Models(vec![])),
                    _ => Ok(Data::Models(choices())),
                }
            });
            connection.submit = Some(Arc::new(move |action| {
                assert_eq!(mode, "model-current");
                assert_eq!(
                    action,
                    MobileAction::SetModel {
                        thread_id: "phone-1".into(),
                        expected_model: CURRENT.into(),
                        model: "claude-sonnet".into()
                    }
                );
                assert_eq!(CHANGES.fetch_add(1, Ordering::SeqCst), 0);
                Ok(Outcome::Rejected)
            }));
            let mut page = history(threads().remove(1));
            page.thread.title = "Check the guide".into();
            page.thread.state = if mode == "model-busy" {
                MobileThreadState::Running
            } else {
                MobileThreadState::Idle
            };
            page.model = CURRENT.into();
            page.thread.model = page.model.clone();
            page.messages.truncate(1);
            let prompt = &mut page.messages[0];
            prompt.text = "Prepare the weekend guide.".into();
            prompt.full_bytes = prompt.text.len();
            Ok(Catalog::new(
                vec![page.thread.clone()],
                Default::default(),
                move |id, before| {
                    HISTORY.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(id, page.thread.id);
                    assert!(before.is_none());
                    Ok(page.clone())
                },
            )
            .with_connection(connection))
        })
    };
    Paired::new(move || Ok(vec![laptop()])).with_restore(move || Ok(Launch::Resume(laptop())))
}

#[derive(Clone, Copy)]
enum Stage {
    Directory,
    Thread,
    Opened(Instant),
    Choices,
    Again,
    Keyboard(Instant),
    Change,
    Closed,
}

fn expanded(root: &UIView, open: bool) {
    let view = button(root, "thread-model");
    assert_eq!(spoken(root, "thread-model"), "Thread model, GPT-5.4");
    if view.respondsToSelector(sel!(accessibilityExpandedStatus)) {
        assert_eq!(
            view.accessibilityExpandedStatus(root.mtm()),
            if open {
                UIAccessibilityExpandedStatus::Expanded
            } else {
                UIAccessibilityExpandedStatus::Collapsed
            }
        );
    }
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    thread_local! {static STAGE:Cell<Stage>=const{Cell::new(Stage::Directory)};}
    let next = match STAGE.get() {
        Stage::Directory => {
            let table = control(root, "working")
                .or_else(|| control(root, "results"))?
                .downcast::<UITableView>()
                .ok()?;
            select(&table, table.numberOfRowsInSection(0) - 1);
            Stage::Thread
        }
        Stage::Thread => {
            control(root, "history")?;
            if button(root, "thread-model").isEnabled() {
                activate(root, "thread-model");
            }
            Stage::Opened(Instant::now())
        }
        Stage::Opened(start) => {
            if start.elapsed() < Duration::from_millis(350)
                || control(root, "models-loading").is_some()
                || (mode == "model-busy" && HISTORY.load(Ordering::SeqCst) < 2)
            {
                return None;
            }
            if hold("MODEL_READY", "--capture-models", mode) {
                return None;
            }
            assert_eq!(spoken(root, "models-heading"), "Thread model");
            expanded(root, true);
            if mode == "model-busy" {
                println!(
                    "MODEL_BUSY history={} lookups={}",
                    HISTORY.load(Ordering::SeqCst),
                    LOOKUPS.load(Ordering::SeqCst)
                );
                assert!(spoken(root, "model-status").contains("idle"));
                assert!(control(root, "retry-models").is_none());
                activate(root, "close-models");
                Stage::Closed
            } else {
                if mode != "model-current" {
                    assert!(control(root, "thread-models").is_none());
                    activate(root, "retry-models");
                }
                Stage::Choices
            }
        }
        Stage::Choices => {
            let table = control(root, "thread-models")?
                .downcast::<UITableView>()
                .ok()?;
            assert_eq!(table.numberOfRowsInSection(0), 4);
            let path = NSIndexPath::indexPathForRow_inSection(1, 0);
            table.scrollToRowAtIndexPath_atScrollPosition_animated(
                &path,
                UITableViewScrollPosition::Middle,
                false,
            );
            let current = row(&table, 1);
            let label = current
                .accessibilityLabel(root.mtm())
                .expect("selected model label")
                .to_string();
            println!("MODEL_SELECTED {mode} {label} {:?}", current.bounds().size);
            assert!(
                label.contains("GPT-5.4") && label.contains("Codex") && label.contains("Selected")
            );
            assert_eq!(
                table
                    .indexPathForSelectedRow()
                    .expect("model selection")
                    .row(),
                1
            );
            assert!(current.bounds().size.height >= 44.);
            select(&table, 1);
            if mode == "model-current" {
                Stage::Again
            } else {
                Stage::Closed
            }
        }
        Stage::Again => {
            assert!(control(root, "models-heading").is_none());
            expanded(root, false);
            assert_eq!(CHANGES.load(Ordering::SeqCst), 0);
            let field = editor(root, "message");
            assert!(field.becomeFirstResponder());
            field.insertText(&NSString::from_str(DRAFT));
            Stage::Keyboard(Instant::now())
        }
        Stage::Keyboard(start) => {
            if start.elapsed() < Duration::from_millis(700) {
                return None;
            }
            let field = editor(root, "message");
            assert!(field.isFirstResponder());
            assert_eq!(field.text().to_string(), DRAFT);
            activate(root, "thread-model");
            Stage::Change
        }
        Stage::Change => {
            let table = control(root, "thread-models")?
                .downcast::<UITableView>()
                .ok()?;
            let field = editor(root, "message");
            assert!(
                !field.isFirstResponder(),
                "picker left composer keyboard focused"
            );
            assert_eq!(field.text().to_string(), DRAFT);
            println!("MODEL_KEYBOARD draft=preserved first_responder=false");
            select(&table, 0);
            Stage::Closed
        }
        Stage::Closed => {
            if mode == "model-current"
                && (!button(root, "thread-model").isEnabled()
                    || CHANGES.load(Ordering::SeqCst) == 0)
            {
                return None;
            }
            assert!(control(root, "models-heading").is_none());
            expanded(root, false);
            assert_eq!(
                editor(root, "message").text().to_string(),
                if mode == "model-current" { DRAFT } else { "" }
            );
            assert_eq!(
                LOOKUPS.load(Ordering::SeqCst),
                if mode == "model-busy" { 0 } else { 2 }
            );
            assert_eq!(
                CHANGES.load(Ordering::SeqCst),
                usize::from(mode == "model-current")
            );
            return Some(mode);
        }
    };
    STAGE.set(next);
    None
}
