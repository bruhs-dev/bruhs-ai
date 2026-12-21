use super::{
    local_inbox::{type_field, write},
    mac::{draft, enter, find_control, press, save_view, schedule_driver, shortcut, test_window},
};
use bruhs_models::{
    agent::Role,
    logic::portable::{
        ImportCandidate, ImportSource, ImportedThread, PortableMessage, PortablePart,
    },
    EpochMs,
};
use bruhs_peel::chat::{
    desktop_with_files,
    thread_import::{Batch, Host},
    DesktopServices, FileStore,
};
use dispatch2::{DispatchQueue, DispatchTime};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

struct Fixture;
impl Host for Fixture {
    fn list(&self, source: ImportSource, _: &str) -> Result<Vec<ImportCandidate>, String> {
        Ok(vec![ImportCandidate {
            source,
            id: "orchard".into(),
            title: "A fruit tree for the courtyard".into(),
            cwd: None,
            provider: None,
            session_id: None,
            model: None,
            updated_at: EpochMs::now(),
        }])
    }
    fn load(&self, candidate: &ImportCandidate) -> Result<ImportedThread, String> {
        let text = |role, line: &str| PortableMessage {
            role,
            parts: vec![PortablePart::Text(line.into())],
            started_at_ms: None,
            model: None,
        };
        Ok(ImportedThread::new(candidate.clone(),vec![text(Role::User,"Which tree will fit in a small courtyard?"),text(Role::Assistant,"A dwarf cherry can grow in a large container. Choose a self-fertile variety and a sunny spot.")]))
    }
    fn read(&self, _: Vec<PathBuf>) -> Result<Arc<dyn Batch>, String> {
        unreachable!()
    }
}

fn advance(step: usize, dir: &Path, path: &Path) -> Option<usize> {
    let window = test_window();
    let w = &*window;
    let capture = |name: &str| {
        save_view(
            &w.contentView().expect("content"),
            &dir.join(format!("{name}.png")),
        )
    };
    let ready = [
        "draft",
        "thread-import-list",
        "thread-import-save",
        "draft",
        "thread-import-list",
        "thread-import-save",
        "draft",
    ];
    if find_control(w, ready[step]).is_none() {
        return Some(step);
    }
    let persisted = || {
        fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
    };
    let imported = || {
        persisted().and_then(|v| {
            v["threads"]
                .as_array()?
                .iter()
                .find(|t| t["import_key"] == "claude_code:orchard")
                .cloned()
        })
    };
    match step {
        0 | 3 => {
            let chat = draft(w);
            if step == 0 {
                assert!(w.makeFirstResponder(Some(&chat)));
                write(&chat, "Hold this thought");
            } else {
                assert_eq!(chat.string().to_string(), "Hold this thought");
                assert!(imported().is_none());
            }
            assert!(shortcut(w, "k", 40, false));
            type_field(w, "command-query", "Import thread");
            enter(w);
        }
        1 | 4 => {
            capture("list");
            enter(w);
        }
        2 => {
            capture("review");
            press(w, "thread-import-cancel");
        }
        5 => press(w, "thread-import-save"),
        6 => {
            let Some(thread) = imported() else {
                return Some(step);
            };
            assert!(thread["session_id"].is_null());
            assert!(thread["messages"][1]["content"]
                .as_str()
                .expect("answer")
                .contains("dwarf cherry"));
            capture("imported");
            return None;
        }
        _ => unreachable!(),
    }
    Some(step + 1)
}

fn drive(root: bruhs_os::temp::TempDir, dir: PathBuf, step: usize, deadline: Instant) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "thread import stalled at {step}");
        advance(step, &dir, &root.path().join("desktop.json"))
    });
    if let Ok(Some(next)) = result {
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_millis(100)).expect("short dispatch delay"),
                move || drive(root, dir, next, deadline),
            )
            .expect("schedule thread import step");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit thread import passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_thread_imports(Fixture)
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        drive(root, dir, 0, Instant::now() + Duration::from_secs(14))
    });
    peel::run("Peel checks", 1120, 760, model)
}
