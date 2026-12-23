use super::{
    creation::{assert_visible, capture, type_field},
    mac::{control, draft, enter, find_control, schedule_driver, send_key, shortcut, test_window},
};
use bruhs_models::{FinanceAccount, Habit, LifeContext, SchedulingLink, SchedulingPreferences};
use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
use dispatch2::{DispatchQueue, DispatchTime};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSEventModifierFlags as Mod, NSTextField, NSTextView,
};
use objc2_foundation::NSSize;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) fn accessible_values(root: &objc2_app_kit::NSView) -> Vec<String> {
    use objc2::{rc::Retained, runtime::AnyObject};
    use objc2_app_kit::{NSAccessibilityElement, NSCell, NSView};
    use objc2_foundation::NSString;
    use std::collections::HashSet;
    fn visit(
        item: &(impl NSAccessibility + objc2::Message),
        seen: &mut HashSet<*const AnyObject>,
        text: &mut Vec<String>,
    ) {
        if item.isAccessibilityHidden() {
            return;
        }
        if let Some(name) = item.accessibilityLabel() {
            text.push(name.to_string());
        }
        if let Some(value) = item.accessibilityValue() {
            let raw: &AnyObject = &value;
            if let Some(value) = raw.downcast_ref::<NSString>() {
                text.push(value.to_string());
            }
        }
        if let Some(children) = item.accessibilityChildren() {
            for child in children.to_vec() {
                if !seen.insert(Retained::as_ptr(&child)) {
                    continue;
                }
                if let Some(view) = child.downcast_ref::<NSView>() {
                    visit(view, seen, text);
                } else if let Some(cell) = child.downcast_ref::<NSCell>() {
                    visit(cell, seen, text);
                } else if let Some(group) = child.downcast_ref::<NSAccessibilityElement>() {
                    visit(group, seen, text);
                }
            }
        }
    }
    let mut text = Vec::new();
    visit(root, &mut HashSet::new(), &mut text);
    text
}

fn accessible_text(root: &objc2_app_kit::NSView) -> String {
    accessible_values(root).concat()
}

fn advance(dir: &Path, step: u8) -> Option<u8> {
    let window = test_window();
    let w = &*window;
    let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
    let esc = || send_key(w, "\u{1b}", 53, Mod::empty());
    let query = |value| {
        type_field(
            w,
            "search-query",
            bruhs_models::search_copy::PLACEHOLDER,
            value,
        )
    };
    let inspect = |title: &str, phrase: &str, screenshot: &str| {
        let body = control(w, "search-detail")
            .downcast::<NSTextView>()
            .expect("selected document");
        assert_eq!(
            body.accessibilityLabel().expect("record name").to_string(),
            title
        );
        assert!(body.string().to_string().contains(phrase));
        assert!(body.isSelectable() && !body.isEditable());
        let tree = accessible_text(&w.contentView().expect("inspectable content"));
        assert!(
            tree.contains(phrase),
            "record value absent from the accessibility tree: {tree}"
        );
        if screenshot == "habit" {
            assert!(
                !tree.contains("90.01") && !tree.contains("Harvest fund"),
                "the previous account remained accessible"
            );
        }
        let action = control(w, "record-overview")
            .downcast::<NSButton>()
            .expect("overview");
        assert_visible(&action, "Back to overview");
        assert_eq!(
            action
                .accessibilityLabel()
                .expect("action name")
                .to_string(),
            "Back to overview"
        );
        capture(w, dir, screenshot);
    };
    match step {
        0 => {
            let draft = draft(w);
            assert!(w.makeFirstResponder(Some(&draft)));
            super::creation::replace(&draft, "The nursery review");
            assert!(shortcut(w, "f", 3, true));
            query("Orchard inspections");
        }
        1 | 2 => {
            if find_control(w, "search-results").is_none() {
                return Some(step);
            }
            enter(w);
            assert!(focused("search-return"));
            if step == 1 {
                let button = control(w, "record-overview");
                assert!(button.downcast::<NSButton>().is_ok_and(|b| b.isBordered()));
                inspect(
                    "Scheduling link: Orchard inspections",
                    "27 minutes",
                    "calendar",
                );
                esc();
                assert!(control(w, "search-query")
                    .downcast::<NSTextField>()
                    .expect("query")
                    .currentEditor()
                    .is_some());
                let filters = ["search-filter-all", "search-filter-chat"];
                super::limits::semantics::check_selected(w, &filters, filters[0]);
                capture(w, dir, "search");
                w.setContentSize(NSSize::new(480., 540.));
                query("Harvest fund");
            }
        }
        3 | 5 => {
            if find_control(w, "life-status").is_some() {
                return Some(step);
            }
            if step == 3 {
                inspect("Account: Harvest fund", "$90.01 USD", "account");
                assert!(focused("search-return"));
                send_key(w, "\t", 48, Mod::empty());
                assert!(focused("record-overview"));
                enter(w);
                assert!(focused("life-refresh"));
                w.setContentSize(NSSize::new(1280., 810.));
                capture(w, dir, "finance");
                let rows = control(w, "life-records")
                    .downcast::<objc2_app_kit::NSTableView>()
                    .expect("accounts");
                assert_eq!(rows.numberOfRows(), 1);
                let account = super::creation::row_name(&rows, 0);
                assert!(
                    account.contains("Harvest fund") && account.contains("90.01"),
                    "{account}"
                );
                let tree = accessible_text(&w.contentView().expect("account content"));
                assert!(
                    tree.contains("90.01"),
                    "account balance was never exposed in Finance: {tree}"
                );
                assert!(shortcut(w, "k", 40, false));
                type_field(
                    w,
                    "command-query",
                    "Search commands and threads",
                    "Morning stretches",
                );
            } else {
                inspect("Habit: Morning stretches", "3 days per week", "habit");
                assert!(focused("record-overview"));
                esc();
                assert!(focused("life-refresh"));
                capture(w, dir, "health");
                super::mac::press(w, "life-chat");
                assert_eq!(draft(w).string().to_string(), "The nursery review");
                return None;
            }
        }
        4 => {
            if find_control(w, "command-results").is_none() {
                return Some(step);
            }
            enter(w);
        }
        _ => unreachable!(),
    }
    Some(step + 1)
}

fn drive(
    root: bruhs_os::temp::TempDir,
    dir: PathBuf,
    before: serde_json::Value,
    step: u8,
    deadline: Instant,
) {
    let result = std::panic::catch_unwind(|| {
        assert!(Instant::now() < deadline, "Search stalled at {step}");
        let next = advance(&dir, step);
        if next.is_none() {
            let after: serde_json::Value = serde_json::from_slice(
                &fs::read(root.path().join("desktop.json")).expect("fixture"),
            )
            .expect("workspace");
            for key in ["life_context", "scheduling_preferences"] {
                assert_eq!(after[key], before[key]);
            }
        }
        next
    });
    if let Ok(Some(next)) = result {
        DispatchQueue::main()
            .after(
                DispatchTime::try_from(Duration::from_millis(90)).expect("delay"),
                move || drive(root, dir, before, next, deadline),
            )
            .expect("schedule");
        return;
    }
    drop(root);
    if result.is_ok() {
        println!("AppKit selected search records passed");
    }
    std::process::exit(i32::from(result.is_err()));
}

pub(super) fn run(dir: PathBuf) -> std::io::Result<()> {
    let root = bruhs_os::temp::tempdir()?;
    fs::create_dir_all(&dir)?;
    let path = root.path().join("desktop.json");
    let mut prefs = SchedulingPreferences::default();
    let mut link = SchedulingLink::new("Orchard inspections", 45);
    link.id = "nursery".into();
    link.enabled = false;
    link.buffer_before_minutes = 12;
    link.buffer_after_minutes = 27;
    prefs.links.push(link);
    let mut life = LifeContext::default();
    let mut account = FinanceAccount::manual("Harvest fund", 9001, 1_800_000_000_000);
    account.id = "harvest".into();
    account.institution = Some("Orchard Credit".into());
    life.finance.accounts.push(account);
    let mut habit = Habit::weekly("Morning stretches", 3);
    habit.id = "stretch".into();
    life.health.habits.push(habit);
    let data = serde_json::json!({"threads":[],"scheduling_preferences":prefs,"life_context":life});
    fs::write(&path, serde_json::to_vec(&data)?)?;
    let services = DesktopServices::from(FileStore::new(|_, _| unreachable!(), |_| false))
        .with_desktop_workspace(path.clone())
        .with_live_store(path);
    let model = desktop_with_files(
        Some(root.path()),
        Some(root.path()),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        services,
        |_| unreachable!(),
    )?;
    schedule_driver(true, move || {
        drive(root, dir, data, 0, Instant::now() + Duration::from_secs(12))
    });
    peel::run("Peel checks", 1280, 810, model)
}
