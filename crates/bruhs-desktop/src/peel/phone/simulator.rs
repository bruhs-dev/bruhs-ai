use super::*;
use bruhs_models::logic::user_question::QuestionReply;
use bruhs_models::mobile::{MobileConsole, TerminalInput};
use std::sync::{Arc, Mutex};

fn scenario(log: Arc<Mutex<Vec<&'static str>>>) -> reviews::Events {
    let (tx, rx) = mpsc::unbounded_channel();
    let next = tx.clone();
    let read = chat::Permission::new(
        "read".into(),
        "Read",
        &serde_json::json!({"file_path":"orchard.txt"}),
        move |allow| {
            assert!(allow);
            log.lock().unwrap().push("allowed");
            let log = log.clone();
            let finish = next.clone();
            next.send(reviews::question(move |reply| {
                let QuestionReply::Answer { answers } = reply else {
                    panic!("missing answer")
                };
                assert_eq!(answers.len(), 1);
                assert_eq!(answers[0].selected, [1]);
                assert!(answers[0].text.is_empty() && answers[0].attachments.is_empty());
                log.lock().unwrap().push("pear");
                finish
                    .send(chat::Event::Result {
                        answer: "The fixture is ready.".into(),
                        duration_ms: 15,
                        usage: None,
                    })
                    .unwrap();
                finish.send(chat::Event::Done).unwrap();
                true
            }))
            .unwrap();
            std::future::ready(true)
        },
    );
    tx.send(chat::Event::Permission(read)).unwrap();
    reviews::Events(rx)
}

#[tokio::test]
#[ignore = "driven by scripts/peel_phone.py with a disposable iOS simulator"]
async fn paired_simulator() {
    assert_eq!(
        std::env::var("BRUHS_PHONE_SIMULATOR").as_deref(),
        Ok("loopback")
    );
    let dir = bruhs_os::temp::tempdir().unwrap();
    let launched = Rc::new(RefCell::new(Vec::new()));
    let seen = launched.clone();
    let decisions = Arc::new(Mutex::new(vec![]));
    let log = decisions.clone();
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(dir.path()),
        "codex/test".into(),
        models,
        None,
        local_services(),
        move |turn| {
            seen.borrow_mut().push((turn.model, turn.prompt));
            Box::new(scenario(log.clone()))
        },
    )
    .unwrap();
    serve(app, Scenario::Reviews).await;
    assert_eq!(*decisions.lock().unwrap(), ["allowed", "pear"]);
    assert_eq!(
        launched.borrow().as_slice(),
        [("codex/next".into(), "Check the orchard".into())]
    );
}

struct Console {
    session: Uuid,
    tx: mpsc::UnboundedSender<String>,
    events: Rc<RefCell<Vec<(Uuid, TerminalInput)>>>,
    handled: usize,
}

impl Console {
    fn update(&mut self) {
        let events = self.events.borrow();
        for (session, input) in &events[self.handled..] {
            assert_eq!(*session, self.session);
            let label = match (self.handled, input) {
                (0, TerminalInput::Text(text)) if text == "orchard" => {
                    "Text received without Enter"
                }
                (1, TerminalInput::Enter) => "Enter received",
                (2, TerminalInput::Interrupt) => "Interrupt received",
                _ => panic!("unexpected terminal input"),
            };
            self.tx.send(label.into()).unwrap();
            self.handled += 1;
        }
    }
}

#[tokio::test]
#[ignore = "driven by scripts/peel_phone.py --terminal on a disposable iOS simulator"]
async fn paired_terminal() {
    assert_eq!(
        std::env::var("BRUHS_PHONE_SIMULATOR").as_deref(),
        Ok("loopback")
    );
    let dir = bruhs_os::temp::tempdir().unwrap();
    let (tx, lines) = mpsc::unbounded_channel();
    let session = Uuid::new_v4();
    let events = Rc::new(RefCell::new(vec![]));
    let shell = RefCell::new(Some(console::Synthetic {
        console: MobileConsole {
            session,
            text: String::new(),
        },
        lines,
        received: events.clone(),
    }));
    let services =
        local_services().with_terminal(move |_| Box::new(shell.borrow_mut().take().unwrap()));
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(dir.path()),
        "codex/test".into(),
        models,
        None,
        services,
        |_| panic!("unexpected prompt"),
    )
    .unwrap();
    tx.send("Synthetic console ready".into()).unwrap();
    serve(
        app,
        Scenario::Terminal(Console {
            session,
            tx,
            events,
            handled: 0,
        }),
    )
    .await;
}

#[tokio::test]
#[ignore = "driven by scripts/peel_phone.py --diff with a disposable iOS simulator"]
async fn paired_diff() {
    assert_eq!(
        std::env::var("BRUHS_PHONE_SIMULATOR").as_deref(),
        Ok("loopback")
    );
    let dir = bruhs_os::temp::tempdir().unwrap();
    let repo = diff::repository(dir.path());
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(&repo),
        "codex/test".into(),
        models,
        None,
        local_services(),
        |_| panic!("unexpected prompt"),
    )
    .unwrap();
    serve(app, Scenario::Diff).await;
}

#[tokio::test]
#[ignore = "driven by scripts/peel_phone.py --projects with a disposable iOS simulator"]
async fn paired_projects() {
    assert_eq!(
        std::env::var("BRUHS_PHONE_SIMULATOR").as_deref(),
        Ok("loopback")
    );
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().join("orchard");
    std::fs::create_dir(&root).unwrap();
    let launched = Rc::new(RefCell::new(Vec::new()));
    let seen = launched.clone();
    let app = chat::desktop_with_files(
        Some(dir.path()),
        Some(&root),
        "codex/test".into(),
        models,
        None,
        local_services(),
        move |turn| {
            assert!(turn.project_scoped);
            seen.borrow_mut().push((turn.model, turn.prompt));
            Box::new(Reply(true))
        },
    )
    .unwrap();
    serve(app, Scenario::Projects).await;
    assert_eq!(
        launched.borrow().as_slice(),
        [("codex/next".into(), "Inspect the orchard".into())]
    );
}

#[tokio::test]
#[ignore = "driven by scripts/peel_phone.py --scratch with a disposable iOS simulator"]
async fn paired_scratch() {
    assert_eq!(
        std::env::var("BRUHS_PHONE_SIMULATOR").as_deref(),
        Ok("loopback")
    );
    struct Folders(PathBuf);
    impl chat::ScratchHost for Folders {
        fn create(&self, id: &str) -> Result<PathBuf, String> {
            let path = self.0.join(id);
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            Ok(path)
        }
        fn managed(&self, path: &std::path::Path) -> bool {
            path.parent() == Some(&self.0)
        }
    }
    let dir = bruhs_os::temp::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let root = home.join("orchard");
    std::fs::create_dir(&root).unwrap();
    let scratch = home.join("private-scratch");
    let launched = Rc::new(RefCell::new(Vec::new()));
    let seen = launched.clone();
    let app = chat::desktop_with_files(
        Some(&home),
        Some(&root),
        "codex/test".into(),
        models,
        None,
        local_services()
            .with_live_store(home.join("workspace.json"))
            .with_scratch(Folders(scratch.clone())),
        move |turn| {
            let path = scratch.join(&turn.thread_id);
            assert!(!turn.project_scoped && path.is_dir());
            assert_eq!(turn.project_path.as_deref(), path.to_str());
            seen.borrow_mut().push((turn.model, turn.prompt));
            Box::new(Reply(true))
        },
    )
    .unwrap();
    serve(app, Scenario::Scratch).await;
    assert_eq!(
        launched.borrow().as_slice(),
        [("codex/next".into(), "Inspect scratch".into())]
    );
}

enum Scenario {
    Scratch,
    Projects,
    Reviews,
    Terminal(Console),
    Diff,
}

async fn serve(app: impl App, mut scenario: Scenario) {
    use std::io::Write;
    let mut ui = Session::new(app, 1180., 820.);
    ui.set_clipboard_writer(|link| {
        assert!(parse_pairing(link, false)
            .unwrap()
            .origin
            .starts_with("https://localhost:"));
        println!("PEEL_OFFER {link}");
        std::io::stdout().flush().unwrap();
        true
    });
    assert!(ui.input("threads", Input::DoubleClick(0)));
    assert!(ui.input("rename", Input::Edit("Orchard planning".into())));
    assert!(ui.input("rename", Input::Activate));
    if matches!(scenario, Scenario::Terminal(_)) {
        assert!(ui.input("terminal-toggle", Input::Activate));
        ui.poll_local(|| {});
        assert!(ui.input("terminal-hide", Input::Activate));
    }
    let private = "Private desktop draft";
    assert!(ui.input("draft", Input::Edit(private.into())));
    assert!(ui.shortcut(Shortcut::character(',', false, false), Some("draft")));
    assert!(ui.input("settings-sharing", Input::Activate));
    assert!(ui.input("sharing-start", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-pair-prompts").is_some()).await;
    if matches!(scenario, Scenario::Terminal(_)) {
        assert!(ui.input("sharing-pair-terminal", Input::Activate));
        assert!(ui.input("sharing-terminal-input", Input::Activate));
        assert!(ui.input("sharing-terminal-confirm", Input::Activate));
    } else if matches!(scenario, Scenario::Projects | Scenario::Scratch) {
        assert!(ui.input("sharing-pair-prompts", Input::Activate));
        assert!(ui.input("sharing-projects-toggle", Input::Activate));
        assert!(ui.input("sharing-prompts-confirm", Input::Activate));
    } else if matches!(scenario, Scenario::Diff) {
        assert!(ui.input("sharing-diff", Input::Activate));
        assert!(ui.input("sharing-diff-confirm", Input::Activate));
    } else {
        assert!(ui.input("sharing-pair-approvals", Input::Activate));
        assert!(ui.input("sharing-approvals-prompts", Input::Activate));
        assert!(ui.input("sharing-approvals-confirm", Input::Activate));
    }
    assert!(ui.input("sharing-copy", Input::Activate));
    let mut enable_scratch = matches!(scenario, Scenario::Scratch);
    let (tx, mut rx) = tokio::sync::oneshot::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        let _ = tx.send(line);
    });
    let finished = tokio::time::timeout(Duration::from_secs(510), async {
        loop {
            ui.poll_local(|| {});
            if enable_scratch
                && ui.node("sharing-devices").is_some()
                && ui.node("sharing-copy").is_none()
            {
                assert!(ui.input("sharing-devices", Input::Open(1)));
                assert!(ui.input("sharing-scratch", Input::Activate));
                enable_scratch = false;
            }
            if let Scenario::Terminal(console) = &mut scenario {
                console.update();
            }
            tokio::select! {
                line=&mut rx=>break line.unwrap(),
                ()=tokio::time::sleep(Duration::from_millis(5))=>{}
            }
        }
    })
    .await
    .unwrap();
    assert!(ui.input("sharing-stop", Input::Activate));
    wait(&mut ui, |ui| ui.node("sharing-start").is_some()).await;
    assert!(ui.dismiss_dialog());
    assert_eq!(finished.trim(), "done");
    if let Scenario::Terminal(console) = scenario {
        assert_eq!(console.handled, 3);
    }
    assert!(
        matches!(&ui.node("draft").unwrap().control,peel::Control::Editor{value,..} if value==private)
    );
    assert_eq!(ui.take_focus(), Some("draft"));
}
