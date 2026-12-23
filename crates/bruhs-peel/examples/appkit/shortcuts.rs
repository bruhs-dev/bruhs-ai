use super::{
    creation::{capture, replace},
    local_inbox::type_field,
    mac::{
        control, draft, enter, find_control, press, schedule_driver, send_key, shortcut,
        test_window,
    },
};
use bruhs_models::logic::keybindings::{default_keybindings, Keybinding};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore, KeymapDisk, KeymapFile};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEventModifierFlags as Mod, NSMenu, NSTableView, NSTextField,
    NSTextInputClient,
};
use objc2_foundation::{NSPoint, NSRange, NSSize, NSString};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const CONDITION: &str = "composerFocus && !turnRunning";
const DRAFT: &str = "Review spring planting";

#[derive(Default)]
struct File {
    rules: Vec<Keybinding>,
    changed: bool,
    writes: usize,
    loads: usize,
}

#[derive(Clone, Default)]
struct Bridge(Arc<Mutex<File>>);

impl KeymapFile for Bridge {
    fn open(&self, _: &[Keybinding]) -> Result<KeymapDisk, String> {
        unreachable!()
    }
    fn show(&self) -> Result<(), String> {
        unreachable!()
    }
    fn save(&self, rules: &[Keybinding]) -> Result<KeymapDisk, String> {
        let mut file = self.0.lock().expect("file");
        if file.changed {
            return Ok(KeymapDisk::Conflict);
        }
        file.rules = rules.to_vec();
        file.writes += 1;
        drop(file);
        Ok(KeymapDisk::Current)
    }
    fn load(&self) -> Result<KeymapDisk, String> {
        let mut file = self.0.lock().expect("file");
        file.loads += 1;
        file.changed = false;
        let rules = file.rules.clone();
        drop(file);
        Ok(KeymapDisk::Changed(rules))
    }
    fn reload(&self) -> Result<KeymapDisk, String> {
        let mut file = self.0.lock().expect("file");
        let changed = std::mem::take(&mut file.changed).then(|| file.rules.clone());
        drop(file);
        Ok(changed.map_or(KeymapDisk::Current, KeymapDisk::Changed))
    }
}

thread_local! {
    static OLD_MENU: std::cell::RefCell<Option<Retained<NSMenu>>> = const {std::cell::RefCell::new(None)};
}

struct Scene {
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    deadline: Instant,
    disk: Bridge,
}

impl Scene {
    fn advance(&self, step: usize) -> Option<usize> {
        let window = test_window();
        let w = &*window;
        let ready = [
            "draft",
            "keyboard-search",
            "keyboard-key",
            "keyboard-when-group-0",
            "keyboard-when-variable-1",
            "keyboard-variable-search",
            "keyboard-when-variable-2",
            "keyboard-variable-search",
            "keyboard-condition-done",
            "keyboard-save",
            "keyboard-search",
            "draft",
            "filter",
            "keyboard-search",
            "keyboard-key",
            "keyboard-alternate-list",
            "keyboard-key",
            "keyboard-stale",
            "keyboard-refresh",
            "keyboard-search",
            "draft",
            "local-empty",
            "knowledge-search",
            "local-empty",
            "knowledge-search",
            "local-empty",
            "draft",
            "keyboard-capture-2",
            "keyboard-record",
            "keyboard-search",
            "keyboard-capture-2",
            "keyboard-capture-2",
            "keyboard-capture-1",
            "keyboard-capture-1",
            "keyboard-capture-1",
            "keyboard-capture-1",
            "keyboard-record",
            "keyboard-search",
            "draft",
            "project-filter",
            "draft",
        ];
        if find_control(w, ready[step]).is_none() {
            return Some(step);
        }
        let capture = |name| capture(w, &self.dir, name);
        let field = |key| control(w, key).downcast::<NSTextField>().expect("field");
        let text = |key| field(key).stringValue().to_string();
        let escape = || send_key(w, "\u{1b}", 53, Mod::empty());
        let edit = || {
            type_field(w, "keyboard-search", "Toggle sidebar");
            enter(w);
        };
        let settings = || {
            assert!(shortcut(w, ",", 43, false));
            press(w, "settings-keyboard");
        };
        let menu = || {
            let list = control(w, "keyboard-list")
                .downcast::<NSTableView>()
                .expect("shortcut list");
            assert_eq!(list.numberOfRows(), 1);
            list.menuForEvent(&super::mac::secondary_click(w, &list, 0))
                .expect("options")
        };
        let select = |menu: &NSMenu, name: &str| {
            let index = menu.indexOfItemWithTitle(&NSString::from_str(name));
            assert!(index >= 0, "missing {name}");
            menu.performActionForItemAtIndex(index);
        };
        let keycap = |id: &str, expected: &str| {
            let cap = control(w, id)
                .downcast::<NSButton>()
                .expect("shortcut button");
            let label = cap
                .accessibilityLabel()
                .expect("accessible shortcut")
                .to_string();
            assert_eq!(label, expected);
            assert!(cap.isAccessibilityElement());
            // SAFETY: The button belongs to the mounted test window on the main thread.
            let group = unsafe { cap.superview() }.expect("command cell");
            assert!(
                group
                    .accessibilityChildren()
                    .is_some_and(|children| children.iter().any(|child| child
                        .downcast_ref::<NSButton>()
                        .is_some_and(|button| std::ptr::eq(button, &*cap)))),
                "shortcut is missing from the accessibility group"
            );
            let frame = cap.convertRect_toView(cap.bounds(), None);
            let center = NSPoint::new(
                frame.origin.x + frame.size.width * 0.5,
                frame.origin.y + frame.size.height * 0.5,
            );
            let hit = w
                .contentView()
                .expect("content")
                .hitTest(center)
                .expect("button hit");
            assert!(
                hit.isDescendantOf(&cap),
                "the row intercepted a shortcut click"
            );
            cap
        };
        match step {
            0 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                replace(&chat, DRAFT);
                settings();
            }
            1 => edit(),
            13 => {
                capture("list");
                type_field(w, "keyboard-search", "Toggle sidebar");
                return Some(27);
            }
            27 => {
                capture("filtered");
                w.setContentSize(NSSize::new(680., 720.));
                capture("narrow-filtered");
                let _ = keycap(
                    "keyboard-capture-1",
                    "Change Toggle sidebar shortcut, Command + B",
                );
                let second = keycap(
                    "keyboard-capture-2",
                    &format!("Change Toggle sidebar shortcut, Command + R, {CONDITION}"),
                );
                assert!(second.accessibilityPerformPress());
            }
            28 => {
                assert_eq!(text("keyboard-when"), CONDITION);
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "keyboard-record")));
                capture("narrow-record");
                w.setContentSize(NSSize::new(1152., 814.));
                capture("record");
                assert!(shortcut(w, "y", 16, true));
                capture("recorded");
                press(w, "keyboard-builder");
                assert_eq!(text("keyboard-when"), CONDITION);
                press(w, "keyboard-condition-done");
                press(w, "keyboard-customize");
                assert_eq!(text("keyboard-key"), "mod+shift+y");
                press(w, "keyboard-cancel");
            }
            29 => {
                let list = control(w, "keyboard-list")
                    .downcast::<NSTableView>()
                    .expect("list");
                assert!(w.makeFirstResponder(Some(&list)));
                enter(w);
                return Some(14);
            }
            30 => {
                OLD_MENU.with_borrow_mut(|saved| *saved = Some(menu()));
                let mut file = self.disk.0.lock().expect("file");
                file.rules.last_mut().expect("alternative").key = "mod+y".into();
                file.changed = true;
                drop(file);
                press(w, "keyboard-refresh");
            }
            31 => {
                let second = control(w, "keyboard-capture-2");
                if !second
                    .accessibilityLabel()
                    .expect("second")
                    .to_string()
                    .contains("Command + Y")
                {
                    return Some(step);
                }
                OLD_MENU.with_borrow_mut(|saved| {
                    select(
                        &saved.take().expect("old menu"),
                        &format!("Remove ⌘R ({CONDITION})"),
                    )
                });
                assert!(
                    find_control(w, "keyboard-capture-2").is_some(),
                    "stale action removed a newer alternative"
                );
                select(&menu(), &format!("Remove ⌘Y ({CONDITION})"));
            }
            32 => {
                let file = self.disk.0.lock().expect("file");
                if file.writes < 2 {
                    return Some(step);
                }
                assert_eq!(file.rules, default_keybindings());
                drop(file);
                select(&menu(), "Remove");
                return Some(33);
            }
            33 => {
                let file = self.disk.0.lock().expect("file");
                if file.writes < 3 {
                    return Some(step);
                }
                drop(file);
                let unset = keycap("keyboard-capture-1", "Set Toggle sidebar shortcut");
                assert!(unset.accessibilityPerformPress());
                press(w, "keyboard-customize");
                assert_eq!(text("keyboard-key"), "");
                press(w, "keyboard-cancel");
            }
            34 => select(&menu(), "Reset"),
            35 => {
                let file = self.disk.0.lock().expect("file");
                if file.writes < 4 {
                    return Some(step);
                }
                assert_eq!(file.rules, default_keybindings());
                drop(file);
                let _ = keycap(
                    "keyboard-capture-1",
                    "Change Toggle sidebar shortcut, Command + B",
                );
                capture("reset");
                select(&menu(), "Add another shortcut");
            }
            36 => {
                press(w, "keyboard-record");
                send_key(w, "/", 44, Mod::empty());
                assert_eq!(text("keyboard-key"), "/");
                assert!(field("keyboard-when").currentEditor().is_some());
                type_field(w, "keyboard-when", "composerDraft && !editableFocus");
                capture("plain-binding");
                press(w, "keyboard-save");
            }
            37 => {
                let file = self.disk.0.lock().expect("file");
                if file.writes < 5 {
                    return Some(step);
                }
                assert_eq!(file.rules.last().expect("shortcut").key, "/");
                drop(file);
                press(w, "settings-close");
            }
            38 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                chat.setSelectedRange(NSRange::new(DRAFT.len(), 0));
                send_key(w, "/", 44, Mod::empty());
                assert_eq!(chat.string().to_string(), format!("{DRAFT}/"));
                assert!(find_control(w, "filter").is_some());
                assert!(w.makeFirstResponder(None));
                send_key(w, "/", 44, Mod::empty());
                assert!(find_control(w, "filter").is_none());
                assert!(w.makeFirstResponder(None));
                send_key(w, "/", 44, Mod::empty());
                assert!(find_control(w, "filter").is_some());
                capture("plain-dispatch");
                press(w, "project-crumb");
            }
            39 => {
                type_field(w, "project-filter", "orchard");
                assert!(!shortcut(w, "k", 40, false));
                assert!(!shortcut(w, "b", 11, false));
                assert_eq!(text("project-filter"), "orchard");
                assert!(field("project-filter").currentEditor().is_some());
                capture("chooser-guard");
                escape();
            }
            40 => {
                assert_eq!(draft(w).string().to_string(), format!("{DRAFT}/"));
                return None;
            }
            2 => {
                press(w, "keyboard-add");
                press(w, "keyboard-record");
                assert!(shortcut(w, "r", 15, false));
                assert_eq!(text("keyboard-key"), "mod+r");
                press(w, "keyboard-builder");
            }
            3 => {
                assert!(field("keyboard-when").currentEditor().is_some());
                press(w, "keyboard-when-group-0");
            }
            4 => {
                press(w, "keyboard-when-operator-0");
                press(w, "keyboard-when-variable-1");
            }
            5 | 7 => {
                assert!(field("keyboard-variable-search").currentEditor().is_some());
                type_field(
                    w,
                    "keyboard-variable-search",
                    if step == 5 {
                        "composerFocus"
                    } else {
                        "turnRunning"
                    },
                );
                enter(w);
            }
            6 => {
                assert!(
                    w.firstResponder().as_deref() == Some(&*control(w, "keyboard-when-variable-1"))
                );
                press(w, "keyboard-when-variable-2");
            }
            8 => {
                assert_eq!(text("keyboard-when"), CONDITION);
                capture("conditions");
                escape();
            }
            9 => {
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "keyboard-builder")));
                assert_eq!(text("keyboard-when"), CONDITION);
                capture("draft");
                press(w, "keyboard-save");
            }
            10 => {
                let file = self.disk.0.lock().expect("file");
                if file.writes == 0 {
                    return Some(step);
                }
                let last = file.rules.last().expect("new shortcut").clone();
                drop(file);
                assert_eq!(last.command, "sidebar.toggle");
                assert_eq!(last.key, "mod+r");
                assert_eq!(last.when.as_deref(), Some(CONDITION));
                press(w, "settings-close");
            }
            11 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                assert!(find_control(w, "filter").is_some());
                assert!(shortcut(w, "r", 15, false));
                assert!(find_control(w, "filter").is_none());
                assert!(w.makeFirstResponder(None));
                assert!(!shortcut(w, "r", 15, false));
                assert!(shortcut(w, "b", 11, false));
            }
            12 => settings(),
            14 => press(w, "keyboard-alternates"),
            15 => {
                let list = control(w, "keyboard-alternate-list")
                    .downcast::<NSTableView>()
                    .expect("alternates");
                assert!(w.firstResponder().as_deref() == Some(&*list));
                assert_eq!(list.numberOfRows(), 2);
                send_key(w, "\u{f701}", 125, Mod::Function);
                assert_eq!(list.selectedRow(), 1);
                capture("alternates");
                enter(w);
            }
            16 => {
                assert_eq!(text("keyboard-key"), "mod+r");
                assert_eq!(text("keyboard-when"), CONDITION);
                type_field(w, "keyboard-key", "mod+t");
                let mut file = self.disk.0.lock().expect("file");
                file.rules = default_keybindings();
                file.changed = true;
                drop(file);
            }
            17 => {
                assert_eq!(text("keyboard-key"), "mod+t");
                assert_eq!(text("keyboard-when"), CONDITION);
                capture("outside-edit");
                press(w, "keyboard-cancel");
            }
            18 => press(w, "keyboard-refresh"),
            19 => {
                let file = self.disk.0.lock().expect("file");
                if file.loads == 0 {
                    return Some(step);
                }
                assert_eq!(file.writes, 1);
                drop(file);
                press(w, "settings-close");
            }
            20 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(Some(&chat)));
                assert!(!shortcut(w, "r", 15, false));
                assert!(find_control(w, "filter").is_some());
                assert_eq!(chat.string().to_string(), DRAFT);
                // SAFETY: The focused fixture editor contains the single ASCII letter at the marked range.
                unsafe {
                    chat.setMarkedText_selectedRange_replacementRange(
                        &NSString::from_str("R"),
                        NSRange::new(1, 0),
                        NSRange::new(0, 1),
                    );
                    assert!(NSTextInputClient::hasMarkedText(&*chat));
                    assert!(!shortcut(w, "i", 34, true));
                    assert!(NSTextInputClient::hasMarkedText(&*chat));
                    NSTextInputClient::unmarkText(&*chat);
                }
                assert!(shortcut(w, "i", 34, true));
            }
            21 => {
                capture("inbox-shortcut");
                assert!(shortcut(w, "k", 40, true));
            }
            22 => {
                let query = field("knowledge-search");
                assert!(w.makeFirstResponder(Some(&query)));
                send_key(w, "/", 44, Mod::empty());
                send_key(w, "c", 8, Mod::empty());
                assert_eq!(text("knowledge-search"), "/c");
                capture("knowledge-shortcut");
                assert!(shortcut(w, "[", 33, false));
            }
            23 => assert!(shortcut(w, "]", 30, false)),
            24 | 25 => assert!(shortcut(w, "[", 33, false)),
            26 => {
                let chat = draft(w);
                assert!(w.makeFirstResponder(None));
                send_key(w, "/", 44, Mod::empty());
                assert!(w.firstResponder().as_deref() == Some(&*chat));
                assert_eq!(chat.string().to_string(), DRAFT);
                capture("history-return");
                settings();
                type_field(w, "keyboard-search", "Toggle sidebar");
                let mut file = self.disk.0.lock().expect("file");
                file.rules.push(Keybinding {
                    command: "sidebar.toggle".into(),
                    key: "mod+r".into(),
                    when: Some(CONDITION.into()),
                });
                file.changed = true;
                drop(file);
                press(w, "keyboard-refresh");
                return Some(30);
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
    fn drive(self, step: usize) {
        let result = std::panic::catch_unwind(|| {
            assert!(
                Instant::now() < self.deadline,
                "Shortcuts stalled at {step}"
            );
            self.advance(step)
        });
        if let Ok(Some(next)) = result {
            DispatchQueue::main()
                .after(
                    DispatchTime::try_from(Duration::from_millis(155)).expect("dispatch delay"),
                    move || self.drive(next),
                )
                .expect("schedule Shortcuts step");
            return;
        }
        drop(self.root);
        if result.is_ok() {
            println!("AppKit Shortcuts passed");
        }
        std::process::exit(i32::from(result.is_err()));
    }
}
pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(&dir)?;
    let disk = Bridge::default();
    let root = bruhs_os::temp::tempdir()?;
    let workspace = root.path().join("synthetic.json");
    std::fs::write(&workspace, br#"{"threads":[],"inbox_conversations":[]}"#)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_history(workspace)
        .with_keymap_file(disk.clone());
    let model = desktop_with_files(
        None,
        Some(&dir),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        Scene {
            root,
            disk,
            dir,
            deadline: Instant::now() + Duration::from_secs(23),
        }
        .drive(0)
    });
    peel::run("Peel checks", 1152, 814, model)
}
