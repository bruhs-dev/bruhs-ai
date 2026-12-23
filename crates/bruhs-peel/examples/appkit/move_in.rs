use super::{
    local_inbox::type_field,
    mac::{enter, find_control, press, save_view, schedule_driver, shortcut, test_window},
};
use bruhs_models::{
    crew::CREW_PROTOCOL,
    delivery::writer_catalog::WriterCatalog,
    imports::{pending_memory_proposals, AgentScan, FileUse, PersonaCandidate, PersonaFile},
    logic::portable::ImportSource,
    reactive::{ProposalStatus, ReactiveCommand, ReactiveProposal, ReactiveRun, ReactiveSnapshot},
    EpochMs,
};
use bruhs_peel::{
    chat::{desktop_with_files, DesktopServices, FileStore},
    MoveInHost,
};
use dispatch2::{DispatchQueue, DispatchTime};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
struct Fixture(Arc<Mutex<ReactiveSnapshot>>);
impl MoveInHost for Fixture {
    fn scan(&self, source: ImportSource, folder: Option<&str>) -> Result<AgentScan, String> {
        if folder == Some("unknown") {
            return Err("Folder not found. Choose another folder.".into());
        }
        Ok(AgentScan {
            looked_in: vec!["~/clawd".into()],
            personas: (0..12)
                .map(|index| PersonaCandidate {
                    source,
                    id: format!("id-{index}"),
                    folder: if index == 0 {
                        "~/clawd".into()
                    } else {
                        format!("~/clawd/agent-{index}")
                    },
                    name: if index == 0 {
                        "Hazel".into()
                    } else {
                        format!("Bruh{index}")
                    },
                    instructions: "Keep concise notes for the community garden.".into(),
                    memory: "The orchard committee meets on Mondays.".into(),
                    files: vec![
                        PersonaFile {
                            name: "SOUL.md".into(),
                            use_: FileUse::Instructions,
                        },
                        PersonaFile {
                            name: "USER.md".into(),
                            use_: FileUse::Memory,
                        },
                    ],
                    clipped: false,
                    dropped_identity: vec![],
                    left_out_logs: 0,
                })
                .collect(),
        })
    }
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        let mut crew = self.0.lock().expect("fixture crew").clone();
        crew.protocol = CREW_PROTOCOL;
        Ok(crew)
    }
    fn change(&self, command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        let mut crew = self.0.lock().expect("fixture crew");
        match command {
            ReactiveCommand::CreateBruh {
                mut agent,
                access,
                look,
                ..
            } => {
                assert_eq!(access, Default::default());
                assert!(agent.memory.is_empty() && agent.project_path.is_empty());
                assert_eq!(agent.name, "Hazel");
                agent.project_path = format!("/fixture/bruhs/{}/work", agent.id);
                crew.bruhs.push(serde_json::from_value(serde_json::json!({"agent_id":agent.id,"name":agent.name,"access":access,"look":look,"status":"asleep"})).expect("synthetic crew"));
                crew.agents.push(agent);
            }
            ReactiveCommand::Propose { change } => crew.proposals.push(ReactiveProposal {
                id: "pending".into(),
                status: ProposalStatus::Pending,
                change,
                created_at: EpochMs::now(),
            }),
            _ => unreachable!(),
        }
        crew.protocol = CREW_PROTOCOL;
        Ok(crew.clone())
    }
}

struct Crew(Fixture);
impl bruhs_peel::AutomationHost for Crew {
    fn snapshot(&self) -> Result<ReactiveSnapshot, String> {
        self.0.snapshot()
    }
    fn runs(&self, _agent: &str) -> Result<Vec<ReactiveRun>, String> {
        Ok(Vec::new())
    }
    fn models(&self, _project: &str) -> Result<WriterCatalog, String> {
        unreachable!()
    }
    fn trusted(&self, _project: &str) -> bool {
        false
    }
    fn change(&self, _command: ReactiveCommand) -> Result<ReactiveSnapshot, String> {
        panic!("Viewing a memory proposal must not approve it")
    }
}

fn personas(w: &objc2_app_kit::NSWindow) -> objc2::rc::Retained<objc2_app_kit::NSTableView> {
    super::mac::control(w, "move-in-personas")
        .downcast()
        .expect("persona table")
}

fn advance(step: usize, dir: &Path, fixture: &Fixture) -> Option<usize> {
    let window = test_window();
    let w = &*window;
    let capture = |name: &str| {
        save_view(
            &w.contentView().expect("content"),
            &dir.join(format!("{name}.png")),
        )
    };
    let ready = [
        "welcome-close",
        "move-in-make",
        "move-in-status",
        "move-in-make",
        "draft",
        "move-in-make",
        "move-in-create",
        "move-in-result",
        "crew-approve",
        "welcome-open-project",
        "welcome-move-in",
        "move-in-personas",
        "move-in-personas",
        "move-in-personas",
    ];
    if find_control(w, ready[step]).is_none() {
        return Some(step);
    }
    match step {
        0 => {
            capture("welcome");
            assert!(find_control(w, "welcome-open-agents").is_some());
            assert!(find_control(w, "welcome-open-phone").is_some());
            w.setContentSize(objc2_foundation::NSSize::new(680., 720.));
            return Some(9);
        }
        9 => {
            capture("welcome-narrow");
            w.setContentSize(objc2_foundation::NSSize::new(680., 350.));
        }
        10 => {
            capture("welcome-short");
            w.setContentSize(objc2_foundation::NSSize::new(1120., 760.));
            press(w, "welcome-move-in");
            return Some(1);
        }
        1 => {
            type_field(w, "move-in-folder", "unknown");
            press(w, "move-in-look");
        }
        2 => {
            capture("missing");
            press(w, "move-in-hermes");
        }
        3 => {
            capture("preview");
            w.setContentSize(objc2_foundation::NSSize::new(640., 480.));
            return Some(11);
        }
        11 => {
            let rows = personas(w);
            assert_eq!(rows.numberOfRows(), 12);
            assert_eq!(rows.selectedRow(), 0);
            assert!(w.makeFirstResponder(Some(&rows)));
            for i in 1..12 {
                super::mac::send_key(w, "\t", 48, objc2_app_kit::NSEventModifierFlags::empty());
                assert_eq!(rows.selectedRow(), i, "Tab skipped a detected persona");
            }
            enter(w);
            return Some(12);
        }
        12 => {
            let rows = personas(w);
            let last = rows.rectOfRow(11);
            let visible = rows.visibleRect();
            assert!(
                last.size.height >= 48.
                    && last.origin.y >= visible.origin.y
                    && last.origin.y + last.size.height
                        <= visible.origin.y + visible.size.height + 1.,
                "Last persona is clipped: {last:?} in {visible:?}"
            );
            let doc = super::mac::control(w, "move-in-preview")
                .downcast::<objc2_app_kit::NSTextView>()
                .expect("preview");
            assert!(doc.string().to_string().starts_with("Bruh11\n"));
            for key in ["move-in-make", "move-in-close"] {
                let button = super::mac::control(w, key);
                super::creation::assert_visible(&button, key);
            }
            capture("last-persona");
            assert!(w.makeFirstResponder(Some(&rows)));
            super::mac::send_key(w, "\t", 48, objc2_app_kit::NSEventModifierFlags::Shift);
            assert_eq!(rows.selectedRow(), 10);
            enter(w);
            return Some(13);
        }
        13 => {
            assert_eq!(personas(w).selectedRow(), 10);
            println!(
                "AppKit reached the last of twelve named personas at 640 × 480 and moved back"
            );
            press(w, "move-in-close");
            w.setContentSize(objc2_foundation::NSSize::new(1120., 760.));
            return Some(4);
        }
        4 => {
            assert!(fixture.snapshot().expect("fixture").agents.is_empty());
            assert!(shortcut(w, "k", 40, false));
            type_field(w, "command-query", "Move in");
            enter(w);
        }
        5 => press(w, "move-in-make"),
        6 => {
            capture("review");
            press(w, "move-in-create");
        }
        7 => {
            let crew = fixture.snapshot().expect("fixture");
            assert_eq!(crew.agents.len(), 1);
            let agent = &crew.agents[0];
            assert!(agent.memory.is_empty());
            assert_eq!(
                pending_memory_proposals(&crew, &agent.id)[0].memory,
                "The orchard committee meets on Mondays."
            );
            capture("proposal");
            press(w, "move-in-open-bruh");
        }
        8 => {
            let crew = fixture.snapshot().expect("fixture");
            assert!(crew.agents[0].memory.is_empty());
            assert_eq!(crew.proposals[0].status, ProposalStatus::Pending);
            capture("pending-memory");
            return None;
        }
        _ => unreachable!(),
    }
    Some(step + 1)
}

fn drive(
    fixture: Fixture,
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    step: usize,
    deadline: Instant,
) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "Move in stalled at {step}");
        advance(step, &dir, &fixture)
    });
    if let Ok(Some(next)) = result {
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_millis(100)).expect("short dispatch delay"),
                move || drive(fixture, root, dir, next, deadline),
            )
            .expect("schedule Move in step");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit Move in passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    let fixture = Fixture::default();
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_move_in(fixture.clone(), true)
        .with_code(super::code::Fixture)
        .with_runtimes(super::provider_setup::Fixture::default())
        .with_phone_host(|_| Box::<super::sharing::Fixture>::default())
        .with_automations(Crew(fixture.clone()))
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
        drive(
            fixture,
            root,
            dir,
            0,
            Instant::now() + Duration::from_secs(14),
        )
    });
    peel::run("Peel checks", 1120, 760, model)
}
