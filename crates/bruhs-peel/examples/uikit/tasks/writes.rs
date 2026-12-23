use super::*;
use crate::live::review::{hold_at, verify_notice};
use bruhs_models::coordination::{CoordinationCommand, TaskState};
use bruhs_peel::companion::{paired::Failure, tasks::Write};
use objc2::rc::Retained;
use objc2_foundation::NSString;
use std::sync::atomic::AtomicBool;

static POSTS: AtomicUsize = AtomicUsize::new(0);
static HIDDEN: AtomicBool = AtomicBool::new(false);
static SAVED: AtomicBool = AtomicBool::new(false);
static ACK: AtomicBool = AtomicBool::new(false);
const RECEIPT: Uuid = Uuid::from_u128(71);

pub(super) fn enabled(mode: &str) -> bool {
    matches!(mode, "task-message" | "task-proposal")
}

fn snapshot(mode: &str) -> State {
    let mut data = state(mode);
    let current = Arc::get_mut(&mut data.snapshot).expect("unique fixture");
    let report = &mut current.tasks[0];
    report.state = TaskState::Completed;
    report.approvals.clear();
    report.live_output.clear();
    if mode == "task-proposal" {
        current.can_control = false;
        current.tasks.truncate(1);
        let task = &mut current.tasks[0];
        task.project_path.clear();
        task.working_path.clear();
    } else if POSTS.load(Ordering::SeqCst) >= 2 {
        if POSTS.load(Ordering::SeqCst) == 3 {
            report.messages.push(
                serde_json::from_value(json!({"role":"user","text":DRAFT,"at":3}))
                    .expect("accepted message"),
            );
        }
        current.tasks.reverse();
    }
    data
}

fn receipt(mode: &str) -> Pending {
    Pending {
        id: RECEIPT,
        description: if mode == "task-message" {
            "Send message"
        } else {
            "Guest proposal"
        }
        .into(),
        at: 71,
    }
}

pub(super) fn connection(mode: &'static str) -> Connection {
    Connection {
        name: "Test server".into(),
        initial: snapshot(mode),
        drafts: Default::default(),
        save_draft: Arc::new(|id, text| {
            assert_eq!(id, "report");
            if text.is_empty() {
                assert_eq!(POSTS.load(Ordering::SeqCst), 3);
            } else {
                assert_eq!(text, DRAFT);
            }
            SAVED.store(!text.is_empty(), Ordering::SeqCst);
            Ok(())
        }),
        perform: Arc::new(move |request| match request {
            Request::Refresh => {
                let mut state = snapshot(mode);
                if POSTS.load(Ordering::SeqCst) == 2 && !ACK.load(Ordering::SeqCst) {
                    state.pending = Some(receipt(mode));
                }
                Ok(Outcome::Loaded(state))
            }
            Request::Acknowledge(id) => {
                assert_eq!(id, RECEIPT);
                assert!(!ACK.swap(true, Ordering::SeqCst));
                Ok(Outcome::Loaded(snapshot(mode)))
            }
            Request::Submit(write, description) => {
                assert_eq!(description, receipt(mode).description);
                assert!(SAVED.load(Ordering::SeqCst));
                match write {
                    Write::Proposal(text) => {
                        assert_eq!(mode, "task-proposal");
                        assert_eq!(text, DRAFT);
                    }
                    Write::Command(command) => {
                        assert_eq!(mode, "task-message");
                        assert!(matches!(*command, CoordinationCommand::Send { id, prompt }
                            if id.as_str() == "report" && prompt == DRAFT));
                    }
                }
                match POSTS.fetch_add(1, Ordering::SeqCst) {
                    0 => Ok(Outcome::Rejected),
                    1 => {
                        let start = Instant::now();
                        while !HIDDEN.load(Ordering::SeqCst) {
                            assert!(start.elapsed() < Duration::from_secs(10), "no interruption");
                            std::thread::sleep(Duration::from_millis(10));
                        }
                        Ok(Outcome::Uncertain(receipt(mode)))
                    }
                    2 => {
                        assert!(ACK.load(Ordering::SeqCst));
                        let mut next = snapshot(mode);
                        if mode == "task-message" {
                            let tasks = Arc::get_mut(&mut next.snapshot).expect("unique fixture");
                            tasks.tasks.last_mut().expect("report").state = TaskState::Ready;
                        }
                        Ok(Outcome::Accepted(next))
                    }
                    3 => Err(Failure::Access),
                    _ => panic!("unexpected task replay"),
                }
            }
        }),
    }
}

thread_local! {
    static STEP: Cell<u8> = const { Cell::new(0) };
    static OLD: Cell<Option<Retained<UITextView>>> = const { Cell::new(None) };
}

fn check_draft(root: &UIView, key: &str, enabled: bool) {
    assert_eq!(editor(root, "task-draft").text().to_string(), DRAFT);
    assert_eq!(spoken(root, "task-title"), "Weekly report");
    assert_eq!(button(root, key).isEnabled(), enabled);
    if key == "task-propose" {
        for id in [
            "task-send",
            "task-review",
            "task-cancel",
            "task-verify",
            "task-side",
        ] {
            assert!(control(root, id).is_none());
        }
    }
}

pub(super) fn check(root: &UIView, mode: &'static str) -> Option<&'static str> {
    let owner = mode == "task-message";
    let key = if owner { "task-send" } else { "task-propose" };
    let field = if owner { "Message" } else { "Proposal" };
    let posts = POSTS.load(Ordering::SeqCst);
    let stage = STEP.get();
    let list = || control(root, "tasks-list")?.downcast::<UITableView>().ok();
    match stage {
        0 | 4 => {
            let rows = list()?;
            assert_eq!(rows.numberOfRowsInSection(0), if owner { 4 } else { 1 });
            select(&rows, 0);
        }
        1 | 14 => {
            if stage == 14 && control(root, "task-busy").is_some() {
                return None;
            }
            control(root, "task-draft")?;
            write(root, "task-draft", field);
        }
        2 | 15 => {
            keyboard(root, "task-draft");
            check_draft(root, key, true);
            activate(root, key);
        }
        3 => {
            control(root, "task-notice")?;
            assert_eq!(posts, 1);
            check_draft(root, key, true);
            verify_notice(root, "task-notice", "The host declined this request.");
            verify_returned_draft(root, key);
            if hold_at("declined") {
                return None;
            }
            scroll_after_rejection(root);
            STEP.set(17);
            return None;
        }
        17 => {
            let field = editor(root, "task-draft");
            let offset = field
                .superview()
                .expect("details")
                .downcast::<UIScrollView>()
                .expect("scroll")
                .contentOffset()
                .y;
            println!("TASK_MANUAL after_layout={offset}");
            assert!(
                offset.abs() < 1.,
                "repeated reveal overrode a manual scroll"
            );
            assert_eq!(posts, 1);
            OLD.set(Some(field));
            activate(root, "tasks-back");
            STEP.set(4);
            return None;
        }
        5 => {
            control(root, "task-draft")?;
            let old = OLD.take().expect("detached draft");
            assert!(old.window().is_none());
            old.setText(Some(&NSString::from_str("late update")));
            old.delegate()
                .expect("retained delegate")
                .textViewDidChange(&old);
        }
        6 => {
            check_draft(root, key, true);
            activate(root, key);
        }
        7 => {
            if posts != 2 {
                return None;
            }
            assert!(!button(root, "tasks-back").isEnabled());
            let scene = root.window()?.windowScene()?;
            scene.delegate()?.sceneWillResignActive(&scene);
            HIDDEN.store(true, Ordering::SeqCst);
        }
        8 => {
            control(root, "task-pending")?;
            assert!(control(root, "task-draft").is_none());
            let scene = root.window()?.windowScene()?;
            scene.delegate()?.sceneDidBecomeActive(&scene);
        }
        9 => {
            control(root, "task-draft")?;
            if !button(root, "tasks-refresh").isEnabled() {
                return None;
            }
            assert_eq!(posts, 2);
            check_draft(root, key, false);
            assert!(!button(root, "task-ack").isEnabled());
            assert!(spoken(root, "task-pending").contains(&receipt(mode).description));
            if hold_at("uncertain") {
                return None;
            }
            activate(root, "tasks-refresh");
        }
        10 => {
            if !button(root, "task-ack").isEnabled() {
                return None;
            }
            check_draft(root, key, false);
            assert_eq!(posts, 2);
            if hold_at("review") {
                return None;
            }
            activate(root, "task-ack");
        }
        11 => {
            if control(root, "task-pending").is_some() {
                return None;
            }
            assert_eq!(posts, 2);
            check_draft(root, key, true);
        }
        12 => activate(root, key),
        13 => {
            control(root, "task-notice")?;
            assert_eq!(posts, 3);
            assert!(!SAVED.load(Ordering::SeqCst));
            assert!(editor(root, "task-draft").text().to_string().is_empty());
            assert!(!button(root, key).isEnabled());
            verify_notice(
                root,
                "task-notice",
                if owner {
                    "Send message accepted by the host."
                } else {
                    "Guest proposal accepted by the host."
                },
            );
            control(root, "task-accepted-icon").expect("acceptance indicator");
            let notice = control(root, "task-notice")?;
            let pane = notice.superview()?.downcast::<UIScrollView>().ok()?;
            let viewport = pane.bounds();
            let frame = notice.frame();
            assert!(
                frame.origin.y >= viewport.origin.y - 1.
                    && frame.origin.y + frame.size.height
                        <= viewport.origin.y + viewport.size.height + 1.,
                "confirmation outside viewport"
            );
            if owner {
                let stop = button(root, "task-cancel").frame().origin.y;
                let ask = button(root, "task-side").frame().origin.y;
                let verify = button(root, "task-verify").frame().origin.y;
                assert!(stop < ask && ask < verify && verify < frame.origin.y);
            } else {
                assert!(button(root, key).frame().origin.y < frame.origin.y);
            }
            println!("TASK_CONFIRM {key} frame={frame:?} pane={viewport:?}");
            assert_eq!(
                editor(root, "task-history")
                    .text()
                    .to_string()
                    .matches(DRAFT)
                    .count(),
                usize::from(owner)
            );
            if hold_at("accepted") {
                return None;
            }
            activate(root, "tasks-refresh");
        }
        16 => {
            control(root, "error")?;
            verify_notice(
                root,
                "error",
                "Access changed. Check the pairing on your computer.",
            );
            for id in [
                "tasks-list",
                "task-history",
                "task-draft",
                "task-review",
                key,
            ] {
                assert!(control(root, id).is_none());
            }
            assert!(SAVED.load(Ordering::SeqCst));
            assert_eq!(posts, 4);
            if hold_at("access") {
                return None;
            }
            println!("TASK_WRITES {mode} posts={posts} replay=0 pending=false draft_retained=true");
            return Some(mode);
        }
        _ => unreachable!(),
    }
    STEP.set(stage + 1);
    None
}

fn verify_returned_draft(root: &UIView, key: &str) {
    let field = editor(root, "task-draft");
    let pane = field
        .superview()
        .expect("task details")
        .downcast::<UIScrollView>()
        .expect("scroll");
    let submit = button(root, key);
    let draft = field.frame();
    let action = submit.frame();
    let available = pane.bounds();
    let mut bounds = field.bounds().size;
    bounds.height = 10000.;
    let required = field.sizeThatFits(bounds).height;
    println!(
        "TASK_RETURN {key} need={required} field={draft:?} submit={action:?} pane={available:?}"
    );
    assert!(required <= draft.size.height + 1., "clipped task draft");
    assert!(
        draft.origin.y >= available.origin.y - 1.,
        "editor above viewport"
    );
    assert!(
        action.origin.y + action.size.height <= available.origin.y + available.size.height + 1.,
        "submission action below viewport"
    );
    assert!(!field.isFirstResponder());
}

fn scroll_after_rejection(root: &UIView) {
    let field = editor(root, "task-draft");
    let pane = field
        .superview()
        .expect("task details")
        .downcast::<UIScrollView>()
        .expect("scroll");
    pane.setContentOffset(Default::default());
    let controller = root
        .window()
        .and_then(|w| w.rootViewController())
        .expect("host");
    let original = controller.additionalSafeAreaInsets();
    let mut narrower = original;
    narrower.right += (root.bounds().size.width - 780.).max(4.);
    let width = pane.bounds().size.width;
    controller.setAdditionalSafeAreaInsets(narrower);
    root.setNeedsLayout();
    root.layoutIfNeeded();
    assert!(
        pane.bounds().size.width < width,
        "task layout did not resize"
    );
    controller.setAdditionalSafeAreaInsets(original);
    root.layoutIfNeeded();
}
