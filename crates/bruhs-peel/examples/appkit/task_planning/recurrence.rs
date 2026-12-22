use super::*;

fn recurring(window: &NSWindow, expected: &str) {
    let repeat = control(window, "task-repeat");
    let label = repeat
        .accessibilityLabel()
        .expect("repeat label")
        .to_string();
    assert_eq!(label, format!("Cycle task recurrence, {expected}"));
    assert!(window.firstResponder().as_deref() == Some(&*repeat));
    println!("{label}");
}

fn board_menu(w: &NSWindow, dir: &std::path::Path) {
    let trigger = control(w, "task-mode-menu");
    assert_eq!(
        trigger
            .accessibilityLabel()
            .expect("task view title")
            .to_string(),
        "Task view, List"
    );
    assert!(w.makeFirstResponder(Some(&trigger)));
    send_key(w, "\r", 36, Mod::Shift);
    assert!(find_control(w, "task-mode-options").is_none());
    let key = objc2_foundation::NSString::from_str("\r");
    let repeated=objc2_app_kit::NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
        objc2_app_kit::NSEventType::KeyDown, objc2_foundation::NSPoint::new(0.,0.), Mod::empty(),0.,w.windowNumber(),None,&key,&key,true,36
    ).expect("repeated Return event");
    w.sendEvent(&repeated);
    assert!(find_control(w, "task-mode-options").is_none());
    send_key(w, " ", 49, Mod::empty());
    let focused = |key| w.firstResponder().as_deref() == Some(&*control(w, key));
    assert!(focused("task-mode-options"));
    send_key(w, "\u{1b}", 53, Mod::empty());
    assert!(focused("task-mode-menu"));
    enter(w);
    assert!(
        find_control(w, "task-mode-options").is_some(),
        "Return on the focused task view trigger must reopen its menu"
    );
    println!("Return on the task view trigger opened the menu");
    assert!(focused("task-mode-options"));
    let list = control(w, "task-mode-options")
        .downcast::<NSTableView>()
        .expect("mode picker");
    assert_eq!(
        NSAccessibility::accessibilityLabel(&*list)
            .expect("task view name")
            .to_string(),
        "Task view"
    );
    assert_eq!(list.numberOfRows(), 2);
    assert_eq!(list.selectedRow(), -1);
    let last = list.rectOfRow(1);
    let height = last.origin.y + last.size.height;
    println!(
        "Task menu rows need {height} pt, have {} pt",
        list.visibleRect().size.height
    );
    assert!(height <= list.visibleRect().size.height);
    capture(w, dir, "menu-narrow");
    for (row, title) in [(0, "List"), (1, "Board")] {
        send_key(w, "\u{f701}", 125, Mod::Function);
        assert_eq!(list.selectedRow(), row);
        assert!(row_name(&list, row).contains(title));
    }
}

impl Scene {
    pub(super) fn advance_recurrence(&self, w: &NSWindow, step: usize) -> Option<usize> {
        let snap = |name| capture(w, &self.dir, name);
        match step {
            9 => {
                w.setContentSize(NSSize::new(420., 800.));
                let due = control(w, "task-detail-due");
                assert!(w.makeFirstResponder(Some(&due)));
                super::super::creation::type_field(w, "task-detail-due", "Due date", "2026-12-18");
                press(w, "task-planning");
            }
            10 => {
                assert!(w.firstResponder().as_deref() == Some(&*control(w, "task-estimate")));
                send_key(w, "\t", 48, Mod::empty());
                recurring(w, "Does not repeat");
                for title in ["Daily", "Weekdays"] {
                    send_key(w, " ", 49, Mod::empty());
                    recurring(w, title);
                }
                snap("repeat-narrow");
                press(w, "task-planning-close");
                w.setContentSize(NSSize::new(1280., 1100.));
            }
            11 => {
                let estimate = control(w, "task-estimate");
                assert!(w.makeFirstResponder(Some(&estimate)));
                send_key(w, "\t", 48, Mod::empty());
                recurring(w, "Weekdays");
                enter(w);
                recurring(w, "Weekdays");
                for title in ["Weekly", "Monthly", "Does not repeat", "Daily", "Weekdays"] {
                    send_key(w, " ", 49, Mod::empty());
                    recurring(w, title);
                }
                snap("repeat");
                press(w, "task-done");
            }
            12 => {
                snap("completed");
                w.setContentSize(NSSize::new(420., 800.));
                snap("completed-narrow");
                press(w, "task-detail-close");
            }
            13 => {
                #[cfg(feature = "test-support")]
                dates::dates(w, false);
                snap("list-narrow");
                w.setContentSize(NSSize::new(1280., 1100.));
                #[cfg(feature = "test-support")]
                dates::dates(w, false);
                snap("list");
                w.setContentSize(NSSize::new(420., 800.));
                board_menu(w, &self.dir);
                snap("menu-selection");
                enter(w);
                let trigger = control(w, "task-mode-menu");
                assert!(w.firstResponder().as_deref() == Some(&*trigger));
                assert_eq!(
                    trigger
                        .accessibilityLabel()
                        .expect("task view title")
                        .to_string(),
                    "Task view, Board"
                );
                let todo = control(w, "board-todo")
                    .downcast::<NSTableView>()
                    .expect("Todo column");
                assert!(row_name(&todo, 0).contains("Review offline draft"));
                let title = todo
                    .viewAtColumn_row_makeIfNecessary(0, 0, true)
                    .expect("Todo card")
                    .subviews()
                    .to_vec()
                    .into_iter()
                    .filter_map(|v| v.downcast::<NSTextField>().ok())
                    .find(|label| label.stringValue().to_string() == "Review offline draft")
                    .expect("task title");
                assert!(todo.rowHeight() >= 94.);
                assert!(title.frame().size.height >= 32.);
                assert_eq!(
                    title.lineBreakMode(),
                    objc2_app_kit::NSLineBreakMode::ByWordWrapping
                );
                assert_eq!(title.maximumNumberOfLines(), 2);
                println!(
                    "Todo card grants {} pt for two title lines",
                    title.frame().size.height
                );
                #[cfg(feature = "test-support")]
                dates::dates(w, true);
                snap("board-narrow");
                columns::check(w, &self.dir);
                #[cfg(feature = "test-support")]
                dates::dates(w, true);
                snap("board");
            }
            14 => {
                let saved: Value = serde_json::from_slice(
                    &fs::read(self.root.path().join("workspace")).expect("read updated workspace"),
                )
                .expect("decode updated workspace");
                if saved["task_view_mode"] != "board"
                    || saved["work_items"][0]["planning"]["estimate_minutes"] != 15
                {
                    return Some(step);
                }
                let items = saved["work_items"].as_array().expect("saved tasks");
                assert_eq!(items.len(), 4);
                assert_eq!(items[0]["status"], "done");
                assert_eq!(items[0]["planning"]["recurrence"], "weekdays");
                assert_eq!(items[0]["planning"]["dependency_ids"], json!(["style"]));
                assert_eq!(items[0]["due_date"], "2026-12-18");
                assert_eq!(items[0]["planning"]["future"], "kept");
                assert_eq!(
                    items[0]["planning"]["time_block_event_ids"],
                    json!(["a", "b"])
                );
                let next = &items[3];
                assert_ne!(items[0]["id"], next["id"]);
                assert_eq!(next["status"], "todo");
                assert_eq!(next["due_date"], "2026-12-21");
                assert_eq!(next["planning"]["recurrence"], "weekdays");
                assert!(next["planning"]["estimate_minutes"].is_null());
                println!("Saved a 15 minute estimate only on the original completed task");
                assert_eq!(next["planning"]["dependency_ids"], json!(["style"]));
                assert_eq!(next["planning"]["time_block_event_ids"], json!([]));
                println!("Recurring task advanced once and saved Board mode");
                return None;
            }
            _ => unreachable!(),
        }
        Some(step + 1)
    }
}
