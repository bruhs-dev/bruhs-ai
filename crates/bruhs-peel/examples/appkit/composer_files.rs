use super::{
    creation::{capture, replace},
    mac::{control, draft, find_control, press, schedule_driver, shortcut, test_window},
};
use bruhs_models::{
    agent::DEFAULT_AGENT_MODEL,
    logic::{
        attachments::{UploadedFile, UPLOAD_DID_NOT_FINISH},
        cli_login::CliSetupStep,
    },
};
use bruhs_peel::{
    chat::{
        desktop_with_files, Account, AccountOperation, AccountStatus, DesktopServices, FileStore,
        WindowCapture,
    },
    panel::{Backend, Page, Read, Snapshot},
};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::NSAccessibility;
use objc2_foundation::{NSRange, NSSize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        OnceLock,
    },
    time::{Duration, Instant},
};

const FILES: [(&str, usize); 6] = [
    ("Orchard notes.txt", 36),
    ("map.png", 4238),
    ("Report.pdf", 126400),
    ("summary.md", 183),
    ("budget.csv", 291),
    ("audio.mp3", 96214),
];
static ROOT: OnceLock<PathBuf> = OnceLock::new();
static WRITES: AtomicUsize = AtomicUsize::new(0);

fn valid(path: &str) -> bool {
    Path::new(path).parent() == ROOT.get().map(PathBuf::as_path) && Path::new(path).is_file()
}

struct Preview;

impl Backend for Preview {
    fn read(&self, root: &str, request: Read) -> Result<Page, String> {
        assert!(root.is_empty());
        let Read::Upload(path) = request else {
            panic!("Unexpected project read")
        };
        assert!(valid(&path));
        assert_eq!(
            Path::new(&path).file_name().expect("private fixture name"),
            FILES[0].0
        );
        Ok(Page::Source {
            body: fs::read_to_string(path).expect("read private fixture"),
            note: String::new(),
        })
    }

    fn tasks(
        &self,
        _: Option<u64>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Snapshot>>> {
        Box::pin(std::future::pending())
    }
    fn stop(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
    fn dismiss(&self, _: &str) -> Result<(), String> {
        unreachable!()
    }
}

struct Fixture {
    root: bruhs_os::temp::TempDir,
    output: PathBuf,
    scene: String,
    deadline: Instant,
}

impl Fixture {
    fn drive(self, index: usize) {
        let result = std::panic::catch_unwind(|| self.step(index));
        if let Ok(Some(next)) = result {
            let delay = DispatchTime::try_from(Duration::from_millis(135)).expect("driver");
            DispatchQueue::main()
                .after(delay, move || self.drive(next))
                .expect("schedule");
            return;
        }
        drop(self.root);
        if result.is_ok() {
            println!("AppKit draft attachments passed {}", self.scene)
        }
        std::process::exit(i32::from(result.is_err()));
    }

    fn step(&self, index: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        assert!(
            Instant::now() < self.deadline,
            "Attachment scene stalled at {index}"
        );
        let label = |key: &str| {
            NSAccessibility::accessibilityLabel(&*control(w, key))
                .unwrap_or_else(|| panic!("No label on {key}"))
                .to_string()
        };
        let save =
            |width: &str| capture(w, &self.output, &format!("general-{width}-{}", self.scene));
        let error = self.scene == "error";
        const TEXT: &str = "Keep 🍊 here";
        match index {
            0 => {
                if find_control(w, "setup-login").is_none() {
                    return Some(0);
                }
                assert_eq!(label("file-name"), "Open Orchard notes.txt");
                assert_eq!(label("remove-file"), "Remove file Orchard notes.txt");
                if error {
                    press(w, "capture");
                }
            }
            1 => {
                if error && find_control(w, "retry-file-2").is_none() {
                    return Some(1);
                }
                if error {
                    assert_eq!(label("retry-file-2"), "Retry upload window.png");
                    assert_eq!(WRITES.load(Ordering::SeqCst), 1);
                } else if self.scene != "single" {
                    assert_eq!(label("file-name-2"), "Open map.png");
                    assert_eq!(label("file-name-3"), "Open Report.pdf");
                }
                save("wide");
                w.setContentSize(NSSize::new(680., 720.));
            }
            2 => {
                save("narrow");
                if self.scene == "many" {
                    assert_eq!(label("file-name-6"), "Open audio.mp3");
                    assert!(find_control(w, "file-next").is_none());
                    w.setContentSize(NSSize::new(680., 520.));
                    return Some(6);
                }
                w.setContentSize(NSSize::new(1280., 820.));
            }
            6 => {
                assert_eq!(label("file-next"), "Next attachments");
                press(w, "file-next");
                assert_ne!(label("file-name"), "Open Orchard notes.txt");
                capture(w, &self.output, "narrow-next");
                press(w, "file-prev");
                assert_eq!(label("file-name"), "Open Orchard notes.txt");
                w.setContentSize(NSSize::new(1280., 820.));
                return Some(3);
            }
            3 => {
                if error {
                    press(w, "retry-file-2");
                }
            }
            4 => {
                if error {
                    if find_control(w, "file-status-2").is_some() {
                        return Some(4);
                    }
                    assert_eq!(WRITES.load(Ordering::SeqCst), 2);
                    assert_eq!(label("file-name-2"), "Open window.png");
                    capture(w, &self.output, "retried");
                }
                replace(&draft(w), TEXT);
                draft(w).setSelectedRange(NSRange::new(5, 2));
                press(w, "file-name");
            }
            5 => {
                if find_control(w, "panel-content").is_none() {
                    return Some(5);
                }
                save("preview");
                assert!(shortcut(w, "w", 13, false), "Close right panel");
                assert!(find_control(w, "panel-path").is_none());
                assert!(w.firstResponder().as_deref() == Some(&*draft(w)));
                assert_eq!(draft(w).selectedRange(), NSRange::new(5, 2));
                assert_eq!(draft(w).string().to_string(), TEXT);
                press(w, "remove-file");
                if self.scene == "single" {
                    assert!(find_control(w, "file-name").is_none());
                } else if error {
                    assert_eq!(label("file-name"), "Open window.png");
                } else {
                    assert_eq!(label("file-name"), "Open map.png");
                }
                assert!(w.firstResponder().as_deref() == Some(&*draft(w)));
                assert_eq!(draft(w).string().to_string(), TEXT);
                return None;
            }
            _ => unreachable!(),
        }
        Some(index + 1)
    }
}

pub(super) fn run(output: PathBuf, scene: String) -> std::io::Result<()> {
    let count = match scene.as_str() {
        "single" | "error" => 1,
        "multi" => 3,
        "many" => 6,
        _ => unreachable!(),
    };
    let root = bruhs_os::temp::tempdir()?;
    let uploads = root.path().join("uploads");
    fs::create_dir(&uploads)?;
    ROOT.set(uploads.clone()).expect("one fixture per run");
    let mut saved = vec![];
    for &(name, size) in &FILES[..count] {
        let path = uploads.join(name);
        let mut bytes = b"Check irrigation near the orchard.".to_vec();
        bytes.resize(size, b' ');
        fs::write(&path, bytes)?;
        saved.push(serde_json::json!({"name":name,"path":path}));
    }
    let path = root.path().join("desktop-state.json");
    let mut threads = vec![];
    for (i, name) in ["", "Orchard", "Harbor"].into_iter().enumerate() {
        let folder = root
            .path()
            .join(if name.is_empty() { "General" } else { name });
        fs::create_dir(&folder)?;
        threads.push(serde_json::json!({"id":format!("native-thread-{i:06}"),
            "title":(["New thread","Review release","Check logs"][i]),
            "project_name":name,"project_path":folder.canonicalize()?,"model_id":DEFAULT_AGENT_MODEL,
            "permission_mode":"default","updated_at_ms":4_102_444_800_000_i64,"pinned":false,"messages":[]}));
    }
    threads[0]["peel"] = serde_json::json!({"files":saved});
    let state = serde_json::json!({"threads":threads,"permission_mode":"default","current_model":DEFAULT_AGENT_MODEL});
    fs::write(&path, state.to_string())?;
    let account = Account::new(|_, op| {
        assert!(!matches!(op, AccountOperation::Login), "No logins");
        std::future::ready(AccountStatus::Needs(CliSetupStep::SignIn))
    });
    let files = FileStore::new(
        move |name, bytes| {
            assert_eq!(name, "window.png");
            assert_eq!(bytes.len(), FILES[1].1);
            if WRITES.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(UPLOAD_DID_NOT_FINISH);
            }
            let path = uploads.join(name);
            fs::write(&path, bytes).expect("write synthetic retry");
            Ok(UploadedFile {
                name: name.into(),
                path: path.to_str().expect("UTF-8 fixture path").to_owned(),
            })
        },
        valid,
    )
    .with_window_capture(
        || {
            Ok(Some(WindowCapture {
                image: vec![0; FILES[1].1],
                text: Ok(String::new()),
            }))
        },
        |_| {},
    );
    let services = crate::chat::with_tools(DesktopServices::new(files, crate::chat::dictation()))
        .with_shortcuts(crate::chat::voice_shortcuts())
        .with_voice(crate::chat::hold_to_talk())
        .with_panel(Preview)
        .with_live_store(path.clone())
        .with_desktop_workspace(path);
    let model = desktop_with_files(
        Some(root.path()),
        None,
        DEFAULT_AGENT_MODEL.into(),
        |_| Ok(Default::default()),
        Some(account),
        services,
        |_| panic!("No sends"),
    )?;
    let fixture = Fixture {
        root,
        scene,
        output,
        deadline: Instant::now() + Duration::from_secs(18),
    };
    peel::assume_key_window(true);
    schedule_driver(false, move || fixture.drive(0));
    peel::run("Peel checks", 1280, 820, model)
}
