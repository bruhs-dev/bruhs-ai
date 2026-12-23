use super::mac::{
    control, draft, enter, find_control, press, schedule_driver, send_key, shortcut, test_window,
};
use super::native::search;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{msg_send, rc::Retained, runtime::AnyClass};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSEventModifierFlags, NSTextField, NSTextInputClient, NSView, NSWindow,
};
use objc2_foundation::{NSRange, NSSize, NSString};
use peel::WebAppearance::{self, Dark, Light, System};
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
    let services = DesktopServices::from(files)
        .with_appearance(&serde_json::json!({"scheme":"light", "light_theme":"ocean"}))
        .with_desktop_history(source);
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

#[derive(Clone, Copy)]
enum Viewport {
    Saved,
    Fill(NSSize),
}

fn loaded(
    window: &NSWindow,
    expected: &str,
    zoom_percent: u16,
    appearance: WebAppearance,
    viewport: Viewport,
) -> bool {
    let view = page(window);
    // SAFETY: The checked WKWebView is retained on the main thread. The title getter returns a nullable NSString.
    let (loading, title): (bool, Option<Retained<NSString>>) =
        unsafe { (msg_send![&*view, isLoading], msg_send![&*view, title]) };
    if loading || title.is_none_or(|text| text.to_string() != expected) {
        return false;
    }

    for key in [
        "preview-zoom-in",
        "preview-zoom-reset",
        "preview-zoom-out",
        "preview-appearance",
        "preview-viewport",
    ] {
        assert!(!control(window, key).isHiddenOrHasHiddenAncestor(), "{key}");
    }
    let size = view.frame().size;
    let scale = match viewport {
        Viewport::Saved => {
            let width = size.height * 375. / 667.;
            assert!(
                (size.width - width).abs() <= 1.,
                "expected a 375 × 667 viewport, got {size:?}"
            );
            size.width / 375.
        }
        Viewport::Fill(saved) => {
            assert!(
                size.width >= saved.width - 1.
                    && size.height >= saved.height - 1.
                    && (size.width > saved.width + 1. || size.height > saved.height + 1.),
                "expected fill to expand {saved:?}, got {size:?}"
            );
            1.
        }
    };
    let expected_zoom = scale * f64::from(zoom_percent) / 100.;
    // SAFETY: The checked WKWebView exposes pageZoom as a CGFloat on the main thread.
    let zoom: f64 = unsafe { msg_send![&*view, pageZoom] };
    assert!(
        (zoom - expected_zoom).abs() < 0.001,
        "zoom {zoom}, expected {expected_zoom} for {size:?}"
    );
    // SAFETY: AppKit owns these immutable appearance names for the lifetime of the process.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let name = match appearance {
        System => None,
        Light => Some(light),
        Dark => Some(dark),
    };
    assert_eq!(view.appearance().map(|a| a.name()).as_deref(), name);
    eprintln!(
        "WebKit {expected} at {:.2} × {:.2} pt, zoom {zoom:.4}, {appearance:?}",
        size.width, size.height
    );
    true
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Open,
    First,
    Compact,
    Resized,
    Files,
    Returned,
    Reloaded,
    Second,
    Back,
    Forward,
}

struct Probe {
    frontmost: bool,
    root: bruhs_os::temp::TempDir,
    origin: String,
    visits: Arc<Visits>,
    step: Step,
    deadline: Instant,
    identity: usize,
    height: f64,
}

impl Probe {
    fn navigate_history(&self, window: &NSWindow, back: bool) {
        let view = page(window);
        assert_eq!(std::ptr::from_ref(&*view).addr(), self.identity);
        // SAFETY: page checked the WKWebView class on the main thread. Each navigation
        // selector returns a nullable WKNavigation and takes no arguments.
        let navigation: Option<Retained<objc2::runtime::AnyObject>> = unsafe {
            if back {
                msg_send![&*view, goBack]
            } else {
                msg_send![&*view, goForward]
            }
        };
        assert!(navigation.is_some(), "WebKit did not begin navigation");
    }

    fn check_source(&self) {
        assert_eq!(
            std::fs::read_to_string(self.root.path().join(SOURCE)).expect("source workspace"),
            WORKSPACE
        );
    }

    fn check_retained(
        &self,
        window: &NSWindow,
        zoom: u16,
        appearance: WebAppearance,
        viewport: Viewport,
    ) {
        assert_eq!(std::ptr::from_ref(&*page(window)).addr(), self.identity);
        assert!(loaded(window, "first-1", zoom, appearance, viewport));
        self.check_source();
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

    fn check_display_controls(&self, window: &NSWindow, saved: NSSize) {
        use Viewport::{Fill, Saved};

        for (key, zoom, appearance, viewport) in [
            ("preview-zoom-in", 135, Dark, Saved),
            ("preview-zoom-reset", 100, Dark, Saved),
            ("preview-zoom-out", 90, Dark, Saved),
            ("preview-appearance", 90, System, Saved),
            ("preview-appearance", 90, Light, Saved),
            ("preview-appearance", 90, Dark, Saved),
            ("preview-viewport", 90, Dark, Fill(saved)),
            ("preview-viewport", 90, Dark, Saved),
        ] {
            press(window, key);
            self.check_retained(window, zoom, appearance, viewport);
        }
        assert_eq!(page(window).frame().size, saved);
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
                let scheme = window.appearance().expect("saved desktop appearance");
                // SAFETY: AppKit owns this immutable appearance name for the process lifetime.
                assert_eq!(&*scheme.name(), unsafe { NSAppearanceNameAqua });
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
                if find_control(&window, "preview-page").is_none()
                    || !loaded(&window, "first-1", 125, Dark, Viewport::Saved)
                {
                    return Some(40);
                }
                let web = page(&window);
                self.identity = std::ptr::from_ref(&*web).addr();
                self.height = web.frame().size.height;
                self.check_display_controls(&window, web.frame().size);
                assert!(window.makeFirstResponder(Some(&draft(&window))));
                window.setContentSize(NSSize::new(640., 620.));
                (Step::Compact, 250)
            }
            Step::Compact => {
                self.check_retained(&window, 90, Dark, Viewport::Saved);
                assert!(window.makeFirstResponder(Some(&control(&window, "preview-zoom-reset"))));
                send_key(&window, "\t", 48, NSEventModifierFlags::empty());
                let zoom_in = control(&window, "preview-zoom-in");
                assert!(window.firstResponder().as_deref() == Some(&*zoom_in));
                enter(&window);
                self.check_retained(&window, 100, Dark, Viewport::Saved);
                assert!(window.firstResponder().as_deref() == Some(&*zoom_in));
                press(&window, "preview-zoom-out");
                window.setContentSize(NSSize::new(1220., 620.));
                assert!(window.makeFirstResponder(Some(&field(&window))));
                (Step::Resized, 250)
            }
            Step::Resized => {
                self.check_retained(&window, 90, Dark, Viewport::Saved);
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
                self.check_retained(&window, 90, Dark, Viewport::Saved);
                press(&window, "preview-reload");
                (Step::Reloaded, 40)
            }
            Step::Reloaded => {
                if !loaded(&window, "first-2", 90, Dark, Viewport::Saved) {
                    return Some(40);
                }
                let url = field(&window);
                assert!(window.makeFirstResponder(Some(&url)));
                search(&url, &format!("{}/second", self.origin));
                press(&window, "preview-go");
                (Step::Second, 40)
            }
            Step::Second => {
                if !loaded(&window, "second-1", 90, Dark, Viewport::Saved) {
                    return Some(40);
                }
                assert_eq!(self.visits[0].load(Ordering::SeqCst), 2);
                assert_eq!(self.visits[1].load(Ordering::SeqCst), 1);
                self.navigate_history(&window, true);
                (Step::Back, 40)
            }
            Step::Back | Step::Forward => {
                let back = matches!(self.step, Step::Back);
                let index = usize::from(!back);
                let path = if back { "first" } else { "second" };
                let expected = format!("{path}-{}", self.visits[index].load(Ordering::SeqCst));
                if !loaded(&window, &expected, 90, Dark, Viewport::Saved) {
                    return Some(40);
                }
                let view = page(&window);
                assert_eq!(std::ptr::from_ref(&*view).addr(), self.identity);
                // SAFETY: The mounted WKWebView returns its current URL as a nullable NSURL.
                let url: Option<Retained<objc2_foundation::NSURL>> =
                    unsafe { msg_send![&*view, URL] };
                assert_eq!(
                    url.and_then(|u| u.absoluteString())
                        .expect("history URL")
                        .to_string(),
                    format!("{}/{path}", self.origin)
                );
                if back {
                    self.navigate_history(&window, false);
                    self.step = Step::Forward;
                    return Some(40);
                }
                println!("WebKit Back and Forward kept the same preview, zoom and appearance");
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
                self.check_source();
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
                let frontmost = self.frontmost;
                drop(self);
                if result.is_ok() {
                    if frontmost {
                        println!("AppKit preview passed");
                    } else {
                        println!("AppKit preview window passed without a foreground requirement");
                    }
                    std::process::exit(0);
                }
                std::process::exit(1);
            }
        }
    }
}

#[path = "preview/profiles.rs"]
mod profiles;

pub(super) fn run(frontmost: bool) -> io::Result<()> {
    if std::env::args_os().any(|arg| arg == "--profiles") {
        return profiles::run(frontmost);
    }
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
    schedule_driver(frontmost, move || {
        Probe {
            frontmost,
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
