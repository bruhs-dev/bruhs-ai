use super::mac::{control, draft, enter, press, test_window};
use bruhs_peel::chat::{desktop_with_recovery, Event, Turn};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{NSApplication, NSButton, NSTableView, NSTextInputClient, NSTextView};
use objc2_foundation::{MainThreadMarker, NSRange, NSString};
use std::{
    collections::VecDeque,
    io,
    path::PathBuf,
    task::{Context, Poll},
    time::Duration,
};

pub fn run() -> io::Result<()> {
    for first in ["quit", "exit"] {
        let dir = bruhs_os::temp::tempdir()?;
        for step in [first, "reopen"] {
            let status = std::process::Command::new(std::env::current_exe()?)
                .arg("--recover-child")
                .arg(dir.path())
                .arg(step)
                .status()?;
            assert!(status.success(), "AppKit recovery failed at {step}");
        }
        println!("AppKit {first} and relaunch preserved the interruption, queue edit, prior draft and focus");
    }
    Ok(())
}

struct Running(VecDeque<Event>);
impl Turn for Running {
    fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
        self.0.pop_front().map_or(Poll::Pending, Poll::Ready)
    }
}

pub fn child(dir: PathBuf, step: String) -> io::Result<()> {
    let expected = step.clone();
    let model = desktop_with_recovery(
        &dir,
        &dir,
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        move |request| {
            assert_ne!(
                expected, "reopen",
                "opening restored work retriggered a turn"
            );
            assert_eq!(request.prompt, "Running");
            Box::new(Running([Event::Text("Partial **reply** 🍊".into())].into()))
        },
    )?;
    DispatchQueue::main().exec_async(move || {
        if std::panic::catch_unwind(|| check(dir, step)).is_err() {
            std::process::exit(1)
        }
    });
    peel::run("Peel checks", 1280, 740, model)
}

fn check(dir: PathBuf, step: String) {
    let window = test_window();
    let edit = |text: &str| {
        let input = draft(&window);
        // SAFETY: Replace the full contents of the mounted editor on the main thread.
        unsafe {
            input.insertText_replacementRange(
                &NSString::from_str(text),
                NSRange::new(0, input.string().length()),
            )
        };
    };
    if step == "reopen" {
        let input = draft(&window);
        assert!(window.firstResponder().as_deref() == Some(&*input));
        assert_eq!(input.string().to_string(), "Unfinished edit");
        let transcript = control(&window, "reply")
            .downcast::<NSTextView>()
            .expect("reply")
            .string()
            .to_string();
        assert!(
            transcript.contains("Partial reply 🍊")
                && transcript.ends_with("Interrupted by restart"),
            "{transcript}"
        );
        press(&window, "queue-cancel");
        assert_eq!(draft(&window).string().to_string(), "Draft 🍊");
        edit("");
        assert_eq!(
            control(&window, "send")
                .downcast::<NSButton>()
                .expect("send")
                .title()
                .to_string(),
            "Resume"
        );
        let queue = control(&window, "queued")
            .downcast::<NSTableView>()
            .expect("queue");
        assert_eq!(queue.numberOfRows(), 1);
        assert!(window.makeFirstResponder(Some(&queue)));
        enter(&window);
        assert_eq!(draft(&window).string().to_string(), "Queued text");
        quit();
        return;
    }
    for text in ["Running", "Queued text"] {
        edit(text);
        enter(&window);
    }
    edit("Draft 🍊");
    let queue = control(&window, "queued")
        .downcast::<NSTableView>()
        .expect("queue");
    assert!(window.makeFirstResponder(Some(&queue)));
    enter(&window);
    edit("Unfinished edit");
    DispatchQueue::main().exec_async(move || {
        if step == "exit" {
            wait_for_checkpoint(dir, 0)
        } else {
            quit()
        }
    });
}

fn quit() {
    NSApplication::sharedApplication(MainThreadMarker::new().expect("main")).terminate(None);
}

fn wait_for_checkpoint(dir: PathBuf, step: usize) {
    let installed = std::fs::read_dir(dir.join("peel")).is_ok_and(|files| {
        files.flatten().any(|file| {
            file.path().extension().is_some_and(|ext| ext == "json")
                && std::fs::read_to_string(file.path()).is_ok_and(|data| {
                    data.contains("Unfinished edit") && data.contains("Partial **reply**")
                })
        })
    });
    if installed {
        std::process::exit(0)
    }
    if step >= 300 {
        eprintln!("Live checkpoint missing");
        std::process::exit(1)
    }
    DispatchQueue::main()
        .after(
            DispatchTime::try_from(Duration::from_millis(20)).expect("delay"),
            move || wait_for_checkpoint(dir, step + 1),
        )
        .expect("schedule");
}
