use super::super::{
    creation::replace,
    mac::{draft, secondary_click},
};
use super::*;
use bruhs_models::{
    agent::DEFAULT_AGENT_MODEL,
    thread_link::{ThreadAccess, ThreadOperation, ThreadReply},
    whiteboard::{BoardOperation, BoardRequest},
};
use bruhs_peel::chat::{Event, ThreadCall, Turn};
use std::{
    collections::VecDeque,
    task::{Context, Poll},
};

struct MockTurn(VecDeque<Event>);
impl Turn for MockTurn {
    fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
        self.0.pop_front().map_or(Poll::Pending, Poll::Ready)
    }
}

struct Driver {
    _root: bruhs_os::temp::TempDir,
    store: Store,
    reply: Arc<Mutex<Option<ThreadReply>>>,
    deadline: Instant,
    output: PathBuf,
    reject: bool,
}

impl Driver {
    fn advance(&self, step: usize) -> Option<usize> {
        let w = test_window();
        let window = &*w;
        let save = |name| capture(window, &self.output, name);
        let shown = |key| find_control(window, key).is_some();
        match step {
            0 => {
                replace(&draft(window), "Prepare the review fixture");
                press(window, "send");
            }
            1 => {
                if !self.reject {
                    let threads = control(window, "threads")
                        .downcast::<NSTableView>()
                        .expect("project threads");
                    let menu = (0..threads.numberOfRows()).find_map(|i| {
                        let menu = threads.menuForEvent(&secondary_click(window, &threads, i))?;
                        let row = (0..menu.numberOfItems()).find(|&idx| {
                            menu.itemAtIndex(idx).is_some_and(|item| {
                                item.title().to_string() == "Enable thread messaging"
                            })
                        })?;
                        Some((menu, row))
                    });
                    let Some((menu, row)) = menu else {
                        return Some(step);
                    };
                    menu.performActionForItemAtIndex(row);
                }
                replace(&draft(window), "Propose the orchard label edit");
                press(window, "send");
            }
            2 => {
                let Some(reply) = self.reply.lock().expect("local result").clone() else {
                    return Some(step);
                };
                assert!(reply.ok, "{}", reply.text);
                assert_eq!(
                    serde_json::from_str::<serde_json::Value>(&reply.text).expect("tool result")
                        ["applied"],
                    false
                );
                launch(window);
            }
            3 => {
                if !shown("board-list") {
                    return Some(step);
                }
                enter(window);
            }
            4 => {
                if !shown("board-review") {
                    return Some(step);
                }
                focused(window, "board-surface");
                save("proposal-pending-wide");
                window.setContentSize(NSSize::new(610., 570.));
                press(window, "board-fit");
                save("proposal-pending-narrow");
                window.setContentSize(NSSize::new(1280., 900.));
                press(window, "board-fit");
                press(window, "board-review");
                focused(window, "board-proposal-close");
                for key in [
                    "board-before",
                    "board-after",
                    "board-proposal-details",
                    "board-proposal-reject",
                    "board-proposal-accept",
                ] {
                    assert!(shown(key), "{key}");
                }
                for (key, title) in [
                    ("board-proposal-accept", "Accept exact edit"),
                    ("board-proposal-reject", "Reject"),
                    ("board-proposal-close", "Close preview"),
                ] {
                    let button = control(window, key)
                        .downcast::<objc2_app_kit::NSButton>()
                        .expect("review button");
                    assert_eq!(
                        NSAccessibility::accessibilityLabel(&*button)
                            .expect("review action")
                            .to_string(),
                        title
                    );
                }
                check_label(window, "board-proposal-title", "Review agent edit");
                check_label(
                    window,
                    "board-proposal-description",
                    "Rename Ship to Deliver",
                );
                save("proposal-review-wide");
                send_key(window, "\u{1b}", 53, Mod::empty());
                focused(window, "board-surface");
                window.setContentSize(NSSize::new(610., 570.));
                press(window, "board-fit");
                press(window, "board-review");
                focused(window, "board-proposal-close");
                check_label(
                    window,
                    "board-proposal-description",
                    "Rename Ship to Deliver",
                );
                save("proposal-review-narrow");
                send_key(window, "\u{1b}", 53, Mod::empty());
                focused(window, "board-surface");
                assert_eq!(
                    self.store.boards.lock().expect("boards")[0].board.revision,
                    0
                );
                press(window, "board-review");
                if self.reject {
                    press(window, "board-proposal-reject");
                } else {
                    press(window, "board-proposal-accept");
                }
            }
            5 => {
                if shown("board-review") {
                    return Some(step);
                }
                let data = self.store.boards.lock().expect("boards")[0].clone();
                if self.reject {
                    assert_eq!(data.board.revision, 0);
                    assert_eq!(data.board.shapes["ship"].text, "Ship");
                    focused(window, "board-surface");
                    press(window, "board-fit");
                    save("proposal-rejected-narrow");
                    window.setContentSize(NSSize::new(1280., 900.));
                    press(window, "board-fit");
                    save("proposal-rejected-wide");
                    return None;
                }
                assert_eq!(data.board.revision, 1);
                assert_eq!(data.board.shapes["ship"].text, "Deliver");
                focused(window, "board-surface");
                press(window, "board-fit");
                save("proposal-accepted-narrow");
                window.setContentSize(NSSize::new(1280., 900.));
                press(window, "board-fit");
                save("proposal-accepted-wide");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }

    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Board proposal fixture stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(120)).expect("interval"),
                    move || self.drive(next),
                )
                .expect("schedule");
            return;
        }
        let rejected = self.reject;
        drop(self);
        if result.is_ok() {
            if rejected {
                println!("AppKit board proposals rejected");
            } else {
                println!("AppKit board proposals passed");
            }
        }
        std::process::exit(i32::from(result.is_err()));
    }
}

pub(crate) fn run(output: PathBuf, reject: bool) -> io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    let project = root.path().join("Orchard");
    fs::create_dir(&project)?;
    fs::create_dir_all(&output)?;
    let project_path = project.canonicalize()?.to_string_lossy().into_owned();
    let id = bruhs_models::Uuid::new_v4().to_string();
    let mut board = BoardDocument::empty(id.clone(), project_path.clone(), TITLES[1].into(), 1);
    populate(&mut board);
    board.agent_read = true;
    let mut ship = board.shapes["ship"].clone();
    ship.text = "Deliver".into();
    let edits = serde_json::json!({"operations":[BoardOperation::shape(ship)]}).to_string();
    let store = Store {
        project: project_path,
        boards: Arc::new(Mutex::new(vec![Arc::new(PortableBoard {
            board,
            payloads: Default::default(),
        })])),
    };
    let reply = Arc::new(Mutex::new(None));
    let save = reply.clone();
    let path = root.path().join("desktop.json");
    fs::write(&path, br#"{"threads":[]}"#)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_history(path)
        .with_boards(store.clone());
    let model = desktop_with_files(
        Some(root.path()),
        Some(&project),
        DEFAULT_AGENT_MODEL.into(),
        |_| Ok(Default::default()),
        None,
        services,
        move |request| {
            assert!(request.project_scoped);
            if request.prompt.contains("Prepare the review fixture") {
                assert_eq!(request.thread_access, ThreadAccess::Off);
                return Box::new(MockTurn(VecDeque::from([
                    Event::Text("Ready".into()),
                    Event::Done,
                ])));
            }
            if reject {
                assert_eq!(request.thread_access, ThreadAccess::Off);
                assert!(request.shared_boards_only());
                println!("Shared boards only, thread messaging off");
            } else {
                assert_eq!(request.thread_access, ThreadAccess::Message);
                assert!(!request.shared_boards_only());
            }
            assert!(request.prompt.contains("Propose the orchard label edit"));
            let result = save.clone();
            let call = ThreadCall::new(
                ThreadOperation::Whiteboard {
                    turn_id: "fixture-turn".into(),
                    request: BoardRequest::Propose {
                        board_id: id.clone(),
                        base_revision: 0,
                        description: "Rename Ship to Deliver".into(),
                        edits_json: edits.clone(),
                    },
                },
                move |reply| {
                    assert!(result
                        .lock()
                        .expect("one local answer")
                        .replace(reply)
                        .is_none());
                },
            );
            Box::new(MockTurn(VecDeque::from([Event::Threads(call)])))
        },
    )?;
    peel::assume_key_window(true);
    schedule_driver(false, move || {
        Driver {
            _root: root,
            store,
            reply,
            output,
            reject,
            deadline: Instant::now() + Duration::from_secs(30),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1280, 900, model)
}
