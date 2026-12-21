use super::mac::{draft, enter, find_control, save_view, schedule_driver, send_key, test_window};
use bruhs_models::logic::prompt_suggestion::SuggestionReply;
use bruhs_peel::chat::{desktop_with_files, DesktopServices, Event, FileStore, Turn};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSEventModifierFlags as Mod, NSText, NSTextField, NSTextInputClient,
};
use objc2_foundation::{NSRange, NSString};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    task::Poll,
    time::{Duration, Instant},
};

const FULL: &str = "Inspect 京都 🍊";
struct Script(std::vec::IntoIter<Event>);
impl Turn for Script {
    fn poll_event(&mut self, _: &mut std::task::Context<'_>) -> Poll<Event> {
        self.0.next().map_or(Poll::Pending, Poll::Ready)
    }
}

struct Scene {
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    turns: Arc<AtomicUsize>,
    deadline: Instant,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        if find_control(w, "draft").is_none() {
            return Some(step);
        }
        let editor = draft(w);
        let text: &NSText = &editor;
        let hint = editor
            .subviews()
            .to_vec()
            .into_iter()
            .find_map(|view| view.downcast::<NSTextField>().ok())
            .expect("hint");
        let capture = |name: &str| {
            save_view(
                &w.contentView().expect("content"),
                &self.dir.join(format!("{name}.png")),
            )
        };
        let insert = |value: &str| {
            assert!(w.makeFirstResponder(Some(&editor)));
            // SAFETY: Insert a real NSString into the selected range of our own fixture.
            unsafe {
                editor
                    .insertText_replacementRange(&NSString::from_str(value), text.selectedRange());
            }
        };
        match step {
            0 => {
                insert("Review the orchard");
                enter(w);
            }
            1 => {
                if hint.stringValue().to_string() != FULL {
                    return Some(step);
                }
                assert!(text.string().is_empty());
                assert!(!hint.isHidden());
                assert!(NSAccessibility::accessibilityHelp(&*editor)
                    .is_some_and(|s| s.to_string().contains(FULL)));
                capture("suggested");
                insert("Inspect 京");
            }
            2 => {
                assert_eq!(hint.stringValue().to_string(), "都 🍊");
                assert!(!hint.isHidden());
                capture("prefix");
                text.setSelectedRange(NSRange::new(0, 3));
                assert!(hint.isHidden());
                text.setSelectedRange(NSRange::new(text.string().length(), 0));
                assert!(!hint.isHidden());
                send_key(w, "\t", 48, Mod::empty());
            }
            3 => {
                assert_eq!(text.string().to_string(), FULL);
                assert!(hint.isHidden());
                assert_eq!(self.turns.load(Ordering::SeqCst), 1);
                capture("accepted");
                let manager = editor.undoManager().expect("undo");
                manager.undo();
                assert_eq!(text.string().to_string(), "Inspect 京");
                manager.redo();
                assert_eq!(text.string().to_string(), FULL);
                manager.undo();
            }
            4 => {
                assert_eq!(text.string().to_string(), "Inspect 京");
                assert!(hint.isHidden());
                capture("undo");
                enter(w);
            }
            5 => {
                if hint.stringValue().to_string() != FULL {
                    return Some(step);
                }
                send_key(w, "\u{1b}", 53, Mod::empty());
            }
            6 => {
                assert!(text.string().is_empty());
                assert_ne!(hint.stringValue().to_string(), FULL);
                assert_eq!(self.turns.load(Ordering::SeqCst), 2);
                assert!(!fs::read_to_string(self.root.path().join("desktop.json"))
                    .expect("workspace")
                    .contains(FULL));
                capture("dismissed");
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
                "Prediction stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(140)).expect("interval"),
                    move || self.drive(next),
                )
                .expect("dispatch");
            return;
        }
        drop(self);
        if result.is_ok() {
            println!("AppKit next prompt passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    fs::write(&path, br#"{"threads":[]}"#)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_prompt_suggestions(|req, _| {
            assert!(req.is_valid());
            Some(SuggestionReply {
                suggestion: FULL.into(),
            })
        })
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
    let turns = Arc::new(AtomicUsize::new(0));
    let counter = turns.clone();
    let app = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_: &Path| unreachable!(),
        None,
        services,
        move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Box::new(Script(
                vec![
                    Event::Text("Ready to review the next block.".into()),
                    Event::Done,
                ]
                .into_iter(),
            ))
        },
    )?;
    schedule_driver(true, move || {
        Scene {
            root,
            dir,
            turns,
            deadline: Instant::now() + Duration::from_secs(16),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, app)
}
