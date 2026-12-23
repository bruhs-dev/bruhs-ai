use super::{
    connections::hold,
    control, editor,
    preferences::{activate, button, spoken},
};
use crate::catalog::{history, threads};
use bruhs_models::mobile::{MobileScope, MobileThreadState};
use bruhs_peel::companion::{
    pages::Drafts,
    paired::{Catalog, Computer, Failure, Launch, Paired},
};
use objc2_ui_kit::{UILabel, UIView};
use std::{
    cell::Cell,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

#[path = "linked/pairing.rs"]
mod pairing;
#[path = "linked/prepare.rs"]
mod prepare;

const THREAD: &str = "phone-1";
const DRAFT: &str = "Keep this draft.";
const PROMPT: &str = "Review the café 🍊";
const OPEN: &str = "Plan the weekend in Tokyo.";
const COLD: &str = "bruhs://thread/phone-1?prompt=Plan+the+weekend+in+Tokyo.";
const WARM: &str =
    "https://bruhs.ai/prompt#thread/phone-1?prompt=Review+the+caf%C3%A9%20%E2%80%8B%F0%9F%8D%8A";
static SAVING: AtomicBool = AtomicBool::new(false);
static RELEASE: AtomicBool = AtomicBool::new(false);
static RESTORE: AtomicBool = AtomicBool::new(false);
static READS: AtomicUsize = AtomicUsize::new(0);
static WRITES: AtomicUsize = AtomicUsize::new(0);

pub(super) fn mode() -> Option<&'static str> {
    [
        "pair-review",
        "pair-address",
        "thread-link",
        "append-link",
        "denied-link",
        "replaced-link",
        "repo-link",
        "pull-link",
        "pr-only",
        "pr-restore",
        "pr-choose",
        "pr-pair",
        "pr-initial",
        "invalid-link",
    ]
    .into_iter()
    .find(|name| std::env::args().any(|arg| arg.strip_prefix("--") == Some(*name)))
}

fn expected(mode: &str) -> String {
    if mode == "thread-link" {
        OPEN.into()
    } else {
        format!("{DRAFT}\n{PROMPT}")
    }
}

pub(super) fn app(mode: &'static str) -> Paired {
    if matches!(mode, "pair-review" | "pair-address") {
        return pairing::app(mode);
    }
    if matches!(
        mode,
        "repo-link"
            | "pull-link"
            | "pr-only"
            | "pr-restore"
            | "pr-choose"
            | "pr-pair"
            | "pr-initial"
            | "invalid-link"
    ) {
        return prepare::app(mode);
    }
    Paired::new(|| panic!("unexpected computer switch")).with_restore(move || {
        if mode == "thread-link" {
            let start = Instant::now();
            while !RESTORE.load(Ordering::SeqCst) {
                assert!(start.elapsed() < Duration::from_secs(15));
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let host = Computer::new("Test laptop".into(), move || {
            let mut connection = crate::ios::read_only();
            if mode != "denied-link" {
                connection.device.scopes.insert(MobileScope::Prompt);
            }
            connection.submit = Some(Arc::new(|_| panic!("a link cannot submit")));
            let current = if mode == "thread-link" { "" } else { DRAFT };
            connection.drafts = Some(Drafts {
                values: [(THREAD.to_owned(), current.to_owned())].into(),
                save: Arc::new(|_, _| panic!("unchecked write")),
            });
            let mut page = history(threads().remove(1));
            page.thread.title = "Check the guide".into();
            page.thread.state = MobileThreadState::Idle;
            page.messages.truncate(1);
            let mut catalog = Catalog::new(
                vec![page.thread.clone()],
                Default::default(),
                move |id, before| {
                    assert_eq!(id, THREAD);
                    assert!(before.is_none());
                    assert_eq!(READS.fetch_add(1, Ordering::SeqCst), 0);
                    Ok(page.clone())
                },
            )
            .with_connection(connection);
            catalog.set_link_writer(Arc::new(move |id, old, new| {
                assert_eq!(id, THREAD);
                assert_eq!(old, current);
                assert_eq!(new, expected(mode));
                assert!(objc2_foundation::MainThreadMarker::new().is_none());
                assert!(!SAVING.swap(true, Ordering::SeqCst));
                let start = Instant::now();
                while !RELEASE.load(Ordering::SeqCst) {
                    assert!(start.elapsed() < Duration::from_secs(15));
                    std::thread::sleep(Duration::from_millis(10));
                }
                if mode == "replaced-link" {
                    return Err(Failure::Storage);
                }
                assert_eq!(WRITES.fetch_add(1, Ordering::SeqCst), 0);
                Ok(())
            }));
            Ok(catalog)
        })
        .with_origin("https://test.invalid");
        Ok(Launch::Resume(host))
    })
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    if matches!(mode, "pair-review" | "pair-address") {
        return pairing::check(root, mode);
    }
    if matches!(
        mode,
        "repo-link"
            | "pull-link"
            | "pr-only"
            | "pr-restore"
            | "pr-choose"
            | "pr-pair"
            | "pr-initial"
            | "invalid-link"
    ) {
        return prepare::check(root, mode);
    }
    thread_local! {static STAGE:Cell<u8>=const{Cell::new(0)};}
    let cold = mode == "thread-link";
    match STAGE.get() {
        0 => {
            if cold {
                control(root, "loading")?;
                assert!(peel::open_test_url(COLD));
                RESTORE.store(true, Ordering::SeqCst);
            } else {
                control(root, "results")?;
                assert!(peel::open_test_url(
                    "bruhs://thread/phone-1?prompt=a&prompt=b"
                ));
                assert!(spoken(root, "invalid-link").contains("more than one prompt"));
                assert!(control(root, "link-heading").is_none());
                activate(root, "dismiss-invalid-link");
                for url in [
                    "bruhs://thread/other?prompt=Wrong",
                    "bruhs://thread/phone-1?prompt=Other&host=wrong.invalid",
                    "https://wrong.invalid/prompt#thread/phone-1?prompt=Wrong",
                ] {
                    assert!(!peel::open_test_url(url));
                }
                if mode == "denied-link" {
                    assert!(!peel::open_test_url(WARM));
                    assert!(control(root, "results").is_some());
                    assert_eq!(READS.load(Ordering::SeqCst), 0);
                    assert_eq!(WRITES.load(Ordering::SeqCst), 0);
                    return Some(mode);
                }
                assert!(peel::open_test_url(WARM));
            }
        }
        1 => {
            control(root, "open-linked-draft")?;
            assert_eq!(
                spoken(root, "linked-text"),
                if cold { OPEN } else { PROMPT }
            );
            assert_eq!(spoken(root, "linked-host"), "https://test.invalid");
            assert!(spoken(root, "linked-thread").contains("Check the guide"));
            assert_eq!(control(root, "link-warning").is_some(), !cold);
            for key in [
                "link-heading",
                "linked-host",
                "linked-thread",
                "linked-text",
                "link-warning",
            ] {
                if let Some(label) = control(root, key) {
                    let label = label.downcast::<UILabel>().expect("link caption");
                    let mut frame = label.bounds().size;
                    let height = frame.height;
                    frame.height = f64::MAX;
                    assert!(
                        label.sizeThatFits(frame).height <= height + 1.,
                        "clipped {key}"
                    );
                }
            }
            assert_eq!(
                spoken(root, "open-linked-draft"),
                if cold {
                    "Open draft"
                } else {
                    "Append to saved draft"
                }
            );
            assert!(button(root, "dismiss-link").isEnabled());
            assert_eq!(READS.load(Ordering::SeqCst), 0);
            assert_eq!(WRITES.load(Ordering::SeqCst), 0);
            if hold("LINK_READY", "--capture-link", mode) {
                return None;
            }
            assert!(!peel::open_test_url(COLD));
            activate(root, "open-linked-draft");
        }
        2 => {
            thread_local! {
                static START: Cell<Option<Instant>> = const { Cell::new(None) };
                static POLLS: Cell<u32> = const { Cell::new(0) };
            }
            if !SAVING.load(Ordering::SeqCst) {
                return None;
            }
            assert_eq!(READS.load(Ordering::SeqCst), 1);
            assert_eq!(WRITES.load(Ordering::SeqCst), 0);
            assert!(!button(root, "dismiss-link").isEnabled());
            assert!(!button(root, "open-linked-draft").isEnabled());
            assert_eq!(spoken(root, "open-linked-draft"), "Saving draft…");
            assert!(!peel::open_test_url(WARM));
            assert_eq!(
                spoken(root, "linked-text"),
                if cold { OPEN } else { PROMPT }
            );
            let start = START.get().unwrap_or_else(Instant::now);
            START.set(Some(start));
            POLLS.set(POLLS.get() + 1);
            if hold(
                "LINK_READY",
                "--capture-link",
                if cold {
                    "thread-link-saving"
                } else {
                    "append-link-saving"
                },
            ) || start.elapsed() < Duration::from_millis(300)
                || POLLS.get() < 2
            {
                return None;
            }
            println!(
                "LINK_SAVE {mode} polls={} elapsed_ms={}",
                POLLS.get(),
                start.elapsed().as_millis()
            );
            RELEASE.store(true, Ordering::SeqCst);
        }
        3 => {
            if mode == "replaced-link" {
                control(root, "link-error")?;
                assert!(button(root, "dismiss-link").isEnabled());
                assert_eq!(spoken(root, "linked-text"), PROMPT);
                assert_eq!(WRITES.load(Ordering::SeqCst), 0);
                activate(root, "dismiss-link");
                assert!(control(root, "results").is_some());
            } else {
                control(root, "message")?;
                if hold(
                    "LINK_READY",
                    "--capture-link",
                    if cold {
                        "thread-link-open"
                    } else {
                        "append-link-open"
                    },
                ) {
                    return None;
                }
                let field = editor(root, "message");
                assert_eq!(field.text().to_string(), expected(mode));
                assert!(field.bounds().size.height >= 36., "hidden composer");
                let submit = button(root, "send");
                assert_eq!(spoken(root, "send"), "Send");
                assert!(submit.isEnabled());
                println!(
                    "LINK_COMPOSER {mode} editor={} button={} keyboard={}",
                    field.bounds().size.height,
                    submit.bounds().size.height,
                    peel::ios_keyboard_visible()
                );
                assert_eq!(WRITES.load(Ordering::SeqCst), 1);
            }
            assert_eq!(READS.load(Ordering::SeqCst), 1);
            println!(
                "LINK_RESULT {mode} reads=1 writes={}",
                WRITES.load(Ordering::SeqCst)
            );
            return Some(mode);
        }
        _ => unreachable!(),
    }
    STAGE.set(STAGE.get() + 1);
    None
}
