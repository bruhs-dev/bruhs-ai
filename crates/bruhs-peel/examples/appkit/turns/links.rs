use super::{control, draft, enter, schedule_driver, settle, test_window, Event, Script};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    panel::{Backend, Page, Read, Snapshot},
};
use objc2_app_kit::{NSAccessibility, NSButton, NSTextInputClient, NSTextView, NSWindow};
use objc2_foundation::{NSRange, NSString};
use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::atomic::{AtomicUsize, Ordering},
};

const REPORT: &str = "https://fixture.invalid/report";
static VISITS: AtomicUsize = AtomicUsize::new(0);

struct Links;

impl Backend for Links {
    fn open_preview(&self, url: &str) -> Result<(), String> {
        assert_eq!(url, REPORT);
        VISITS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn read(&self, _: &str, _: Read) -> Result<Page, String> {
        panic!("no project reads")
    }
    fn tasks(&self, _: Option<u64>) -> Pin<Box<dyn Future<Output = Snapshot>>> {
        panic!("no task watcher")
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

pub(super) fn run(directory: PathBuf) -> std::io::Result<()> {
    let files = FileStore::new(|_, _| panic!("no uploads"), |_| false);
    let root = directory.join("synthetic-chat");
    std::fs::create_dir(&root)?;
    let model = desktop_with_files(
        Some(&root),
        None,
        "claude/fixture".into(),
        |_| panic!("no catalog"),
        None,
        super::super::chat::with_tools(DesktopServices::from(files)).with_panel(Links),
        |_| {
            Box::new(Script(vec![
            Event::Text(format!("🍊 See [this **full** report]({REPORT}) and [unsafe](file:///tmp/ignored.command).")),
            Event::Done,
        ].into_iter()))
        },
    )?;
    schedule_driver(true, move || {
        let window = test_window();
        let editor = draft(&window);
        assert!(window.makeFirstResponder(Some(&editor)));
        // SAFETY: The live window owns this editor and both inserts start at a valid UTF-16 boundary.
        unsafe {
            editor.insertText_replacementRange(&NSString::from_str("Report"), NSRange::new(0, 0));
            enter(&window);
            editor
                .insertText_replacementRange(&NSString::from_str("next draft"), NSRange::new(0, 0));
        }
        settle(directory, "links".into(), vec![], 0);
    });
    peel::run("Peel checks", 1280, 900, model)
}

pub(super) fn activate(window: &NSWindow) {
    assert_eq!(VISITS.load(Ordering::SeqCst), 0);
    let reply = control(window, "reply")
        .downcast::<NSTextView>()
        .expect("reply editor");
    let text = reply.string().to_string();
    assert!(text.contains("🍊 See this full report and unsafe."));
    assert!(!text.contains(REPORT));
    let links = reply
        .subviews()
        .to_vec()
        .into_iter()
        .filter_map(|v| v.downcast::<NSButton>().ok())
        .filter(|b| {
            NSAccessibility::accessibilityLabel(&**b)
                .is_some_and(|s| s.to_string().starts_with("Open "))
        })
        .collect::<Vec<_>>();
    assert_eq!(links.len(), 1);
    let link = &links[0];
    assert_eq!(
        NSAccessibility::accessibilityLabel(&**link)
            .expect("link label")
            .to_string(),
        format!("Open {REPORT}")
    );
    assert!(!link.isHidden() && link.frame().size.width > 0.);
    assert!(window.makeFirstResponder(Some(link)));
    // SAFETY: The button is mounted in this window and accepts a nil sender.
    unsafe { link.performClick(None) };
}

pub(super) fn verify(window: &NSWindow) {
    assert_eq!(VISITS.load(Ordering::SeqCst), 1);
    assert_eq!(draft(window).string().to_string(), "next draft");
    println!("AppKit Markdown link activated once and preserved the draft");
}
