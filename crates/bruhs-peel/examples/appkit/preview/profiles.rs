use super::*;
use bruhs_models::Uuid;
use objc2_app_kit::NSEventModifierFlags as Mod;
use serde_json::{json, Value};

fn respond(mut stream: TcpStream) -> io::Result<()> {
    let limit = Some(Duration::from_secs(2));
    stream.set_read_timeout(limit)?;
    stream.set_write_timeout(limit)?;
    let mut lines = BufReader::new(&stream).take(8192).lines();
    let Some(line) = lines.next().transpose()? else {
        return Ok(());
    };
    let mut marker = false;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("cookie") {
                marker |= value.split(';').any(|v| v.trim() == "peel_fixture=one");
            }
        }
    }
    let (title, header) = match line.split_ascii_whitespace().nth(1) {
        Some("/start") if !marker => (
            "first",
            "Set-Cookie: peel_fixture=one; Path=/; HttpOnly\r\n",
        ),
        Some("/other") if !marker => ("isolated", ""),
        Some("/again") if marker => ("retained", ""),
        _ => ("unexpected", ""),
    };
    let body = format!("<!doctype html><title>{title}</title><h1>{title}</h1>");
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n{header}Content-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\n\r\n{body}",body.len())
}

struct Check {
    root: bruhs_os::temp::TempDir,
    ids: [Uuid; 2],
    origin: String,
    step: u8,
    deadline: Instant,
    cleared: Arc<std::sync::atomic::AtomicBool>,
}

fn settings(w: &NSWindow) {
    assert!(w.makeFirstResponder(Some(&draft(w))));
    assert!(shortcut(w, ",", 43, false));
    press(w, "settings-browser");
}
fn select(w: &NSWindow, down: bool) {
    press(w, "browser-profile");
    if down {
        send_key(w, "\u{f701}", 125, Mod::Function)
    } else {
        send_key(w, "\u{f700}", 126, Mod::Function)
    }
    enter(w);
}
fn escape(w: &NSWindow) {
    send_key(w, "\u{1b}", 53, Mod::empty());
}
fn ready(w: &NSWindow, expected: &str) -> bool {
    if find_control(w, "preview-page").is_none() {
        return false;
    }
    let view = page(w);
    // SAFETY: The mounted page is a retained WKWebView on its main thread.
    let title: Option<Retained<NSString>> = unsafe { msg_send![&*view, title] };
    title.is_some_and(|v| v.to_string() == expected)
}
impl Check {
    fn saved(&self, count: usize) -> bool {
        let bytes = std::fs::read(self.root.path().join(SOURCE)).expect("read workspace");
        let data: Value = serde_json::from_slice(&bytes).expect("parse workspace");
        let prefs = &data["browser_preferences"];
        prefs["default_profile"].is_null()
            && prefs["profiles"].as_array().is_some_and(|entries| {
                entries.len() == count && (count == 0 || entries[0]["id"] == json!(self.ids[1]))
            })
    }
    fn open(&self, w: &NSWindow, path: &str) {
        let url = field(w);
        assert!(w.makeFirstResponder(Some(&url)));
        search(&url, &format!("{}{path}", self.origin));
        enter(w);
    }
    fn advance(&mut self) -> bool {
        assert!(
            Instant::now() < self.deadline,
            "stalled at profile step {}",
            self.step
        );
        let w = test_window();
        match self.step {
            0 => {
                press(&w, "panel-toggle");
                press(&w, "panel-preview");
                self.open(&w, "/start");
            }
            1 if ready(&w, "first") => {
                settings(&w);
                select(&w, true);
                escape(&w);
                assert_hidden(&w);
                self.open(&w, "/other");
            }
            2 if ready(&w, "isolated") => {
                settings(&w);
                select(&w, false);
                escape(&w);
                assert_hidden(&w);
                self.open(&w, "/again");
            }
            3 if ready(&w, "retained") => {
                settings(&w);
                press(&w, "browser-delete");
                assert!(w.firstResponder().as_deref() == Some(&*control(&w, "browser-keep")));
                if let Some(path) = std::env::var_os("PEEL_PROFILE_CAPTURE") {
                    super::super::mac::save_view(
                        &w.contentView().expect("profile settings"),
                        std::path::Path::new(&path),
                    );
                }
                escape(&w);
                assert!(find_control(&w, "browser-confirm").is_none());
                press(&w, "browser-delete");
                press(&w, "browser-confirm");
            }
            4 if self.saved(1) => {
                select(&w, true);
                press(&w, "browser-delete");
                press(&w, "browser-confirm");
            }
            5 if self.saved(0) => {
                use objc2_foundation::{MainThreadMarker, NSArray, NSUUID};
                use objc2_web_kit::WKWebsiteDataStore;
                let cleared = self.cleared.clone();
                let ids = self.ids;
                let callback =
                    block2::RcBlock::new(move |list: std::ptr::NonNull<NSArray<NSUUID>>| {
                        // SAFETY: WebKit passes a valid array through the duration of this callback.
                        let list = unsafe { list.as_ref() };
                        cleared.store(
                            ids.iter().all(|id| {
                                !list.containsObject(
                                    &NSUUID::from_string(&NSString::from_str(&id.to_string()))
                                        .expect("fixture UUID"),
                                )
                            }),
                            Ordering::SeqCst,
                        );
                    });
                let mtm = MainThreadMarker::new().expect("AppKit thread");
                // SAFETY: The platform supports named profiles and WebKit copies this block.
                unsafe { WKWebsiteDataStore::fetchAllDataStoreIdentifiers(&callback, mtm) };
            }
            6 if self.cleared.load(Ordering::SeqCst) => return false,
            _ => return true,
        }
        println!("Profile step {} passed", self.step);
        self.step += 1;
        true
    }
    fn drive(mut self) {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.advance())) {
            Ok(true) => {
                let time = DispatchTime::try_from(Duration::from_millis(70)).expect("profile time");
                DispatchQueue::main()
                    .after(time, move || self.drive())
                    .expect("schedule check");
            }
            result => {
                drop(self);
                if result.is_ok() {
                    println!("WebKit isolated two synthetic profiles, retained the cookie on return, cancelled and removed both stores and their saved records.");
                    std::process::exit(0);
                }
                std::process::exit(1);
            }
        }
    }
}

pub(super) fn run(frontmost: bool) -> io::Result<()> {
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
    assert!(objc2::available!(macos = 14.0));
    let root = bruhs_os::temp::tempdir()?;
    let ids = [Uuid::new_v4(), Uuid::new_v4()];
    let source = root.path().join(SOURCE);
    let prefs = json!({"profiles":[{"name":"First","id":ids[0]},{"name":"Other","id":ids[1]}],"default_profile":ids[0]});
    std::fs::write(
        &source,
        json!({"threads":[],"browser_preferences":prefs}).to_string(),
    )?;
    let files = FileStore::new(|_, _| panic!("unexpected upload"), |_| false);
    let services = DesktopServices::from(files)
        .with_desktop_workspace(source.clone())
        .with_live_store(source);
    let model = desktop_with_files(
        Some(root.path()),
        None,
        "codex/fixture".into(),
        |_| panic!("unexpected catalog"),
        None,
        super::super::chat::with_tools(services),
        |_| panic!("unexpected send"),
    )?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let origin = format!("http://{}", listener.local_addr()?);
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let _ = respond(stream);
        }
    });
    schedule_driver(frontmost, move || {
        Check {
            root,
            ids,
            origin,
            step: 0,
            deadline: Instant::now() + Duration::from_secs(20),
            cleared: Arc::default(),
        }
        .drive()
    });
    peel::run("Peel checks", 1280, 800, model)
}
