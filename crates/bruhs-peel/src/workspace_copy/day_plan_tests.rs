use super::*;
use peel::{Input, Session, Shortcut};
use serde_json::{json, Value};

fn fixture(root: &Path) -> Session<Sidebar> {
    bruhs_ui::clock_format::set_for_test(true);
    let day = bruhs_ui::calendar::Date::new(2026, 11, 13).unwrap();
    let at = |hour| {
        bruhs_ui::calendar::instant_from_wall_clock(
            bruhs_ui::calendar::at_hour(day, hour),
            bruhs_ui::calendar::local_offset_minutes_east,
        )
    };
    let original = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "work_items":[
            {"id":"review","title":"Review","priority":"high","status":"todo","updated_at":1,
             "planning":{"estimate_minutes":30,"future":"untouched"}},
            {"id":"brief","title":"Brief","priority":"low","status":"todo","updated_at":2},
            {"id":"blocked","title":"Blocked","priority":"urgent","status":"todo","updated_at":3,
                "planning":{"dependency_ids":["review"]}}
        ],
        "google_events":[{"id":"invitation","title":"Meeting","start_at_ms":at(9),
            "end_at_ms":at(10),"all_day":false,"created_at":0,"updated_at":0,"source":"google"}],
        "calendar_events":[{"id":"other","title":"Local","start_at":format!("{day}T10:00:00"),
            "end_at":format!("{day}T10:15:00"),"all_day":false,"future":123}]
    });
    let source = root.join("original");
    fs::write(&source, original.to_string()).unwrap();
    let mut model = create_copy(&source, &root.join("copy")).unwrap();
    model.dock.agenda.test_now = Some(EpochMs::new(at(8)).unwrap());
    let mut ui = Session::new(model, 1280., 900.);
    assert!(ui.shortcut(Shortcut::character('y', true, false), Some("draft")));
    let row = |key| ui.node(key).unwrap().control.name().to_owned();
    assert_eq!(row("day-block-0"), "10:15 to 10:45");
    assert_eq!(row("day-title-0"), "Review");
    assert_eq!(row("day-block-1"), "10:45 to 11:30");
    assert_eq!(row("day-title-1"), "Brief");
    assert!(ui.node("day-block-2").is_none());
    assert!(ui.take_requests().is_empty());
    ui
}

#[test]
fn agenda_ask_agent_opens_an_unsent_planning_draft_from_the_rail_and_drawer() {
    for compact in [false, true] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let mut ui = fixture(dir.path());
        if compact {
            ui.resize(390., 740.);
            assert!(ui.input("calendar-rail", Input::Activate));
            assert!(ui.dialog_bounds().is_some());
        }
        if ui.node("calendar-planning").is_some() {
            assert!(ui.input("calendar-planning", Input::Activate));
        }
        assert!(ui.input("ask-agent-about-schedule", Input::Activate));
        assert!(ui.dialog_bounds().is_none());
        assert_eq!(ui.take_focus(), Some("draft"));
        let peel::Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
            panic!("expected planning draft")
        };
        assert!(value.contains("untrusted reference content"));
        assert!(value.contains("Working hours"));
        assert!(value.contains("Review | estimate Some(30)"));
        assert!(value.contains("Local |"));
        assert!(value.contains("Meeting |"));
        assert!(value.ends_with("My request: "));
        assert!(ui.take_requests().is_empty());
        assert_eq!(
            fs::read(dir.path().join("copy")).unwrap(),
            fs::read(dir.path().join("original")).unwrap()
        );
    }
}

#[test]
fn agenda_day_plan_review_obeys_the_clock_preference() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = fixture(dir.path());
    bruhs_ui::clock_format::set_for_test(false);
    ui.redraw();
    assert!(ui
        .node("day-block-0")
        .unwrap()
        .control
        .name()
        .contains("10:15 AM"));
}

fn saved(root: &Path) -> Value {
    serde_json::from_slice(&fs::read(root.join("copy")).unwrap()).unwrap()
}

#[test]
fn agenda_day_plan_review_keeps_the_rail_at_the_top_of_the_page() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let ui = fixture(dir.path());
    let top = ui.node("calendar-unscheduled").unwrap().bounds.y;
    let heading = ui.node("day-plan-review").unwrap().bounds.y;
    assert!(top <= heading + 4., "rail y={top}, heading y={heading}");
}

#[test]
fn agenda_day_plan_review_disables_a_second_toolbar_click() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = fixture(dir.path());
    assert!(!ui.input("calendar-plan", Input::Activate));
}

#[test]
fn agenda_rail_drop_saves_the_exact_time_and_link_in_the_copy() {
    use peel::ViewportPointer::*;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path();
    let mut ui = fixture(root);
    let original = fs::read(root.join("original")).unwrap();
    assert!(ui.input("day-plan-cancel", Input::Activate));
    let source = ui.node("calendar-task-0").unwrap().bounds;
    let dest = ui.node("slot-0-11").unwrap().bounds;
    let (x, y) = (dest.x + 10., dest.y + 24.);
    assert!(ui.viewport_pointer(Press(source.x + 8., source.y + 8.)));
    assert!(ui.viewport_pointer(Move(x, y)));
    assert!(ui.viewport_pointer(Release(x, y)));
    tests::finish(&mut ui);
    let state = saved(root);
    let events = state["calendar_events"].as_array().unwrap();
    assert_eq!(events.len(), 2);
    let block = &events[0];
    assert_eq!(block["title"], "Focus: Review");
    assert_eq!(block["start_at"], "2026-11-13T11:30:00");
    assert_eq!(block["end_at"], "2026-11-13T12:00:00");
    let planning = &state["work_items"][0]["planning"];
    assert_eq!(planning["time_block_event_ids"], json!([block["id"]]));
    assert_eq!(planning["future"], "untouched");
    assert_eq!(events[1]["future"], 123);
    for resize in [false, true] {
        let b = ui
            .nodes()
            .iter()
            .find(|n| n.key.starts_with("block-") && n.control.name() == "Focus: Review")
            .unwrap()
            .bounds;
        let x = b.x + 8.;
        let press = if resize {
            b.y + b.height - 2.
        } else {
            b.y + 4.
        };
        let end = if resize { b.y + 40. } else { press - 20. };
        assert!(ui.viewport_pointer(Press(x, press)));
        assert!(ui.viewport_pointer(Move(x, end)));
        assert!(ui.viewport_pointer(Release(x, end)));
        tests::finish(&mut ui);
        let written = saved(root);
        let event = &written["calendar_events"][0];
        assert_eq!(event["id"], block["id"]);
        assert_eq!(event["start_at"], "2026-11-13T11:00:00");
        assert_eq!(
            event["end_at"],
            if resize {
                "2026-11-13T12:00:00"
            } else {
                "2026-11-13T11:30:00"
            }
        );
        assert_eq!(written["work_items"], state["work_items"]);
        assert_eq!(written["calendar_events"][1], events[1]);
        assert_eq!(written["google_events"], state["google_events"]);
    }
    assert_eq!(fs::read(root.join("original")).unwrap(), original);
}

#[test]
fn agenda_day_plan_failed_apply_retries_once_then_keep_releases_undo() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path();
    let mut ui = fixture(root);
    let copy = root.join("copy");
    let original = fs::read(&copy).unwrap();
    assert!(ui.input("day-plan-apply", Input::Activate));
    assert!(!ui.input("day-plan-undo", Input::Activate));
    assert!(!ui.input("day-plan-apply", Input::Activate));
    assert_eq!(
        ui.node("day-plan-status").unwrap().control.name(),
        "Saving day plan…"
    );
    fs::write(&copy, "external edit").unwrap();
    tests::finish(&mut ui);
    assert_eq!(
        ui.node("day-plan-status").unwrap().control.name(),
        "Day plan was not saved."
    );
    assert!(!ui.input("day-plan-keep", Input::Activate));
    assert_eq!(fs::read_to_string(&copy).unwrap(), "external edit");
    fs::write(&copy, &original).unwrap();
    assert!(ui.input("retry-copy", Input::Activate));
    tests::finish(&mut ui);
    let applied = saved(root);
    assert_eq!(applied["calendar_events"].as_array().unwrap().len(), 3);
    assert_eq!(
        applied["day_plan_undo"]["ownership"]["links"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(applied["work_items"][0]["planning"]["future"], "untouched");
    assert_eq!(
        applied["work_items"][2]["planning"]["dependency_ids"][0],
        "review"
    );
    assert!(ui.input("day-plan-keep", Input::Activate));
    drop(ui);
    let kept = saved(root);
    assert_eq!(kept["calendar_events"], applied["calendar_events"]);
    assert_eq!(kept["work_items"], applied["work_items"]);
    assert!(kept["day_plan_undo"].is_null());
    assert_eq!(fs::read(root.join("original")).unwrap(), original);
}

#[test]
fn agenda_day_plan_checks_review_against_new_busy_time() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = fixture(dir.path());
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Conflict".into())));
    assert!(ui.input("event-start", Input::Edit("2026-11-13T10:30".into())));
    assert!(ui.input("event-end", Input::Edit("2026-11-13T10:45".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(!ui.input("day-plan-apply", Input::Activate));
    tests::finish(&mut ui);
    assert!(ui.input("day-plan-apply", Input::Activate));
    assert!(ui
        .node("day-plan-error")
        .unwrap()
        .control
        .name()
        .contains("calendar changed"));
    assert!(ui.node("day-plan-review").is_none());
    assert!(ui.input("day-plan-dismiss", Input::Activate));
    assert!(ui.take_requests().is_empty());
    let data = saved(dir.path());
    assert_eq!(data["calendar_events"].as_array().unwrap().len(), 2);
    assert!(data["day_plan_undo"].is_null());
}

#[test]
fn agenda_day_plan_undo_guards_edits_and_adopted_links_but_merges_unrelated_changes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path();
    let mut ui = fixture(root);
    assert!(ui.input("day-plan-apply", Input::Activate));
    drop(ui);
    for change in ["edit", "adopt", "unrelated"] {
        let mut input = saved(root);
        let link = input["work_items"][0]["planning"]["time_block_event_ids"][0].clone();
        match change {
            "edit" => {
                input["calendar_events"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|e| e["id"] == link)
                    .unwrap()["title"] = json!("Updated!")
            }
            "adopt" => input["work_items"][2]["planning"]["time_block_event_ids"] = json!([link]),
            _ => input["work_items"][0]["title"] = json!("New title"),
        }
        let path = root.join(format!("in-{change}"));
        let output = root.join(change);
        fs::write(&path, input.to_string()).unwrap();
        let mut ui = Session::new(create_copy(&path, &output).unwrap(), 1280., 900.);
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(2)));
        assert!(ui.input("day-plan-undo", Input::Activate));
        if change != "unrelated" {
            assert!(ui.node("day-plan-error").is_some());
            assert!(ui.node("day-plan-undo").is_some());
            assert!(ui.take_requests().is_empty());
            assert_eq!(fs::read(&output).unwrap(), fs::read(&path).unwrap());
        } else {
            assert!(ui.node("day-plan-error").is_none());
            tests::finish(&mut ui);
            let undone: Value = serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();
            assert_eq!(undone["work_items"][0]["title"], "New title");
            assert_eq!(
                undone["work_items"][0]["planning"]["time_block_event_ids"],
                json!([])
            );
            assert_eq!(undone["calendar_events"].as_array().unwrap().len(), 1);
            assert_eq!(undone["calendar_events"][0]["future"], 123);
            assert!(undone["day_plan_undo"].is_null());
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_card_edit_keeps_local_identity_and_saves_only_after_review() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = fixture(dir.path());
    assert!(ui.input("day-plan-cancel", Input::Activate));
    let local = ui
        .nodes()
        .iter()
        .find(|n| n.key.starts_with("block-") && n.control.name() == "Local")
        .unwrap()
        .key;
    assert!(ui.input(local, Input::Activate));
    assert!(
        ui.node("calendar-card-edit").is_some(),
        "Selecting a local time block skipped its event preview"
    );
    assert!(ui.node("agenda-title").is_none());
    assert_eq!(ui.take_focus(), Some("calendar-card-edit"));
    assert_eq!(peel::App::dialog_backdrop(ui.model()).unwrap().1, 0);
    assert_eq!(
        ui.node("calendar-card-source").unwrap().control.name(),
        "On this device"
    );
    assert!(ui.node("calendar-card-open-task").is_none());
    assert!(ui.input("calendar-card-delete", Input::Activate));
    assert_ne!(peel::App::dialog_backdrop(ui.model()).unwrap().1, 0);
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.input("calendar-card-edit", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("New local".into())));
    assert_eq!(saved(dir.path())["calendar_events"][0]["title"], "Local");
    assert!(ui.input("agenda-save", Input::Activate));
    tests::finish(&mut ui);
    let data = saved(dir.path());
    assert_eq!(data["calendar_events"][0]["title"], "New local");
    assert_eq!(data["calendar_events"][0]["id"], "other");
    assert_eq!(data["calendar_events"][0]["future"], 123);
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_card_provider_preview_flows_to_read_only_details_and_back() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = fixture(dir.path());
    assert!(ui.input("day-plan-cancel", Input::Activate));
    let google = ui
        .nodes()
        .iter()
        .find(|n| n.key.starts_with("block-") && n.control.name() == "Meeting")
        .unwrap()
        .key;
    assert!(ui.input(google, Input::Activate));
    assert!(
        ui.node("calendar-card-details").is_some(),
        "Google time block skipped the read-only preview"
    );
    assert_eq!(
        ui.node("calendar-card-source").unwrap().control.name(),
        "Google Calendar, read only"
    );
    assert!(ui.node("calendar-card-delete").is_none());
    assert!(ui.node("calendar-card-edit").is_none());
    assert!(ui.input("calendar-card-details", Input::Activate));
    assert!(ui.node("agenda-details").is_some());
    assert!(ui.node("agenda-save").is_none());
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some(google));
    assert!(ui.take_requests().is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_card_opens_the_linked_focus_task_without_mutating_the_plan() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = fixture(dir.path());
    assert!(ui.input("day-plan-apply", Input::Activate));
    tests::finish(&mut ui);
    let planned = saved(dir.path());
    let review = ui
        .nodes()
        .iter()
        .find(|n| n.key.starts_with("block-") && n.control.name() == "Focus: Review")
        .unwrap()
        .key;
    assert!(ui.input(review, Input::Activate));
    assert!(
        ui.node("calendar-card-open-task").is_some(),
        "A planned block had no route to its source task"
    );
    assert_eq!(
        ui.node("calendar-card-source").unwrap().control.name(),
        "Focus block"
    );
    assert!(ui.input("calendar-card-open-task", Input::Activate));
    assert!(ui.node("task-body").is_some());
    assert!(
        matches!(&ui.node("task-detail-title").expect("linked task").control, peel::Control::Field{value,..} if value == "Review")
    );
    assert_eq!(saved(dir.path()), planned);
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_time_grid_includes_provider_origin_and_time_in_the_button_label() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = fixture(dir.path());
    assert!(ui.input("day-plan-cancel", Input::Activate));
    let block = ui
        .nodes()
        .iter()
        .find(|n| n.key.starts_with("block-") && n.control.name() == "Meeting")
        .unwrap();
    let name = block.control.accessibility_label().unwrap();
    assert!(
        name.contains("Open Google event Meeting, read only"),
        "The time grid omitted the provider permission from its accessible name"
    );
    assert!(name.contains("09:00") && name.contains("10:00"));
}
#[cfg(target_os = "macos")]
#[test]
fn agenda_time_grid_exposes_every_record_without_a_redundant_timed_strip() {
    use bruhs_ui::calendar as cal;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path();
    let day = cal::now().date();
    let at = |hour| {
        cal::instant_from_wall_clock(cal::at_hour(day, hour), cal::local_offset_minutes_east)
    };
    let snapshot = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "calendar_events":[
            {"id":"early","title":"Early route","start_at":format!("{day}T01:00:00"),"end_at":format!("{day}T01:45:00"),"all_day":false},
            {"id":"local","title":"Midday visit","start_at":format!("{day}T11:00:00"),"end_at":format!("{day}T12:00:00"),"all_day":false}
        ],
        "google_events":[{"id":"guest","title":"Invitation","start_at_ms":at(21),"end_at_ms":at(22),"all_day":false,"created_at":0,"updated_at":0,"source":"google"}]
    });
    let original = root.join("original");
    fs::write(&original, snapshot.to_string()).unwrap();
    let mut model = create_copy(&original, &root.join("copy")).unwrap();
    model.dock.agenda.test_now = EpochMs::new(at(10)).ok();
    let mut ui = Session::new(model, 1280., 700.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-day", Input::Activate));
    assert!(
        ui.node("agenda-list").is_none(),
        "Timed events were duplicated in the strip beneath the time grid"
    );
    assert_eq!(
        ui.node("calendar-grid-events")
            .unwrap()
            .control
            .accessibility_label(),
        Some("Events and tasks")
    );
    assert!(ui.input("calendar-grid-events", Input::Activate));
    assert_eq!(ui.take_focus(), Some("agenda-list"));
    let peel::Control::List { rows, .. } = &ui.node("agenda-list").unwrap().control else {
        panic!("agenda list")
    };
    assert_eq!(
        rows.items()
            .iter()
            .map(|r| r.label.as_ref())
            .collect::<Vec<_>>(),
        ["Early route", "Midday visit", "Invitation"]
    );
    let invitation = rows.items()[2].id;
    assert!(ui.input("agenda-list", Input::Open(invitation)));
    assert!(ui.node("agenda-details").is_some());
    assert!(ui.node("agenda-delete").is_none());
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some("calendar-grid-events"));
    assert_eq!(saved(root), snapshot);
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_day_grid_exposes_all_day_and_due_task_before_hour_slots() {
    use bruhs_ui::calendar as cal;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path();
    let day = cal::now().date();
    let end = day + cal::Span::days(1);
    let snapshot = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "work_items":[{"id":"due","title":"Confirm delivery","status":"todo","priority":"medium","updated_at":0,"due_date":day.to_string()}],
        "calendar_events":[{"id":"farm","title":"Orchard visit","start_at":format!("{day}T00:00:00"),"end_at":format!("{end}T00:00:00"),"all_day":true}]
    });
    let original = root.join("original");
    fs::write(&original, snapshot.to_string()).unwrap();
    let mut ui = Session::new(
        create_copy(&original, &root.join("copy")).unwrap(),
        1280.,
        740.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-day", Input::Activate));
    let all = ui
        .node("calendar-all-day-label")
        .expect("All-day events and due tasks lacked a row above the hours");
    assert!(all.bounds.y >= ui.node("calendar-day-header-0").unwrap().bounds.y);
    let event = ui.node("all-day-0-0").unwrap();
    assert_eq!(event.control.name(), "Orchard visit");
    assert!(ui.input("all-day-0-0", Input::Activate));
    assert!(ui
        .node("calendar-card-when")
        .unwrap()
        .control
        .name()
        .contains("all day"));
    assert!(ui.input("calendar-card-edit", Input::Activate));
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.input("all-day-0-1", Input::Activate));
    assert!(
        matches!(&ui.node("task-detail-title").unwrap().control,peel::Control::Field{value,..} if value=="Confirm delivery")
    );
    assert_eq!(saved(root), snapshot);
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_week_card_reanchors_to_its_own_event_on_resize_and_reopen() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = fixture(dir.path());
    assert!(ui.input("day-plan-cancel", Input::Activate));
    assert!(ui.input("calendar-week", Input::Activate));
    let find = |ui: &Session<Sidebar>| {
        ui.nodes()
            .iter()
            .find(|n| n.key.starts_with("block-") && n.control.name() == "Meeting")
            .expect("provider event")
            .key
    };
    assert!(ui.input(find(&ui), Input::Activate));
    ui.resize(780., 540.);
    let compact = ui.dialog_bounds().unwrap();
    assert_eq!(
        ui.node("calendar-card-title").unwrap().control.name(),
        "Meeting"
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(find(&ui)));
    assert!(ui.input(find(&ui), Input::Activate));
    assert_eq!(
        compact,
        ui.dialog_bounds().unwrap(),
        "A resized preview kept the obsolete grid coordinates"
    );

    assert!(ui.dismiss_dialog());
    ui.resize(1280., 900.);
    assert!(ui.input("calendar-day", Input::Activate));
    assert!(ui.input(find(&ui), Input::Activate));
    let wide = ui.dialog_bounds().unwrap();
    ui.resize(390., 650.);
    assert_eq!(
        ui.node("calendar-card-title").unwrap().control.name(),
        "Meeting"
    );
    ui.resize(1280., 900.);
    assert_eq!(wide, ui.dialog_bounds().unwrap());
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(find(&ui)));
}

#[cfg(target_os = "macos")]
#[test]
fn agenda_conflict_keep_both_saves_an_editable_copy_and_preserves_provider_fields() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path();
    let original = root.join("original");
    let invite = json!({"id":"invite","title":"Field trip","notes":"Old","calendar_id":"primary","source":"google",
        "google_event_id":"field","start_at_ms":100000,"end_at_ms":200000,
        "all_day":false,"created_at":0,"updated_at":110,"future":"preserve"});
    let local: bruhs_models::CalendarEvent = serde_json::from_value(invite.clone()).unwrap();
    let remote = bruhs_models::CalendarEvent {
        title: "Revised title".into(),
        notes: Some("New".into()),
        start_at_ms: 300000.,
        end_at_ms: 400000.,
        updated_at: 120,
        ..local.clone()
    };
    let mut preferences = bruhs_models::SchedulingPreferences::default();
    preferences
        .conflicts
        .push(bruhs_models::SchedulingConflict::detected(
            &local, &remote, 120,
        ));
    preferences.updated_at_ms = 120;
    let mut snapshot = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "google_events":[invite],"scheduling_preferences":preferences});
    snapshot["scheduling_preferences"]["conflicts"][0]["future"] = json!("ok");
    fs::write(&original, snapshot.to_string()).unwrap();
    let mut ui = Session::new(
        create_copy(&original, &root.join("copy")).unwrap(),
        390.,
        740.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(
        ui.node("calendar-conflict-both-0").is_some(),
        "Calendar drawer offered no way to preserve both versions"
    );
    assert!(ui.input("calendar-conflict-both-0", Input::Activate));
    assert!(!ui.input("calendar-conflict-both-0", Input::Activate));
    drop(ui);
    let data = saved(root);
    let decision = &data["scheduling_preferences"]["conflicts"][0];
    assert_eq!(decision["resolution"], "duplicate_local");
    assert_eq!(decision["future"], "ok");
    let invite = &data["google_events"][0];
    assert_eq!(invite["title"], "Revised title");
    assert_eq!(invite["notes"], "New");
    assert_eq!(invite["google_event_id"], "field");
    assert_eq!(invite["future"], "preserve");
    let events = data["calendar_events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    let copy = &events[0];
    assert_eq!(copy["title"], "Field trip (local copy)");
    assert_eq!(copy["notes"], "Old");
    assert_eq!(copy["start_at_ms"], 100000);
    assert_ne!(copy["id"], "invite");
    assert!(copy.get("google_event_id").is_none());
    assert_eq!(fs::read_to_string(&original).unwrap(), snapshot.to_string());
}
