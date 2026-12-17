use super::mac::{
    control, draft, enter, find_control, press, schedule_driver, shortcut, test_window,
};
use super::native::search;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{msg_send, rc::Retained, runtime::AnyClass};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSTextField, NSTextInputClient, NSView,
    NSWindow,
};
use objc2_foundation::{NSRange, NSSize, NSString};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

type Visits = [AtomicUsize; 2];

const SOURCE: &str = "preview-source.json";
const WORKSPACE: &str = r#"{
    "threads": [],
    "browser_preferences": {
        "zoom_percent": 125,
        "appearance": "dark",
        "viewport": { "mode": "responsive", "width": 375, "height": 667 }
    }
}"#;

fn fixture(root: &std::path::Path) -> io::Result<impl peel::App> {
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};

    let source = root.join(SOURCE);
    std::fs::write(&source, WORKSPACE)?;
    let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
    let services = DesktopServices::from(files).with_desktop_history(source);
    desktop_with_files(
        Some(root),
        None,
        "codex/fixture".into(),
        |_| panic!("unexpected catalog"),
        None,
        super::chat::with_tools(services),
        |_| panic!("preview must never submit a draft"),
    )
}

fn respond(mut stream: TcpStream, visits: &Visits) -> io::Result<()> {
    let limit = Some(Duration::from_secs(2));
    stream.set_read_timeout(limit)?;
    stream.set_write_timeout(limit)?;
    let mut lines = BufReader::new(&stream).take(8192).lines();
    let Some(line) = lines.next().transpose()? else {
        return Ok(());
    };
    for header in lines {
        if header?.is_empty() {
            break;
        }
    }
    let (index, page) = match line.split_ascii_whitespace().nth(1) {
        Some("/first") => (0, "first"),
        Some("/second") => (1, "second"),
        _ => {
            return stream.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
        }
    };
    let visit = visits[index].fetch_add(1, Ordering::SeqCst) + 1;
    let body = format!("<!doctype html><title>{page}-{visit}</title><h1>{page}</h1>");
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn field(window: &NSWindow) -> Retained<NSTextField> {
    control(window, "preview-url")
        .downcast::<NSTextField>()
        .expect("preview address field")
}

fn page(window: &NSWindow) -> Retained<NSView> {
    let page = control(window, "preview-page");
    let webkit = AnyClass::get(c"WKWebView").expect("WebKit class");
    // SAFETY: The mounted NSView implements NSObject's isKindOfClass: and the runtime owns the class.
    let native: bool = unsafe { msg_send![&*page, isKindOfClass: webkit] };
    assert!(native, "expected a native WKWebView");
    assert!(!page.isHiddenOrHasHiddenAncestor());
    assert!(page.bounds().size.width > 100. && page.bounds().size.height > 100.);
    page
}

fn assert_hidden(window: &NSWindow) {
    assert!(
        find_control(window, "preview-page").is_none_or(|view| view.isHiddenOrHasHiddenAncestor())
    );
}

fn assert_draft(window: &NSWindow, selection: NSRange) {
    let editor = draft(window);
    assert!(window.firstResponder().as_deref() == Some(&*editor));
    assert_eq!(editor.string().to_string(), "keep 🍊");
    assert_eq!(NSTextInputClient::selectedRange(&*editor), selection);
}

fn loaded(window: &NSWindow, expected: &str) -> bool {
    let view = page(window);
    // SAFETY: The checked WKWebView is retained on the main thread. The title getter returns a nullable NSString.
    let (loading, title): (bool, Option<Retained<NSString>>) =
        unsafe { (msg_send![&*view, isLoading], msg_send![&*view, title]) };
    if loading || title.is_none_or(|text| text.to_string() != expected) {
        return false;
    }

    let size = view.frame().size;
    let width = size.height * 375. / 667.;
    assert!(
        (size.width - width).abs() <= 1.,
        "expected a 375 × 667 viewport, got {size:?}"
    );
    let expected_zoom = size.width / 375. * 1.25;
    // SAFETY: The checked WKWebView exposes pageZoom as a CGFloat on the main thread.
    let zoom: f64 = unsafe { msg_send![&*view, pageZoom] };
    assert!(
        (zoom - expected_zoom).abs() < 0.001,
        "zoom {zoom}, expected {expected_zoom} for {size:?}"
    );
    let appearance = view.appearance().expect("explicit web view appearance");
    // SAFETY: AppKit owns this immutable appearance name for the lifetime of the process.
    let dark = unsafe { NSAppearanceNameDarkAqua };
    assert_eq!(&*appearance.name(), dark);
    eprintln!(
        "WebKit {expected} at {:.2} × {:.2} pt, zoom {zoom:.4}, Dark Aqua",
        size.width, size.height
    );
    true
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Open,
    First,
    Resized,
    Files,
    Returned,
    Reloaded,
    Second,
}

struct Probe {
    root: bruhs_os::temp::TempDir,
    origin: String,
    visits: Arc<Visits>,
    step: Step,
    deadline: Instant,
    identity: usize,
    height: f64,
}

impl Probe {
    fn check_retained(&self, window: &NSWindow) {
        assert_eq!(std::ptr::from_ref(&*page(window)).addr(), self.identity);
        assert!(loaded(window, "first-1"));
        assert_eq!(
            self.visits[0].load(Ordering::SeqCst),
            1,
            "unexpected reload"
        );
        assert_eq!(
            field(window).stringValue().to_string(),
            format!("{}/first", self.origin)
        );
    }

    fn advance(&mut self) -> Option<u64> {
        assert!(
            Instant::now() < self.deadline,
            "Preview stalled at {:?}, visits {:?}",
            self.step,
            self.visits
        );
        let window = test_window();
        let selection = NSRange::new(5, 2);
        let (step, delay) = match self.step {
            Step::Open => {
                let editor = draft(&window);
                assert!(window.makeFirstResponder(Some(&editor)));
                // SAFETY: Replace an empty range in the synthetic workspace editor.
                unsafe {
                    editor.insertText_replacementRange(
                        &NSString::from_str("keep 🍊"),
                        NSRange::new(0, 0),
                    )
                };
                editor.setSelectedRange(selection);
                press(&window, "panel-toggle");
                press(&window, "panel-preview");
                let url = field(&window);
                assert!(url.currentEditor().is_some());
                search(&url, &format!("{}/first", self.origin));
                enter(&window);
                (Step::First, 40)
            }
            Step::First => {
                if find_control(&window, "preview-page").is_none() || !loaded(&window, "first-1") {
                    return Some(40);
                }
                let web = page(&window);
                self.identity = std::ptr::from_ref(&*web).addr();
                self.height = web.frame().size.height;
                assert!(window.makeFirstResponder(Some(&draft(&window))));
                window.setContentSize(NSSize::new(1220., 620.));
                assert!(window.makeFirstResponder(Some(&field(&window))));
                (Step::Resized, 250)
            }
            Step::Resized => {
                self.check_retained(&window);
                assert!(page(&window).frame().size.height < self.height);
                press(&window, "panel-add");
                press(&window, "panel-files");
                (Step::Files, 100)
            }
            Step::Files => {
                assert_hidden(&window);
                press(&window, "panel-preview");
                assert!(field(&window).currentEditor().is_some());
                (Step::Returned, 250)
            }
            Step::Returned => {
                self.check_retained(&window);
                press(&window, "preview-reload");
                (Step::Reloaded, 40)
            }
            Step::Reloaded => {
                if !loaded(&window, "first-2") {
                    return Some(40);
                }
                let url = field(&window);
                assert!(window.makeFirstResponder(Some(&url)));
                search(&url, &format!("{}/second", self.origin));
                press(&window, "preview-go");
                (Step::Second, 40)
            }
            Step::Second => {
                if !loaded(&window, "second-1") {
                    return Some(40);
                }
                assert_eq!(self.visits[0].load(Ordering::SeqCst), 2);
                assert_eq!(self.visits[1].load(Ordering::SeqCst), 1);
                press(&window, "panel-close");
                assert_hidden(&window);
                assert_draft(&window, selection);
                assert!(shortcut(&window, "j", 38, true));
                let url = field(&window);
                assert!(url.currentEditor().is_some());
                assert_eq!(
                    url.stringValue().to_string(),
                    format!("{}/second", self.origin)
                );
                press(&window, "preview-clear");
                let url = field(&window);
                assert!(url.currentEditor().is_some());
                assert!(url.stringValue().is_empty());
                assert_hidden(&window);
                press(&window, "panel-close");
                assert_draft(&window, selection);
                assert_eq!(
                    std::fs::read_to_string(self.root.path().join(SOURCE))
                        .expect("source workspace"),
                    WORKSPACE
                );
                return None;
            }
        };
        self.step = step;
        Some(delay)
    }

    fn drive(mut self) {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.advance())) {
            Ok(Some(ms)) => {
                let when =
                    DispatchTime::try_from(Duration::from_millis(ms)).expect("preview check time");
                DispatchQueue::main()
                    .after(when, move || self.drive())
                    .expect("schedule preview check");
            }
            result => {
                drop(self);
                if result.is_ok() {
                    println!("AppKit preview passed");
                    std::process::exit(0);
                }
                std::process::exit(1);
            }
        }
    }
}

pub(super) fn run() -> io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let model = fixture(root.path())?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let origin = format!("http://{}", listener.local_addr()?);
    let visits = Arc::new(Visits::default());
    let requests = visits.clone();
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let _ = respond(stream, &requests);
        }
    });
    schedule_driver(true, move || {
        Probe {
            root,
            origin,
            visits,
            step: Step::Open,
            deadline: Instant::now() + Duration::from_secs(20),
            identity: 0,
            height: 0.,
        }
        .drive()
    });
    peel::run("Peel checks", 1280, 740, model)
}
