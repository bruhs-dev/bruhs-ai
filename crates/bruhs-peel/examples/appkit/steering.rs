use super::mac::{
    control, draft, enter, find_control, save_window, schedule_driver, shortcut, test_window,
};
use bruhs_peel::chat::{desktop, Event, SteerDelivery, Turn};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSTextField, NSTextInputClient, NSTextView};
use objc2_foundation::{NSRange, NSString};
use std::{
    path::PathBuf,
    sync::{
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

const PROMPT: &str = "continue 🍊";
const REFUSAL: &str = "Turn disconnected";
#[derive(Default)]
struct State {
    launches: usize,
    steers: usize,
    complete: bool,
    waiter: Option<Waker>,
}

type Shared = Arc<Mutex<State>>;

struct Stream {
    state: Shared,
    release: Option<Receiver<()>>,
    emitted: bool,
}

impl Turn for Stream {
    fn poll_event(&mut self, cx: &mut Context<'_>) -> Poll<Event> {
        if !self.emitted {
            self.emitted = true;
            return Poll::Ready(Event::Text(
                if self.state.lock().expect("state").launches == 1 {
                    "First answer"
                } else {
                    "Second answer"
                }
                .into(),
            ));
        }
        let mut state = self.state.lock().expect("state");
        if state.launches == 1 && state.complete {
            return Poll::Ready(Event::Done);
        }
        state.waiter = Some(cx.waker().clone());
        Poll::Pending
    }
    fn steer(&mut self, prompt: String) -> Option<SteerDelivery> {
        assert_eq!(prompt, PROMPT);
        self.state.lock().expect("state").steers += 1;
        let rx = self.release.take().expect("a single steer");
        Some(Box::new(move || {
            rx.recv_timeout(Duration::from_secs(15))
                .expect("let newer turn start first");
            Err(REFUSAL.into())
        }))
    }
}

struct Probe {
    state: Shared,
    start: Instant,
    folder: PathBuf,
    release: mpsc::Sender<()>,
}

impl Probe {
    fn drive(self, step: u8) {
        let window = test_window();
        let w = &*window;
        let edit = |text: &str| {
            let field = draft(w);
            assert!(w.makeFirstResponder(Some(&field)));
            // SAFETY: The replacement covers exactly the fixture editor's UTF-16 text.
            unsafe {
                field.insertText_replacementRange(
                    &NSString::from_str(text),
                    NSRange::new(0, field.string().length()),
                );
            }
        };
        let snap = |name: &str| save_window(w, &self.folder.join(name));
        let working = find_control(w, "working-status").is_some();
        let reply = find_control(w, "reply")
            .and_then(|v| v.downcast::<NSTextView>().ok())
            .map(|v| v.string().to_string())
            .unwrap_or_default();
        let next = match step {
            0 => {
                edit("start");
                enter(w);
                1
            }
            1 if working && reply.contains("First answer") => {
                edit(PROMPT);
                snap("running.png");
                assert!(shortcut(w, "\r", 36, false));
                2
            }
            2 if reply.contains(PROMPT) => {
                assert!(draft(w).string().length() == 0);
                assert!(find_control(w, "queued").is_none());
                snap("pending.png");
                let waiter = {
                    let mut state = self.state.lock().expect("state");
                    assert_eq!((state.launches, state.steers), (1, 1));
                    state.complete = true;
                    state.waiter.take()
                };
                if let Some(waker) = waiter {
                    waker.wake();
                }
                3
            }
            3 if !working => {
                edit(PROMPT);
                enter(w);
                4
            }
            4 if reply.contains("Second answer") => {
                assert_eq!(reply.matches(PROMPT).count(), 2);
                edit("a newer draft");
                snap("repeated.png");
                self.release.send(()).expect("deliver refusal");
                5
            }
            5 if find_control(w, "notice").is_some() => {
                let label = control(w, "notice")
                    .downcast::<NSTextField>()
                    .expect("delivery notice");
                assert!(label.stringValue().to_string().contains(REFUSAL));
                assert_eq!(reply.matches(PROMPT).count(), 1);
                let (before, after) = reply.split_once(PROMPT).expect("second turn");
                assert!(before.contains("First answer") && after.contains("Second answer"));
                assert_eq!(draft(w).string().to_string(), "a newer draft");
                assert!(w.firstResponder().as_deref() == Some(&*draft(w)));
                assert!(find_control(w, "queued").is_none());
                snap("refused.png");
                let state = self.state.lock().expect("state");
                assert_eq!((state.launches, state.steers), (2, 1));
                drop(state);
                println!("AppKit steering delivery and draft recovery passed");
                std::process::exit(0);
            }
            _ => step,
        };
        if self.start.elapsed() >= Duration::from_secs(12) {
            snap("stalled.png");
            eprintln!(
                "Step {step}, steers {}, response {reply:?}",
                self.state.lock().expect("state").steers
            );
        }
        assert!(
            self.start.elapsed() < Duration::from_secs(12),
            "steering step {step}"
        );
        let due = DispatchTime::try_from(Duration::from_millis(90)).expect("delay");
        DispatchQueue::main()
            .after(due, move || self.drive(next))
            .expect("drive");
    }
}

pub(super) fn run(folder: PathBuf) -> std::io::Result<()> {
    let (release, rx) = mpsc::channel();
    let mut receiver = Some(rx);
    let state = Shared::default();
    let launched = state.clone();
    let model = desktop(
        "Orchard".into(),
        bruhs_models::agent::DEFAULT_AGENT_MODEL.into(),
        move |request| {
            let count = {
                let mut state = launched.lock().expect("state");
                state.launches += 1;
                state.launches
            };
            assert_eq!(request.prompt, if count == 1 { "start" } else { PROMPT });
            Box::new(Stream {
                state: launched.clone(),
                release: receiver.take(),
                emitted: false,
            })
        },
    );
    schedule_driver(true, move || {
        Probe {
            state,
            start: Instant::now(),
            folder,
            release,
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 820, model)
}
