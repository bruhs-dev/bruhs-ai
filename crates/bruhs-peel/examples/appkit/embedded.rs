use super::{
    creation::{capture, replace, row_name, type_field},
    mac::{control, draft, enter, find_control, press, schedule_driver, shortcut, test_window},
};
use bruhs_models::{
    coordination::NewTask,
    ids::ThreadId,
    workbench_handoff::{WorkItemHandoff, WorkItemHandoffRequest},
};
use bruhs_peel::chat::{
    desktop_with_files, DesktopServices, Event, FileStore, Turn, WorkbenchHost,
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::{msg_send, rc::Retained};
use objc2_app_kit::{NSTableView, NSTextView, NSWindow};
use objc2_foundation::NSString;
use objc2_web_kit::WKWebView;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};
use url::Url;

#[path = "embedded/task.rs"]
mod task;

const PROMPT: &str = "Summarize this orchard's latest harvest";
const REPLY: &str = "Four crates of plums and twelve crates of pears.";
const DRAFT: &str = "Leave this draft in chat";

#[derive(Clone)]
struct Host {
    url: Url,
    starts: Arc<AtomicUsize>,
    handoff: Arc<task::Fixture>,
}

impl WorkbenchHost for Host {
    fn app_url(&self) -> Option<Url> {
        Some(self.url.clone())
    }
    fn can_continue(&self) -> bool {
        true
    }
    fn continue_chat(&self, task: NewTask) -> Result<(), String> {
        assert!(task.prompt.contains(REPLY));
        assert!(task.prompt.contains(PROMPT));
        assert!(!task.prompt.contains(DRAFT));
        assert_eq!(self.starts.fetch_add(1, Ordering::SeqCst), 0);
        Ok(())
    }
    fn open(&self, _: &ThreadId) -> Result<(), String> {
        panic!("unexpected external browser")
    }
    fn prepare(&self, request: &WorkItemHandoffRequest) -> Result<WorkItemHandoff, String> {
        self.handoff.prepare(request)
    }
    fn latest_run(&self, id: &str) -> Result<Option<(ThreadId, String)>, String> {
        Ok(self.handoff.status(id))
    }
}

struct Reply(std::vec::IntoIter<Event>);
impl Turn for Reply {
    fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
        Poll::Ready(self.0.next().expect("synthetic response"))
    }
}

fn respond(mut stream: TcpStream, host: &Host) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(&stream).take(131072);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<usize>().unwrap_or_default().min(65536);
            }
        }
    }
    let mut payload = vec![0; length];
    reader.read_exact(&mut payload)?;
    drop(reader);
    if host.handoff.prepared() {
        return host.handoff.respond(stream, &request, &payload);
    }
    let start = host.starts.load(Ordering::SeqCst);
    if !request.starts_with("GET /api/workbench/ui HTTP/") {
        return stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
    let body=format!("<!doctype html><title>Workbench-{start}</title><main><h1>Workbench test</h1><p>{start} local tasks</p></main>");
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\n\r\n{body}",body.len())
}

fn ready(window: &NSWindow, expected: &str) -> bool {
    let Some(view) = find_control(window, "workbench-page") else {
        return false;
    };
    let page = view
        .downcast::<WKWebView>()
        .expect("WebKit application page");
    assert!(!page.isHiddenOrHasHiddenAncestor());
    assert!(page.bounds().size.width > 400.);
    // SAFETY: The test owns this WKWebView on its main thread. Its title may be absent while loading.
    let title: Option<Retained<NSString>> = unsafe { msg_send![&*page, title] };
    title.is_some_and(|text| text.to_string() == expected)
}

fn command(window: &NSWindow, name: &str) {
    assert!(shortcut(window, "k", 40, false));
    type_field(window, "command-query", "Search commands and threads", name);
    let rows = control(window, "command-results")
        .downcast::<NSTableView>()
        .expect("palette");
    assert!(row_name(&rows, 0).contains(name));
    enter(window);
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Chat,
    Reply,
    Started,
    Reopen,
    Task(task::Phase),
    Saved,
}

fn advance(step: Step, directory: &Path, host: &Host) -> Option<Step> {
    let window = test_window();
    let window = &*window;
    match step {
        Step::Chat => {
            if find_control(window, "draft").is_none() {
                return Some(step);
            }
            let chat = draft(window);
            assert!(window.makeFirstResponder(Some(&chat)));
            replace(&chat, PROMPT);
            press(window, "send");
            Some(Step::Reply)
        }
        Step::Reply => {
            if find_control(window, "stop").is_some() {
                return Some(step);
            }
            let chat = draft(window);
            assert!(window.makeFirstResponder(Some(&chat)));
            replace(&chat, DRAFT);
            command(window, "Continue in workbench");
            let review = control(window, "workbench-review")
                .downcast::<NSTextView>()
                .expect("transcript review");
            assert!(review.string().to_string().contains(REPLY));
            assert!(!review.string().to_string().contains(DRAFT));
            capture(window, directory, "review");
            press(window, "workbench-cancel");
            assert_eq!(host.starts.load(Ordering::SeqCst), 0);
            assert_eq!(draft(window).string().to_string(), DRAFT);
            command(window, "Continue in workbench");
            press(window, "workbench-start");
            Some(Step::Started)
        }
        Step::Started => {
            if !ready(window, "Workbench-1") {
                return Some(step);
            }
            assert_eq!(host.starts.load(Ordering::SeqCst), 1);
            press(window, "workbench-chat");
            assert_eq!(draft(window).string().to_string(), DRAFT);
            command(window, "Workbench");
            Some(Step::Reopen)
        }
        Step::Reopen => {
            if !ready(window, "Workbench-1") {
                return Some(step);
            }
            command(window, "New task");
            Some(Step::Task(task::Phase::Create))
        }
        Step::Task(phase) => {
            if let Some(next) = host.handoff.drive(phase, window, directory, &host.url) {
                return Some(Step::Task(next));
            }
            command(window, "Smart scheduling");
            assert!(find_control(window, "toggle-focus-protection").is_some());
            assert!(find_control(window, "availability-start-plus").is_some());
            capture(window, directory, "planning");
            assert_eq!(host.starts.load(Ordering::SeqCst), 1);
            if find_control(window, "calendar-drawer-close").is_some() {
                press(window, "calendar-drawer-close");
            }
            command(window, "Tasks");
            Some(Step::Saved)
        }
        Step::Saved => {
            let review = control(window, "task-agent-review")
                .downcast::<objc2_app_kit::NSButton>()
                .expect("saved review");
            (!review.isEnabled()).then_some(step)
        }
    }
}

fn drive(
    root: bruhs_os::temp::TempDir,
    directory: PathBuf,
    host: Host,
    step: Step,
    deadline: Instant,
) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "Workbench stalled at {step:?}");
        let next = advance(step, &directory, &host);
        if next.is_none() {
            host.handoff.verify_saved(root.path());
        }
        next
    });
    if let Ok(Some(next)) = result {
        let delay = DispatchTime::try_from(Duration::from_millis(100)).expect("wait");
        DispatchQueue::main()
            .after(delay, move || drive(root, directory, host, next, deadline))
            .expect("next probe");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit Workbench and scheduling passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(directory: PathBuf) -> io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&directory)?;
    for image in [
        "task-review-web.png",
        "task-run-web.png",
        "task-existing-web.png",
    ] {
        let path = directory.join(image);
        if path.is_file() {
            fs::remove_file(path)?;
        }
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let url = Url::parse(&format!(
        "http://{}/api/workbench/ui",
        listener.local_addr()?
    ))
    .expect("loopback URL");
    let starts = Arc::new(AtomicUsize::new(0));
    let host = Host {
        url,
        starts,
        handoff: Arc::default(),
    };
    let server = host.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = respond(stream, &server);
        }
    });
    let services = DesktopServices::from(FileStore::new(
        |_, _| panic!("unexpected upload"),
        |_| false,
    ))
    .with_workbench(host.clone());
    let app = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_| panic!("unexpected catalog"),
        None,
        services,
        |request| {
            assert_eq!(request.prompt, PROMPT);
            Box::new(Reply(
                vec![Event::Text(REPLY.into()), Event::Done].into_iter(),
            ))
        },
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        drive(
            root,
            directory,
            host,
            Step::Chat,
            Instant::now() + Duration::from_secs(24),
        )
    });
    peel::run("Peel checks", 1280, 900, app)
}
