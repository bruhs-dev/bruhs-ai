use super::{
    connections::{hold, select},
    control, editor,
    preferences::{activate, button, spoken},
    row,
};
use crate::catalog::{history, threads};
use bruhs_models::{
    mobile::{
        MobileCommand, MobileCommandOutcome, MobileCommandReceipt, MobileQueuedPrompt, MobileScope,
        MobileThreadState,
    },
    Uuid,
};
use bruhs_peel::companion::{
    outbox::{Attempt, Edit, Outbox, ResultKind, State},
    pages::Drafts,
    paired::{Catalog, Computer, Failure, Launch, Paired},
};
use objc2::MainThreadOnly;
use objc2_foundation::NSString;
use objc2_ui_kit::*;
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

const FIRST: &str = "Add the café stop.";
const SECOND: &str = "Include the garden walk and a map of the accessible route.";
const DRAFT: &str = "Keep the new draft.";
const THREAD: &str = "phone-1";
static HISTORY: AtomicUsize = AtomicUsize::new(0);
static QUEUED: AtomicUsize = AtomicUsize::new(0);
static REMOVED: AtomicUsize = AtomicUsize::new(0);
static CHECKS: AtomicUsize = AtomicUsize::new(0);
static POSTS: AtomicUsize = AtomicUsize::new(0);
static SETTLED: AtomicUsize = AtomicUsize::new(0);

pub(super) fn mode() -> Option<&'static str> {
    [
        "queue-offline",
        "queue-many",
        "queue-retry",
        "queue-review",
        "queue-reconnect",
    ]
    .into_iter()
    .find(|m| std::env::args().any(|arg| arg.strip_prefix("--") == Some(*m)))
}

fn offline(mode: &str) -> bool {
    matches!(mode, "queue-offline" | "queue-reconnect")
}

fn command(item: &MobileQueuedPrompt) -> MobileCommand {
    MobileCommand {
        id: item.id,
        sequence: 1,
        action: item.action(),
    }
}

fn queue(mode: &'static str) -> Outbox {
    let item = |n, text: &str, issue: Option<&str>| MobileQueuedPrompt {
        id: Uuid::from_u128(n),
        thread_id: THREAD.into(),
        text: text.into(),
        issue: issue.map(str::to_owned),
    };
    let start = if offline(mode) {
        State::default()
    } else if mode == "queue-many" {
        State {
            items: vec![
                item(22, FIRST, Some("This reply was rejected.")),
                item(23, SECOND, Some("Check delivery on the computer.")),
            ],
            pending: None,
        }
    } else {
        let first = item(22, FIRST, None);
        State {
            pending: Some(command(&first)),
            items: vec![first],
        }
    };
    let storage = Arc::new(Mutex::new(start));
    let db = storage.clone();
    Outbox::new(
        Arc::new(move |edit| {
            let mut state = storage.lock().expect("fixture lock");
            match edit {
                Edit::Read => {}
                Edit::Enqueue(value) => {
                    assert!(offline(mode) && state.items.is_empty());
                    assert!(value.matches(THREAD, FIRST));
                    assert_eq!(QUEUED.fetch_add(1, Ordering::SeqCst), 0);
                    state.items.push(value.clone());
                }
                Edit::Remove(id) => {
                    assert!(state.pending.is_none());
                    assert_eq!(REMOVED.fetch_add(1, Ordering::SeqCst), 0);
                    let value = state.items.pop().expect("selected reply");
                    assert_eq!(id, value.id);
                    assert_eq!(
                        value.text,
                        if mode == "queue-many" { SECOND } else { FIRST }
                    );
                }
                Edit::Settle(cmd, receipt) => {
                    assert_eq!(state.pending.take().as_ref(), Some(cmd));
                    assert_eq!(receipt.id, cmd.id);
                    assert_eq!(receipt.sequence, cmd.sequence);
                    assert_eq!(Some(cmd), state.items.pop().as_ref().map(command).as_ref());
                    assert!(matches!(
                        receipt.outcome,
                        MobileCommandOutcome::Accepted { .. }
                    ));
                    assert_eq!(SETTLED.fetch_add(1, Ordering::SeqCst), 0);
                }
            }
            Ok(state.clone())
        }),
        Arc::new(|| Err(Failure::Unavailable)),
        Arc::new(move |attempt, active| {
            assert!(active.load(Ordering::Acquire));
            let mut state = db.lock().expect("fixture lock");
            let cmd = match attempt {
                Attempt::Deliver(value) => {
                    assert_eq!(mode, "queue-reconnect");
                    assert_eq!(POSTS.fetch_add(1, Ordering::SeqCst), 0);
                    assert!(state.pending.replace(command(value)).is_none());
                    return Err(Failure::Unavailable);
                }
                Attempt::Check(cmd) => {
                    assert_eq!(state.pending.as_ref(), Some(cmd));
                    CHECKS.fetch_add(1, Ordering::SeqCst);
                    match mode {
                        "queue-retry" => return Ok(ResultKind::Retry(cmd.clone())),
                        "queue-review" => return Ok(ResultKind::Review),
                        "queue-reconnect" => cmd,
                        _ => panic!("unexpected receipt check"),
                    }
                }
                Attempt::Retry(cmd) => {
                    assert_eq!(mode, "queue-retry");
                    assert_eq!(state.pending.as_ref(), Some(cmd));
                    assert_eq!(POSTS.fetch_add(1, Ordering::SeqCst), 0);
                    cmd
                }
            };
            Ok(ResultKind::Receipt(
                cmd.clone(),
                MobileCommandReceipt {
                    id: cmd.id,
                    sequence: cmd.sequence,
                    outcome: MobileCommandOutcome::Accepted { queued: false },
                },
            ))
        }),
    )
    .expect("test outbox")
}

pub(super) fn app(mode: &'static str) -> Paired {
    let laptop = move || {
        Computer::new("Test laptop".into(), move || {
            let mut connection = crate::ios::read_only();
            connection.device.scopes.insert(MobileScope::Prompt);
            connection.drafts = Some(Drafts {
                values: [(
                    THREAD.to_owned(),
                    if offline(mode) { FIRST } else { DRAFT }.to_owned(),
                )]
                .into(),
                save: Arc::new(move |id, text| {
                    assert_eq!(mode, "queue-reconnect");
                    assert_eq!(id, THREAD);
                    assert_eq!(text, DRAFT);
                    Ok(())
                }),
            });
            connection.submit = Some(Arc::new(|_| panic!("unexpected direct submission")));
            let mut page = history(threads().remove(1));
            page.thread.title = "Check the guide".into();
            page.thread.state = MobileThreadState::Idle;
            page.messages.truncate(1);
            let prompt = &mut page.messages[0];
            prompt.text = "Prepare the weekend guide.".into();
            prompt.full_bytes = prompt.text.len();
            let mut catalog = Catalog::new(
                vec![page.thread.clone()],
                Default::default(),
                move |id, before| {
                    assert_eq!(id, THREAD);
                    assert!(before.is_none());
                    if HISTORY.fetch_add(1, Ordering::SeqCst) == 1 && offline(mode) {
                        Err(Failure::Unavailable)
                    } else {
                        Ok(page.clone())
                    }
                },
            )
            .with_connection(connection);
            catalog.set_outbox(queue(mode));
            Ok(catalog)
        })
    };
    Paired::new(move || Ok(vec![laptop()])).with_restore(move || Ok(Launch::Resume(laptop())))
}

#[derive(Clone, Copy)]
enum Stage {
    Directory,
    Thread,
    Offline,
    Queued,
    Warning,
    Review,
    Selected,
    Removed,
    Reconnect,
    Settle,
    Closed,
}

fn reveal(root: &UIView, key: &str) {
    let view = control(root, key).expect("inline queue control");
    let scroll = view
        .superview()
        .expect("inline pane")
        .downcast::<UIScrollView>()
        .expect("queue scroll");
    let frame = view.frame();
    scroll.scrollRectToVisible_animated(frame, false);
    let viewport = scroll.bounds();
    let top = frame.origin.y - viewport.origin.y;
    let bottom = top + frame.size.height;
    assert!(
        top >= -1. && bottom <= viewport.size.height + 1.,
        "outbox hid {key} {frame:?} in {viewport:?}"
    );
    let y = view.convertRect_toView(view.bounds(), Some(root)).origin.y + frame.size.height;
    let composer = editor(root, "message");
    let limit = composer
        .convertRect_toView(composer.bounds(), Some(root))
        .origin
        .y;
    assert!(y <= limit + 1., "outbox overlapped composer {key}");
    println!(
        "OUTBOX_VISIBLE {key} y={y} composer={limit} offset={}",
        viewport.origin.y
    );
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    thread_local! {static STAGE:Cell<Stage>=const{Cell::new(Stage::Directory)};}
    let capture = || hold("OUTBOX_READY", "--capture-outbox", mode);
    let next = match STAGE.get() {
        Stage::Directory => {
            let table = control(root, "results")?.downcast::<UITableView>().ok()?;
            select(&table, table.numberOfRowsInSection(0) - 1);
            Stage::Thread
        }
        Stage::Thread => {
            control(root, "message")?;
            if offline(mode) {
                activate(root, "refresh");
                Stage::Offline
            } else {
                if !button(root, "thread-options").isEnabled() {
                    return None;
                }
                activate(root, "outbox");
                Stage::Review
            }
        }
        Stage::Offline => {
            if spoken(root, "send") != "Queue reply" {
                return None;
            }
            activate(root, "send");
            Stage::Queued
        }
        Stage::Queued => {
            if capture() {
                return None;
            }
            assert_eq!(spoken(root, "send"), "Queued");
            assert!(!button(root, "send").isEnabled());
            assert_eq!(QUEUED.load(Ordering::SeqCst), 1);
            if mode == "queue-offline" {
                reveal(root, "remove-queued");
                reveal(root, "queue-note");
                reveal(root, "delivery-error");
                Stage::Warning
            } else {
                let field = editor(root, "message");
                assert!(field.becomeFirstResponder());
                let all = field
                    .textRangeFromPosition_toPosition(
                        &field.beginningOfDocument(),
                        &field.endOfDocument(),
                    )
                    .expect("queued draft");
                field.setSelectedTextRange(Some(&all));
                field.insertText(&NSString::from_str(DRAFT));
                assert!(field.resignFirstResponder());
                activate(root, "refresh");
                Stage::Reconnect
            }
        }
        Stage::Warning => {
            if hold("OUTBOX_READY", "--capture-outbox", "queue-warning") {
                return None;
            }
            activate(root, "remove-queued");
            Stage::Closed
        }
        Stage::Reconnect => {
            if POSTS.load(Ordering::SeqCst) != 1 || !button(root, "thread-options").isEnabled() {
                return None;
            }
            assert_eq!(editor(root, "message").text().to_string(), DRAFT);
            activate(root, "outbox");
            Stage::Review
        }
        Stage::Review => {
            control(root, "queued-text")?;
            if mode != "queue-reconnect" && capture() {
                return None;
            }
            let text = editor(root, "queued-text");
            assert!(text.text().to_string().contains(FIRST));
            assert!(text.bounds().size.height >= 44.);
            if mode == "queue-many" {
                let table = control(root, "queued-replies")?
                    .downcast::<UITableView>()
                    .ok()?;
                assert_eq!(table.numberOfRowsInSection(0), 2);
                let item = row(&table, 1);
                assert!(item
                    .accessibilityLabel(root.mtm())
                    .expect("queued reply")
                    .to_string()
                    .contains("Check delivery"));
                select(&table, 1);
                Stage::Selected
            } else {
                assert!(control(root, "remove-queued").is_none());
                if mode == "queue-review" {
                    assert!(control(root, "retry-queued").is_none());
                    activate(root, "outbox-back");
                    Stage::Closed
                } else {
                    let key = if mode == "queue-retry" {
                        "retry-queued"
                    } else {
                        "check-queued"
                    };
                    let action = button(root, key);
                    activate(root, key);
                    action.sendActionsForControlEvents(UIControlEvents::TouchUpInside);
                    Stage::Settle
                }
            }
        }
        Stage::Selected => {
            let table = control(root, "queued-replies")?
                .downcast::<UITableView>()
                .ok()?;
            assert_eq!(
                table.indexPathForSelectedRow().expect("chosen reply").row(),
                1
            );
            assert!(editor(root, "queued-text")
                .text()
                .to_string()
                .contains(SECOND));
            activate(root, "remove-queued");
            Stage::Removed
        }
        Stage::Removed => {
            assert!(editor(root, "queued-text")
                .text()
                .to_string()
                .contains(FIRST));
            assert!(control(root, "queued-replies").is_none());
            activate(root, "outbox-back");
            Stage::Closed
        }
        Stage::Settle => {
            control(root, "empty-outbox")?;
            assert_eq!(SETTLED.load(Ordering::SeqCst), 1);
            activate(root, "outbox-back");
            Stage::Closed
        }
        Stage::Closed => {
            control(root, "message")?;
            let posted = POSTS.load(Ordering::SeqCst);
            let removed = REMOVED.load(Ordering::SeqCst);
            let checks = CHECKS.load(Ordering::SeqCst);
            println!(
                "OUTBOX_COUNTS {mode} posts={posted} checks={checks} removed={removed} settled={}",
                SETTLED.load(Ordering::SeqCst)
            );
            assert_eq!(
                posted,
                usize::from(matches!(mode, "queue-retry" | "queue-reconnect"))
            );
            assert_eq!(
                removed,
                usize::from(matches!(mode, "queue-many" | "queue-offline"))
            );
            assert_eq!(
                checks > 0,
                matches!(mode, "queue-retry" | "queue-review" | "queue-reconnect")
            );
            assert_eq!(
                editor(root, "message").text().to_string(),
                if mode == "queue-offline" {
                    FIRST
                } else {
                    DRAFT
                }
            );
            return Some(mode);
        }
    };
    STAGE.set(next);
    None
}
