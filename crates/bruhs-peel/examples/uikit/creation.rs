use super::*;
use bruhs_models::{
    mobile::{MobileAction, MobileLinkStatus, MobileLinkedDraft, MobileProject, MobileScope},
    Uuid,
};
use bruhs_peel::companion::pages::{Data, Drafts, Request};
use objc2_foundation::{NSIndexPath, NSString};

use std::sync::atomic::AtomicBool;

static RESERVED: AtomicBool = AtomicBool::new(false);
static REVOKED: AtomicBool = AtomicBool::new(false);
const FILE: &str = "notes.txt\nGarden";
const SPEECH: &str = "by bicycle";
const FIRST: &str = "Make a café map for the weekend.";
const DRAFT: &str = "Save this café draft.";
const NEXT: &str = "Other thread.";
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Directory,
    Dock,
    Preferences,
    Usage,
    Reenter,
    Portrait,
    Editing,
    Landscape,
    Restored,
    Models,
    Chosen,
    Projects,
    Selected,
    Inactive,
    Resumed,
    Host,
    Tools,
    Attached,
    Listening,
    Dictated,
    EmptyTools,
    Empty,
    SwitchDraft,
    Switch,
    Reconnected,
    Fresh,
    Threads,
    First,
    Other,
    Return,
    Check,
    Reopen,
    Revoked,
}
thread_local! {
    static STAGE: Cell<Stage> = const { Cell::new(Stage::Directory) };
    static START: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(super) fn expect_revoked() -> bool {
    STAGE.get() == Stage::Revoked
}

pub(super) fn enabled() -> bool {
    std::env::args().any(|arg| arg == "--creation")
}

fn advance(stage: Stage) {
    STAGE.set(stage);
    START.set(None);
}

pub(super) fn catalog() -> Catalog {
    if crate::projects::keys::catalog_refresh::enabled() {
        return crate::projects::keys::catalog_refresh::catalog();
    }
    if let Some(mode) = crate::projects::preferences::mode() {
        return crate::projects::preferences::catalog(read_only(), mode);
    }
    let mut conn = read_only();
    if crate::projects::usage::allowed() {
        conn.device.scopes.insert(MobileScope::Usage);
    }
    conn.device
        .scopes
        .extend([MobileScope::Prompt, MobileScope::LinkedDrafts]);
    conn.device_inputs = Some(bruhs_peel::companion::media::Device {
        document: || Box::pin(async { Ok(Some(FILE.to_owned())) }),
        permission: || Box::pin(async { Ok(()) }),
        record: || Ok(Box::new(|| Box::pin(async { Ok(SPEECH.to_owned()) }))),
    });
    conn.submit = Some(Arc::new(|action| {
        let MobileAction::OpenLinkedDraft { target } = action else {
            panic!("creation probe must never send a prompt")
        };
        assert_eq!(target.project_id, Some(Uuid::from_u128(5)));
        assert!(!RESERVED.swap(true, Ordering::AcqRel));
        Ok(bruhs_peel::companion::commands::Outcome::Opened(
            Uuid::from_u128(7),
        ))
    }));
    conn.drafts = Some(Drafts {
        values: Default::default(),
        save: Arc::new(|_, _| {
            assert!(reservation().is_none(), "unexpected unguarded write");
            Ok(())
        }),
    });
    conn.read = Arc::new(|request| match request {
        Request::Limits(None) => Ok(Data::Limits(crate::projects::usage::limits())),
        Request::History(query) => Ok(Data::History(Box::new(
            crate::projects::usage::load_history(query.days),
        ))),
        Request::CheckCreation if REVOKED.load(Ordering::Acquire) => Err(Failure::Access),
        Request::CheckCreation => Ok(Data::CreationAllowed),
        Request::Projects => Ok(Data::Projects(vec![MobileProject {
            name: "Garden".into(),
            id: Uuid::from_u128(5),
            existing_only: false,
            current: true,
            branch: Some("main".into()),
        }])),
        Request::Models(_) => Ok(Data::Models(vec![])),
        Request::Link(link_id) => {
            assert_eq!(link_id, Uuid::from_u128(7));
            assert!(RESERVED.load(Ordering::Acquire));
            Ok(Data::Linked(MobileLinkedDraft {
                link_id,
                state: MobileLinkStatus::Ready {
                    thread_id: "new".into(),
                    model: "default".into(),
                    without_project: false,
                    model_fallback: false,
                },
            }))
        }
        _ => Err(Failure::Access),
    });
    let mut first = crate::catalog::threads().remove(3);
    first.needs_answer = false;
    if crate::projects::paired() {
        first.updated_at_ms = bruhs_models::EpochMs::now()
            .as_millis()
            .saturating_sub(180_000);
        if std::env::args().any(|arg| arg == "--short-project") {
            first.project = "Q".into();
            conn.host = "Test laptop ".repeat(12);
        }
    }
    let mut second = first.clone();
    if std::env::args().any(|arg| arg == "--short-project") {
        second.project = "Trail".into();
    }
    second.id = "next".into();
    second.title = "Check the map".into();
    second.updated_at_ms = first.updated_at_ms.saturating_sub(60_000);
    let mut entries = vec![first.clone(), second];
    crate::projects::keys::configure(&mut entries, &mut conn);
    if crate::projects::working::enabled() {
        crate::projects::working::append(&mut entries);
    }
    let mut catalog = Catalog::new(entries.clone(), Default::default(), move |id, _| {
        if id == "new" {
            let mut page = crate::catalog::history(first.clone());
            page.thread.id = id.into();
            page.thread.title = "New thread".into();
            page.thread.state = MobileThreadState::Idle;
            page.thread.last_turn = None;
            page.messages.clear();
            page.next_before = None;
            page.queued_prompts = 0;
            page.model = "default".into();
            return Ok(page);
        }
        let thread = entries
            .iter()
            .find(|thread| thread.id == id)
            .expect("synthetic thread");
        Ok(crate::catalog::history(thread.clone()))
    })
    .with_connection(conn);
    if reservation().is_some() {
        catalog.set_link_writer(Arc::new(save_reserved));
    }
    catalog
}

fn select(root: &UIView, key: &str, index: isize) {
    let list = control(root, key)
        .expect("list")
        .downcast::<UITableView>()
        .expect("table");
    let path = NSIndexPath::indexPathForRow_inSection(index, 0);
    list.delegate()
        .expect("delegate")
        .tableView_didSelectRowAtIndexPath(&list, &path);
}

fn edit(root: &UIView, key: &str, text: &str) {
    let editor = control(root, key)
        .expect("visible editor")
        .downcast::<UITextView>()
        .expect("editor");
    assert!(editor.becomeFirstResponder());
    editor.insertText(&NSString::from_str(text));
    assert_eq!(editor.text().to_string(), text);
}

fn navigation(root: &UIView, active: Option<&str>) {
    let mtm = root.mtm();
    for (key, title) in [
        ("threads", "Threads"),
        ("usage", "Usage"),
        ("settings", "Settings"),
    ] {
        let view = control(root, key);
        let Some(expected) = active else {
            assert!(view.is_none(), "creation tabs covered the keyboard");
            continue;
        };
        let view = view.expect("creation navigation missing");
        assert!(view.isAccessibilityElement(mtm));
        assert_eq!(
            view.accessibilityLabel(mtm)
                .expect("destination")
                .to_string(),
            title
        );
        assert!(view.frame().size.height >= 44. && view.frame().size.width >= 44.);
        // SAFETY: UIKit owns the selected-state trait constant.
        let selected = unsafe { UIAccessibilityTraitSelected };
        assert_eq!(
            view.accessibilityTraits(mtm) & selected != 0,
            key == expected
        );
    }
}

pub(super) fn check(root: &UIView) -> Option<&'static str> {
    if let Some(mode) = reservation() {
        return check_reservation(root, mode);
    }
    let stage = STAGE.get();
    let size = root.bounds().size;
    let scene = root.window()?.windowScene()?;
    let delegate = scene.delegate()?;
    match stage {
        Stage::Directory => {
            control(root, "new-thread")?;
            advance(Stage::Dock);
            press(root, "new-thread");
            return None;
        }
        Stage::Dock => {
            control(root, "draft")?;
            navigation(root, Some("threads"));
            advance(Stage::Preferences);
            press(root, "settings");
            return None;
        }
        Stage::Preferences => {
            control(root, "settings-title")?;
            navigation(root, Some("settings"));
            advance(Stage::Usage);
            press(root, "usage");
            return None;
        }
        Stage::Usage => {
            control(root, "usage-access")?;
            navigation(root, Some("usage"));
            advance(Stage::Reenter);
            press(root, "threads");
            return None;
        }
        Stage::Reenter => {
            control(root, "new-thread")?;
            navigation(root, Some("threads"));
            advance(Stage::Portrait);
            press(root, "new-thread");
            return None;
        }
        Stage::Portrait => {
            control(root, "change-project")?;
        }
        Stage::Landscape if size.width < size.height => return None,
        Stage::Restored if size.width > size.height => return None,
        Stage::Models => {
            control(root, "models")?;
            navigation(root, Some("threads"));
            advance(Stage::Chosen);
            select(root, "models", 0);
            return None;
        }
        Stage::Projects => {
            control(root, "sources")?;
            navigation(root, Some("threads"));
            advance(Stage::Selected);
            select(root, "sources", 0);
            return None;
        }
        Stage::Host => {
            control(root, "discard-notice")?;
            navigation(root, Some("threads"));
            control(root, "switch-host")?;
            advance(Stage::Tools);
            press(root, "close-creation-tools");
            press(root, "creation-tools");
            return None;
        }
        Stage::Tools => {
            let empty = control(root, "create-empty")?
                .downcast::<UIButton>()
                .expect("create empty");
            assert!(!empty.isEnabled());
            advance(Stage::Attached);
            press(root, "creation-file");
            return None;
        }
        Stage::EmptyTools => {
            let empty = control(root, "create-empty")?
                .downcast::<UIButton>()
                .expect("create empty");
            assert!(empty.isEnabled());
            advance(Stage::Empty);
            press(root, "create-empty");
            return None;
        }
        Stage::Empty => {
            let editor = control(root, "message")?
                .downcast::<UITextView>()
                .expect("new thread");
            assert!(editor.text().to_string().is_empty());
            assert!(RESERVED.load(Ordering::Acquire));
            advance(Stage::SwitchDraft);
            press(root, "back");
            press(root, "new-thread");
            return None;
        }
        Stage::SwitchDraft => {
            if !control(root, "creation-host")?
                .downcast::<UIButton>()
                .expect("host")
                .isEnabled()
            {
                return None;
            }
            edit(root, "draft", FIRST);
            advance(Stage::Switch);
            press(root, "creation-host");
            return None;
        }
        Stage::Switch => {
            control(root, "discard-notice")?;
            navigation(root, Some("threads"));
            advance(Stage::Reconnected);
            press(root, "switch-host");
            return None;
        }
        Stage::Reconnected => {
            control(root, "new-thread")?;
            advance(Stage::Fresh);
            press(root, "new-thread");
            return None;
        }
        Stage::Fresh => {
            let editor = control(root, "draft")?
                .downcast::<UITextView>()
                .expect("new draft");
            assert!(editor.text().to_string().is_empty());
            edit(root, "draft", FIRST);
            advance(Stage::Revoked);
            delegate.sceneWillResignActive(&scene);
            REVOKED.store(true, Ordering::Release);
            delegate.sceneDidBecomeActive(&scene);
            return None;
        }
        Stage::Revoked => {
            control(root, "error")?;
            assert!(
                control(root, "draft").is_none()
                    && control(root, "create-send").is_none()
                    && control(root, "message").is_none()
            );
            return Some("paired-creation");
        }
        Stage::Inactive => {
            assert!(control(root, "draft").is_none() && control(root, "create-send").is_none());
            advance(Stage::Resumed);
            delegate.sceneDidBecomeActive(&scene);
            return None;
        }
        Stage::Threads => {
            control(root, "directory")?;
            advance(Stage::First);
            select(root, "results", 0);
            return None;
        }
        Stage::First | Stage::Other | Stage::Return | Stage::Check => {
            control(root, "message")?;
        }
        _ => {
            control(root, "draft")?;
        }
    }
    let Some(since) = START.get() else {
        println!("CREATION_READY {stage:?}");
        START.set(Some(Instant::now()));
        return None;
    };
    let snap = matches!(
        stage,
        Stage::Portrait | Stage::Editing | Stage::Landscape | Stage::Attached
    ) && std::env::args().any(|arg| arg == "--capture-creation");
    if since.elapsed()
        < Duration::from_millis(if snap {
            2000
        } else if matches!(
            stage,
            Stage::Landscape | Stage::Restored | Stage::Editing | Stage::Attached
        ) {
            900
        } else {
            180
        })
    {
        return None;
    }
    if let Some(draft) = control(root, "draft") {
        let editor = draft.downcast::<UITextView>().expect("draft");
        let keyboard = root.keyboardLayoutGuide().layoutFrame();
        println!(
            "CREATION_SIZE {stage:?} editor={:?} keyboard={:?}",
            editor.frame(),
            keyboard
        );
        if matches!(stage, Stage::Attached | Stage::Listening | Stage::Dictated) {
            let suffix = if stage == Stage::Dictated {
                format!(" {SPEECH}")
            } else {
                String::new()
            };
            assert_eq!(
                editor.text().to_string(),
                format!("{FIRST}\n\n{FILE}{suffix}")
            );
        } else if !matches!(stage, Stage::Portrait | Stage::Reopen) {
            assert_eq!(editor.text().to_string(), FIRST);
        }
        if matches!(
            stage,
            Stage::Portrait | Stage::Editing | Stage::Landscape | Stage::Restored | Stage::Attached
        ) {
            let covered = keyboard.size.height > 0.
                && keyboard.origin.y > 0.
                && keyboard.origin.y < size.height - root.safeAreaInsets().bottom - 0.5;
            if covered {
                let frame = editor.frame();
                assert!(
                    frame.origin.y + frame.size.height <= keyboard.origin.y,
                    "restored draft is behind the keyboard"
                );
            }
            navigation(root, (!covered).then_some("threads"));
            println!(
                "CREATION_DOCK {stage:?} keyboard={covered} tabs={}",
                !covered
            );
        }
        if stage == Stage::Portrait {
            for key in [
                "back",
                "creation-host",
                "choose-project",
                "change-project",
                "creation-tools",
                "model",
                "creation-dictate",
            ] {
                let frame = control(root, key).expect("creation control").frame();
                assert!(
                    frame.size.width >= 44. && frame.size.height >= 44.,
                    "small creation button {key} {frame:?}"
                );
            }
            for (key, title, side) in [
                ("creation-host", "Choose computer, Test laptop", 18.),
                ("change-project", "Change project, Garden · main", 16.),
            ] {
                let button = control(root, key)?
                    .downcast::<UIButton>()
                    .expect("creation selector");
                let spoken = button
                    .accessibilityLabel(root.mtm())
                    .expect("selector label");
                assert_eq!(spoken.to_string(), title);
                let visual = button.currentAttributedTitle().expect("decorated selector");
                let text = visual.string().to_string();
                if peel::ios_text_scale() >= 2. && size.height >= 480. {
                    assert!(
                        button.bounds().size.height >= 60.,
                        "selector height ignored enlarged text"
                    );
                    // SAFETY: Every selector title has a non-empty first run with a native font.
                    let size = unsafe {
                        visual
                            .attribute_atIndex_effectiveRange(
                                NSFontAttributeName,
                                0,
                                std::ptr::null_mut(),
                            )
                            .expect("selector font")
                            .downcast::<UIFont>()
                            .expect("native font")
                            .pointSize()
                    };
                    assert!(size >= 26.);
                }
                let prefix = text.split_once('\u{fffc}').expect("selector mark").0;
                // SAFETY: The object replacement character is present at this UTF-16 index.
                let icon = unsafe {
                    visual.attribute_atIndex_effectiveRange(
                        NSAttachmentAttributeName,
                        prefix.encode_utf16().count(),
                        std::ptr::null_mut(),
                    )
                }
                .expect("inline selector image")
                .downcast::<NSTextAttachment>()
                .expect("image attachment");
                assert!(icon.image().is_some());
                assert_eq!(icon.bounds().size.width, side);
                assert!(button.currentImage().is_some(), "missing chevron");
            }
            let compact = size.width / peel::ios_text_scale() >= 330.;
            assert_eq!(
                control(root, "create-send").is_none(),
                compact,
                "wrong empty composer mode"
            );
            if compact {
                let frame = editor.frame();
                let left = control(root, "creation-tools").expect("tools").frame();
                let right = control(root, "model").expect("model").frame();
                assert!(left.origin.x + left.size.width <= frame.origin.x);
                assert!(frame.origin.x + frame.size.width <= right.origin.x);
                assert_eq!(frame.size.height, 44.);
                assert_eq!(frame.origin.y, left.origin.y);
            }
        }
        if matches!(stage, Stage::Editing | Stage::Landscape | Stage::Attached) {
            assert!(
                editor.frame().size.height >= 38.,
                "creation draft collapsed under the keyboard"
            );
            let send = control(root, "create-send")?.frame();
            assert!(send.size.height >= 44. && send.size.width >= 44.);
            assert!(send.origin.y + send.size.height <= keyboard.origin.y);
        }
    }
    match stage {
        Stage::Portrait => {
            advance(Stage::Editing);
            edit(root, "draft", FIRST);
        }
        Stage::Editing => {
            advance(Stage::Landscape);
            sizing::rotate(root, UIInterfaceOrientationMask::Landscape);
        }
        Stage::Landscape => {
            advance(Stage::Restored);
            sizing::rotate(root, UIInterfaceOrientationMask::Portrait);
        }
        Stage::Restored => {
            advance(Stage::Models);
            press(root, "model");
        }
        Stage::Chosen => {
            assert!(
                control(root, "draft")?.isFirstResponder(),
                "model picker dropped creation focus"
            );
            advance(Stage::Projects);
            press(root, "change-project");
        }
        Stage::Selected => {
            assert!(
                control(root, "draft")?.isFirstResponder(),
                "project picker dropped creation focus"
            );
            advance(Stage::Inactive);
            delegate.sceneWillResignActive(&scene);
        }
        Stage::Resumed => {
            advance(Stage::Host);
            press(root, "creation-host");
        }
        Stage::Attached => {
            assert!(control(root, "draft")?.isFirstResponder());
            advance(Stage::Listening);
            press(root, "creation-dictate");
        }
        Stage::Listening => {
            let send = control(root, "create-send")?
                .downcast::<UIButton>()
                .expect("send");
            assert!(!send.isEnabled());
            advance(Stage::Dictated);
            press(root, "creation-dictate");
        }
        Stage::Dictated => {
            advance(Stage::Threads);
            press(root, "back");
        }
        Stage::First | Stage::Other => {
            let first = stage == Stage::First;
            edit(root, "message", if first { DRAFT } else { NEXT });
            advance(if first { Stage::Other } else { Stage::Return });
            if control(root, "thread-sidebar").is_some() {
                select(root, "thread-sidebar", isize::from(first));
            } else {
                press(root, "back");
                select(root, "results", isize::from(first));
            }
        }
        Stage::Return => {
            let editor = control(root, "message")?
                .downcast::<UITextView>()
                .expect("draft");
            assert_eq!(editor.text().to_string(), DRAFT);
            advance(Stage::Check);
            delegate.sceneWillResignActive(&scene);
            delegate.sceneDidBecomeActive(&scene);
        }
        Stage::Check => {
            let editor = control(root, "message")?
                .downcast::<UITextView>()
                .expect("draft");
            assert_eq!(editor.text().to_string(), DRAFT);
            advance(Stage::Reopen);
            press(root, "back");
            press(root, "new-thread");
        }
        Stage::Reopen => {
            advance(Stage::EmptyTools);
            press(root, "creation-tools");
        }
        _ => unreachable!(),
    }
    None
}

static SAVE_STARTED: AtomicBool = AtomicBool::new(false);
static RELEASE_SAVE: AtomicBool = AtomicBool::new(false);
static SAVE_DONE: AtomicBool = AtomicBool::new(false);
static STORED: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
const OTHER_EDIT: &str = "Concurrent café edit 🍊";

fn reservation() -> Option<&'static str> {
    if std::env::args().any(|arg| arg == "--reservation-conflict") {
        Some("reservation-conflict")
    } else if std::env::args().any(|arg| arg == "--reservation-interrupt") {
        Some("reservation-interrupt")
    } else {
        None
    }
}

fn save_reserved(thread: &str, expected: &str, value: &str) -> Result<(), Failure> {
    assert_eq!(thread, "new");
    assert!(expected.is_empty());
    assert_eq!(value, FIRST);
    assert!(!SAVE_STARTED.swap(true, Ordering::AcqRel));
    let start = Instant::now();
    while !RELEASE_SAVE.load(Ordering::Acquire) {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "saving the first draft blocked the UI"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut stored = STORED.lock().expect("draft storage");
    let result = if stored.as_str() == expected {
        *stored = value.to_owned();
        Ok(())
    } else {
        Err(Failure::Storage)
    };
    drop(stored);
    SAVE_DONE.store(true, Ordering::Release);
    result
}

fn check_reservation(root: &UIView, mode: &'static str) -> Option<&'static str> {
    use crate::live::review::hold_at;
    thread_local! {static STEP:Cell<usize>=const{Cell::new(0)};}
    let conflict = mode == "reservation-conflict";
    let scene = root.window()?.windowScene()?;
    let delegate = scene.delegate()?;
    let editor = |key| {
        control(root, key)
            .expect("draft")
            .downcast::<UITextView>()
            .expect("editor")
            .text()
            .to_string()
    };
    let step = STEP.get();
    match step {
        0 => {
            control(root, "new-thread")?;
            press(root, "new-thread");
        }
        1 => {
            control(root, "draft")?;
            control(root, "change-project")?;
            edit(root, "draft", FIRST);
        }
        2 => {
            let send = control(root, "create-send")?
                .downcast::<UIButton>()
                .expect("first prompt");
            if !send.isEnabled() || hold_at("draft") {
                return None;
            }
            assert_eq!(editor("draft"), FIRST);
            START.set(Some(Instant::now()));
            press(root, "create-send");
        }
        3 => {
            if !SAVE_STARTED.load(Ordering::Acquire) {
                return None;
            }
            assert!(RESERVED.load(Ordering::Acquire));
            assert!(control(root, "close-progress").is_none());
            assert!(control(root, "message").is_none());
            let caption = control(root, "progress")?
                .accessibilityLabel(root.mtm())?
                .to_string();
            assert_eq!(caption, "Saving draft…");
            if let Some(start) = START.take() {
                println!("RESERVATION saving_ms={}", start.elapsed().as_millis());
            }
            if hold_at("saving") {
                return None;
            }
            if conflict {
                *STORED.lock().expect("draft storage") = OTHER_EDIT.to_owned();
            } else {
                delegate.sceneWillResignActive(&scene);
            }
            RELEASE_SAVE.store(true, Ordering::Release);
        }
        4 => {
            if !SAVE_DONE.load(Ordering::Acquire) {
                return None;
            }
            if conflict {
                let back = control(root, "close-progress")?
                    .downcast::<UIButton>()
                    .expect("back");
                assert!(back.isEnabled() && back.bounds().size.height >= 44.);
                assert_eq!(back.accessibilityLabel(root.mtm())?.to_string(), "Back");
                let error = control(root, "progress")?
                    .downcast::<UILabel>()
                    .expect("conflict");
                let font = review::verify_notice(
                    root,
                    "progress",
                    "Couldn’t update the saved draft. Check it before trying again.",
                );
                assert_eq!(error.numberOfLines(), 0);
                let size = error.bounds().size;
                let mut limit = size;
                limit.height = f64::MAX;
                let needed = error.sizeThatFits(limit);
                assert!(needed.width <= size.width + 1. && needed.height <= size.height + 1.);
                if START.get().is_none() {
                    START.set(Some(Instant::now()));
                    println!("RESERVATION font={font} width={} height={} needed_width={} needed_height={}",size.width,size.height,needed.width,needed.height);
                }
                if hold_at("conflict") {
                    return None;
                }
                press(root, "close-progress");
            } else {
                assert!(control(root, "message").is_none());
                assert!(control(root, "draft").is_none());
                delegate.sceneDidBecomeActive(&scene);
            }
        }
        5 => {
            let key = if conflict { "draft" } else { "message" };
            control(root, key)?;
            assert_eq!(editor(key), FIRST);
            if conflict {
                assert!(control(root, "message").is_none());
            } else {
                assert!(control(root, "draft-mode")?
                    .accessibilityLabel(root.mtm())?
                    .to_string()
                    .contains("Review"));
            }
            assert_eq!(
                STORED.lock().expect("draft storage").as_str(),
                if conflict { OTHER_EDIT } else { FIRST }
            );
            if hold_at(if conflict { "kept" } else { "review" }) {
                return None;
            }
            println!(
                "RESERVATION {mode} reservations=1 writes={} prompts=0",
                usize::from(!conflict)
            );
            return Some(mode);
        }
        _ => unreachable!(),
    }
    STEP.set(step + 1);
    None
}
