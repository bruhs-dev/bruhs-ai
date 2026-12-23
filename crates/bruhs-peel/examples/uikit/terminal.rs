use super::{
    connections::{hold, select},
    control, editor, keyboard,
    preferences::{activate, button, spoken},
    row, DRAFT,
};
use crate::catalog::{history, threads};
use bruhs_models::{
    mobile::{MobileAction, MobileScope, MobileThreadState, TerminalInput},
    Uuid,
};
use bruhs_peel::companion::{
    commands::Outcome,
    pages::{terminal::Feed, Drafts},
    paired::{Catalog, Computer, Failure, Launch, Paired},
    prompts::Saved,
};
use objc2::{sel, MainThreadOnly};
use objc2_foundation::{NSObjectProtocol, NSString};
use objc2_ui_kit::*;
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    task::Poll,
    time::{Duration, Instant},
};

const OUTPUT: &str = "guide.md\n  Café by the river\n  Garden walk\n\n2 stops ready.";
const PROMPT: &str = "Check the walking route.";
const SESSION: Uuid = Uuid::from_u128(11);
static INPUTS: AtomicUsize = AtomicUsize::new(0);
static SUBSCRIPTIONS: AtomicUsize = AtomicUsize::new(0);
static CLOSED: AtomicUsize = AtomicUsize::new(0);

pub(super) fn mode() -> Option<&'static str> {
    [
        "term-options",
        "term-saved",
        "term-keys",
        "term-observe",
        "term-lost",
        "term-no-storage",
    ]
    .into_iter()
    .find(|m| std::env::args().any(|arg| arg.strip_prefix("--") == Some(*m)))
}

struct Screen {
    lost: bool,
    delivered: bool,
}
impl Drop for Screen {
    fn drop(&mut self) {
        CLOSED.fetch_add(1, Ordering::SeqCst);
    }
}
impl Feed for Screen {
    fn session(&self) -> Option<Uuid> {
        self.delivered.then_some(SESSION)
    }
    fn poll_frame(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> Poll<Result<Option<String>, Failure>> {
        if self.delivered {
            return Poll::Pending;
        }
        self.delivered = true;
        Poll::Ready(if self.lost {
            Err(Failure::Unavailable)
        } else {
            Ok(Some(OUTPUT.into()))
        })
    }
}

pub(super) fn app(mode: &'static str) -> Paired {
    let laptop = move || {
        Computer::new("Test laptop".into(), move || {
            let mut connection = crate::ios::read_only();
            connection
                .device
                .scopes
                .extend([MobileScope::Prompt, MobileScope::Terminal]);
            if mode != "term-observe" {
                connection.device.scopes.insert(MobileScope::TerminalInput);
            }
            connection.drafts = Some(Drafts {
                values: Default::default(),
                save: Arc::new(move |id, text| {
                    assert_eq!(mode, "term-saved");
                    assert_eq!(id, "phone-1");
                    assert_eq!(text, PROMPT);
                    Ok(())
                }),
            });
            if mode != "term-no-storage" {
                connection.saved = Some(Saved::new(
                    vec![PROMPT.into(), "Write a caption for the map.".into()],
                    Arc::new(|_, _| panic!("unexpected saved prompt write")),
                ));
            }
            connection.terminal = Some(Arc::new(move || {
                let count = SUBSCRIPTIONS.fetch_add(1, Ordering::SeqCst);
                Box::new(Screen {
                    lost: mode == "term-lost" && count == 0,
                    delivered: false,
                })
            }));
            connection.submit = Some(Arc::new(move |action| {
                assert_eq!(mode, "term-keys");
                assert_eq!(
                    action,
                    MobileAction::TerminalInput {
                        session: SESSION,
                        input: TerminalInput::Tab
                    }
                );
                assert_eq!(INPUTS.fetch_add(1, Ordering::SeqCst), 0);
                Ok(Outcome::Accepted)
            }));
            let mut page = history(threads().remove(1));
            page.thread.title = "Check the guide".into();
            page.thread.state = MobileThreadState::Running;
            page.messages.truncate(1);
            let prompt = &mut page.messages[0];
            prompt.text = "Prepare the weekend guide.".into();
            prompt.full_bytes = prompt.text.len();
            Ok(Catalog::new(
                vec![page.thread.clone()],
                Default::default(),
                move |id, before| {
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
    Options,
    Saved,
    Remove,
    Insert,
    Viewer,
    Retry,
    Keyboard(Instant),
    Returned,
    Closed,
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    thread_local! { static STAGE:Cell<Stage>=const{Cell::new(Stage::Directory)}; }
    let capture = || hold("TERMINAL_READY", "--capture-terminal", mode);
    let options = |status| {
        let view = button(root, "thread-options");
        if view.respondsToSelector(sel!(accessibilityExpandedStatus)) {
            assert_eq!(view.accessibilityExpandedStatus(root.mtm()), status);
        }
    };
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
            options(UIAccessibilityExpandedStatus::Collapsed);
            activate(root, "thread-options");
            Stage::Options
        }
        Stage::Options => {
            control(root, "panel-title")?;
            if mode == "term-options" && capture() {
                return None;
            }
            assert_eq!(spoken(root, "panel-title"), "Thread options");
            if control(root, "thread-options").is_some() {
                options(UIAccessibilityExpandedStatus::Expanded);
            }
            if matches!(mode, "term-options" | "term-no-storage") {
                assert_eq!(
                    control(root, "saved-prompts").is_some(),
                    mode == "term-options"
                );
                assert!(button(root, "view-terminal").isEnabled());
                activate(root, "close-panel");
                Stage::Closed
            } else if mode == "term-saved" {
                activate(root, "saved-prompts");
                Stage::Saved
            } else {
                activate(root, "view-terminal");
                Stage::Viewer
            }
        }
        Stage::Saved => {
            let table = control(root, "prompt-list")?
                .downcast::<UITableView>()
                .ok()?;
            if capture() {
                return None;
            }
            assert_eq!(table.numberOfRowsInSection(0), 2);
            assert!(!button(root, "save-draft").isEnabled());
            let first = row(&table, 0);
            assert_eq!(
                first
                    .accessibilityLabel(root.mtm())
                    .expect("missing prompt action label")
                    .to_string(),
                format!("Insert {PROMPT}")
            );
            let title = control(root, "panel-title")?.downcast::<UILabel>().ok()?;
            let points = |view: &UILabel| {
                let font = view.font().expect("label font");
                // SAFETY: UIKit retains this font during the main-thread read.
                unsafe { font.pointSize() }
            };
            let size = points(&title);
            println!("TERMINAL_PROMPT size={size} row={:?}", first.bounds().size);
            assert!(
                first.bounds().size.height >= (size * 2.).max(44.),
                "saved prompt rows failed to scale"
            );
            assert!(first
                .contentView()
                .subviews()
                .to_vec()
                .iter()
                .filter_map(|view| view.downcast_ref::<UILabel>())
                .any(
                    |label| label.text().is_some_and(|text| text.to_string() == PROMPT)
                        && points(label) >= size
                ));

            activate(root, "remove-saved");
            Stage::Remove
        }
        Stage::Remove | Stage::Insert => {
            let table = control(root, "prompt-list")?
                .downcast::<UITableView>()
                .ok()?;
            let removing = matches!(STAGE.get(), Stage::Remove);
            let verb = if removing { "Remove" } else { "Insert" };
            let label = row(&table, 0)
                .accessibilityLabel(root.mtm())
                .expect("prompt action");
            assert_eq!(label.to_string(), format!("{verb} {PROMPT}"));
            if removing {
                assert_eq!(spoken(root, "remove-saved"), "Cancel removal");
                activate(root, "remove-saved");
                Stage::Insert
            } else {
                select(&table, 0);
                Stage::Closed
            }
        }
        Stage::Viewer if mode == "term-lost" => {
            control(root, "terminal-disconnected")?;
            if capture() {
                return None;
            }
            assert!(control(root, "terminal-input").is_none());
            assert!(control(root, "terminal-screen").is_none());
            activate(root, "terminal-retry");
            Stage::Retry
        }
        Stage::Viewer | Stage::Retry => {
            control(root, "terminal-screen")?;
            if matches!(STAGE.get(), Stage::Viewer) && capture() {
                return None;
            }
            let output = editor(root, "terminal-screen");
            assert_eq!(output.text().to_string(), OUTPUT);
            println!(
                "TERMINAL_SIZE {mode} screen={:?} content={:?}",
                output.frame(),
                output.contentSize()
            );
            if mode == "term-observe" {
                for key in [
                    "terminal-send",
                    "terminal-tab",
                    "terminal-input",
                    "terminal-enter",
                ] {
                    assert!(control(root, key).is_none());
                }
            }
            if mode == "term-keys" {
                for key in [
                    "terminal-send",
                    "terminal-tab",
                    "terminal-backspace",
                    "terminal-interrupt",
                    "terminal-left",
                    "terminal-right",
                ] {
                    assert!(button(root, key).isEnabled());
                }
                let field = editor(root, "terminal-input");
                assert_eq!(spoken(root, "terminal-input"), "Terminal input");
                assert!(field.becomeFirstResponder());
                field.insertText(&NSString::from_str(DRAFT));
                Stage::Keyboard(Instant::now())
            } else {
                activate(root, "terminal-back");
                Stage::Closed
            }
        }
        Stage::Keyboard(start) => {
            if start.elapsed() < Duration::from_millis(750) {
                return None;
            }
            assert!(editor(root, "terminal-screen").bounds().size.height >= 44.);
            keyboard(root, "terminal-input");
            assert_eq!(INPUTS.load(Ordering::SeqCst), 0);
            activate(root, "terminal-tab");
            Stage::Returned
        }
        Stage::Returned => {
            control(root, "terminal-input")?;
            assert_eq!(editor(root, "terminal-input").text().to_string(), DRAFT);
            assert_eq!(INPUTS.load(Ordering::SeqCst), 1);
            activate(root, "terminal-back");
            Stage::Closed
        }
        Stage::Closed => {
            control(root, "history")?;
            options(UIAccessibilityExpandedStatus::Collapsed);
            let message = editor(root, "message");
            assert_eq!(
                message.text().to_string(),
                if mode == "term-saved" { PROMPT } else { "" }
            );
            let count = match mode {
                "term-lost" => 2,
                "term-observe" | "term-keys" => 1,
                _ => 0,
            };
            assert_eq!(SUBSCRIPTIONS.load(Ordering::SeqCst), count);
            assert_eq!(CLOSED.load(Ordering::SeqCst), count);
            assert_eq!(
                INPUTS.load(Ordering::SeqCst),
                usize::from(mode == "term-keys")
            );
            return Some(mode);
        }
    };
    STAGE.set(next);
    None
}
