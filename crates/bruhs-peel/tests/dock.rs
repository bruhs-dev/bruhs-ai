use bruhs_peel::chat::{desktop, Event, Turn};
use peel::{Control, Input, Session};
use serde_json::{json, Value};
use std::fs;
use std::{
    cell::Cell,
    collections::VecDeque,
    rc::Rc,
    task::{Context, Poll},
};

struct Stream {
    events: VecDeque<Event>,
    delivered: Rc<Cell<usize>>,
}
impl Turn for Stream {
    fn poll_event(&mut self, _: &mut Context<'_>) -> Poll<Event> {
        let Some(event) = self.events.pop_front() else {
            panic!("extra poll after Done");
        };
        self.delivered.set(self.delivered.get() + 1);
        Poll::Ready(event)
    }
}

#[test]
fn dock_live_reply_finishes_behind_tasks_across_the_compact_breakpoint() {
    for n in [100, 1_000, 10_000] {
        let text = "A **live** reply 🍊\n\n".repeat(n) + "~~~rust\nfn work() {}\n~~~\n";
        let result = text.clone() + "\nfinished 🍊";
        let delivered = Rc::new(Cell::new(0));
        let stream = delivered.clone();
        let model = desktop("Fixture".into(), "codex/fixture".into(), move |r| {
            assert_eq!(r.prompt, "Question");
            assert_eq!(stream.get(), 0, "repeated send");
            Box::new(Stream {
                events: [
                    Event::Text(text.clone()),
                    Event::Text("\nfinished 🍊".into()),
                    Event::Result {
                        answer: result.clone(),
                        duration_ms: 42,
                    },
                    Event::Done,
                ]
                .into(),
                delivered: stream.clone(),
            })
        });
        let mut ui = Session::new(model, 1280., 900.);
        assert!(ui.input("draft", Input::Edit("Question".into())));
        assert!(ui.input("send", Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(delivered.get(), 1);
        assert!(ui.input("draft", Input::Edit("next question 🍊".into())));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.node("draft").is_none());
        ui.poll_local(|| {});
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit("Recover".into())));
        assert!(ui.input("task-create", Input::Activate));
        assert!(ui.input("task-list", Input::Open(0)));
        ui.resize(390., 740.);
        ui.poll_local(|| {});
        assert!(ui.input("task-progress", Input::Activate));
        ui.poll_local(|| {});
        assert_eq!(delivered.get(), 4);
        assert!(ui.node("reply").is_none());
        assert!(ui.input("task-done", Input::Activate));
        assert!(ui.input("tasks-chat", Input::Activate));
        assert_eq!(ui.take_focus(), Some("draft"));
        assert!(
            matches!(&ui.node("draft").expect("composer").control, Control::Editor{value,..} if value=="next question 🍊")
        );
        let Control::Document { text, .. } = &ui.node("reply").expect("completed reply").control
        else {
            panic!("expected document")
        };
        let reply = text.text();
        assert_eq!(reply.matches("reply 🍊").count(), n);
        assert_eq!(reply.matches("fn work() {}").count(), 1);
        assert_eq!(reply.matches("finished 🍊").count(), 1);
        assert!(ui.input("back", Input::Activate));
        assert!(ui.input("apps", Input::Activate));
        assert!(ui.input("apps-list", Input::Open(1)));
        assert!(ui.input("task-hide", Input::Activate));
        assert!(ui.node("task-empty").is_some());
        assert!(ui.input("back", Input::Activate));
        assert!(ui.node("threads").is_some());
    }
}

#[test]
fn agenda_day_plan_opens_from_tasks_and_review_can_be_cancelled_without_writing() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let original = dir.path().join("original");
    let copy = dir.path().join("copy");
    let bytes =
        json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}]}).to_string();
    fs::write(&original, &bytes).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&original, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.shortcut(peel::Shortcut::character('k', false, false), None));
    assert!(ui.input("command-query", Input::Edit("Plan my day".into())));
    assert!(ui.input("command-results", Input::Activate));
    assert!(
        ui.node("day-plan-review").is_some(),
        "expected today's review"
    );
    assert!(ui.node("calendar-cell-0").is_none());
    assert!(!ui.input("day-plan-apply", Input::Activate));
    assert!(ui.input("day-plan-cancel", Input::Activate));
    assert_eq!(ui.take_focus(), Some("calendar-plan"));
    assert!(ui.shortcut(peel::Shortcut::character('y', true, false), None));
    ui.resize(390., 740.);
    assert!(ui.input("day-plan-cancel", Input::Activate));
    assert!(ui.input("calendar-plan", Input::Activate));
    assert!(ui.input("day-plan-cancel", Input::Activate));
    assert!(ui.take_requests().is_empty());
    drop(ui);
    assert_eq!(fs::read_to_string(copy).unwrap(), bytes);
}

#[test]
fn agenda_palette_reaches_new_note_calendar_and_meetings() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 900.);
    let palette = peel::Shortcut::character('k', false, false);
    for (query, key) in [
        ("New meeting note", "agenda-title"),
        ("Calendar", "calendar-month"),
        ("Meetings", "agenda-search"),
    ] {
        assert!(ui.shortcut(palette, None));
        assert!(ui.input("command-query", Input::Edit(query.into())));
        assert!(ui.input("command-results", Input::Activate));
        assert!(ui.node(key).is_some(), "{query}");
        if key == "agenda-title" {
            assert_eq!(ui.take_focus(), Some("agenda-title"));
            assert!(!ui.shortcut(palette, Some("agenda-title")));
            assert!(ui.input("agenda-cancel", Input::Activate));
        }
    }
    assert!(ui.input("agenda-search", Input::Edit("no results".into())));
    assert!(ui.node("agenda-empty").is_some());
    assert!(ui.input("agenda-calendar", Input::Activate));
    assert!(ui.input("calendar-cell-10", Input::Activate));
    assert!(ui.node("calendar-cell-10").is_none());
    assert!(ui.input("calendar-today", Input::Activate));
}

#[test]
fn agenda_switches_dates_saves_notes_and_restores_chat() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 900.);
    assert!(ui.input("draft", Input::Edit("chat 🍊".into())));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert_eq!(ui.take_focus(), Some("agenda-new"));
    assert!(ui.node("draft").is_none());
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Release".into())));
    assert!(ui.input("event-start", Input::Edit("2028-02-30T15:00".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.node("agenda-error").is_some());
    assert!(ui.input("event-start", Input::Edit("2028-02-29T15:00".into())));
    assert!(ui.input("event-end", Input::Edit("2028-02-29T16:00".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.input("calendar-day", Input::Activate));
    assert!(ui.input("calendar-next", Input::Activate));
    assert!(ui.node("agenda-list").is_none());
    assert!(ui.node("calendar-day-header-0").is_some());
    assert!(ui.input("calendar-prev", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.node("event-end").is_some());
    assert!(ui.input("agenda-title", Input::Cancel));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Standup".into())));
    assert!(ui.input("agenda-body", Input::Edit("New notes 🍊".into())));
    ui.resize(390., 740.);
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor{value,..} if value=="New notes 🍊")
    );
    assert!(ui.input("agenda-delete", Input::Activate));
    assert!(ui.input("agenda-confirm", Input::Activate));
    assert!(ui.node("agenda-empty").is_some());
    assert!(ui.input("agenda-calendar", Input::Activate));
    assert!(ui.input("calendar-week", Input::Activate));
    assert!(ui.input("calendar-month", Input::Activate));
    assert!(ui.input("agenda-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(
        matches!(&ui.node("draft").unwrap().control, Control::Editor{value,..} if value=="chat 🍊")
    );
}

#[test]
fn agenda_find_time_in_a_narrow_drawer_keeps_the_desktop_preference() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 740.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.node("calendar-unscheduled").is_none());
    ui.resize(390., 740.);
    assert!(ui.input("calendar-rail", Input::Activate));
    let bounds = ui.dialog_bounds().expect("temporary task drawer");
    assert_eq!(bounds.width, 264.);
    assert_eq!(bounds.x + bounds.width, 390.);
    assert!(!ui.input("agenda-new", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("calendar-rail"));
    assert!(ui.input("calendar-rail", Input::Activate));
    ui.resize(1280., 740.);
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.node("calendar-unscheduled").is_none());
    ui.resize(900., 740.);
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.input("calendar-find-0", Input::Activate));
    assert!(ui.node("calendar-rail-empty").is_some());
    assert!(ui.input("calendar-drawer-close", Input::Activate));
    assert!(ui.node("calendar-unscheduled").is_none());
    ui.resize(1280., 740.);
    assert!(ui.node("calendar-unscheduled").is_none());
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.node("calendar-rail-empty").is_some());
}

#[test]
fn agenda_find_time_tracks_the_displayed_task_after_the_rail_refills() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 740.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    for i in 0..10 {
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit(format!("Review {i}"))));
        assert!(ui.input("task-create", Input::Activate));
    }
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    let caption = |ui: &Session<_>, key| ui.node(key).unwrap().control.name().to_owned();
    assert_eq!(caption(&ui, "calendar-task-7"), "Review 7");
    assert_eq!(caption(&ui, "calendar-minutes-7"), "60m");
    assert_eq!(caption(&ui, "calendar-more-tasks"), "+2 more in Tasks");
    assert!(ui.node("calendar-find-8").is_none());
    ui.resize(680., 580.);
    assert!(!ui.input("calendar-find-7", Input::Activate));
    ui.resize(1280., 740.);
    assert!(ui.input("calendar-find-7", Input::Activate));
    assert_eq!(ui.take_focus(), Some("calendar-find-7"));
    assert_eq!(caption(&ui, "calendar-task-7"), "Review 8");
    assert_eq!(caption(&ui, "calendar-more-tasks"), "+1 more in Tasks");
    assert!(ui.input("calendar-more-tasks", Input::Activate));
    assert!(ui.node("task-list").is_some());
}

#[test]
fn agenda_backing_out_of_delete_preserves_unsaved_event_notes() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 740.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("Test".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.input("agenda-body", Input::Edit("unsaved 🍊".into())));
    assert!(ui.input("agenda-delete", Input::Activate));
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.node("agenda-body").is_some(), "cancel lost the edit");
    assert!(
        matches!(&ui.node("agenda-body").unwrap().control, Control::Editor{value,..} if value=="unsaved 🍊")
    );
    assert!(ui.input("agenda-delete", Input::Activate));
    assert!(ui.input("agenda-confirm", Input::Activate));
    assert!(ui.node("agenda-list").is_none());
    assert!(ui.input("calendar-day", Input::Activate));
    assert!(ui.node("agenda-list").is_none());
    assert!(ui.node("calendar-day-header-0").is_some());
}

#[test]
fn agenda_desktop_sidebar_changes_with_the_page_and_retains_narrow_navigation() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(
        ui.node("threads").is_none(),
        "Calendar sidebar still shows chats"
    );
    assert!(ui.node("agenda-calendar").unwrap().bounds.x < 124.);
    assert!(ui.node("agenda-meetings").unwrap().bounds.x < 248.);
    assert!(ui.node("agenda-new").unwrap().bounds.y < 16.);
    assert!(ui.node("calendar-cell-41").unwrap().bounds.y > 700.);
    assert!(ui.node("calendar-unscheduled").is_some());
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.node("calendar-unscheduled").is_none());
    assert!(ui.input("mini-next", Input::Activate));
    assert!(ui.input("mini-cell-16", Input::Activate));
    assert!(ui.node("calendar-cell-41").is_some());
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.node("threads").is_none());
    assert!(ui.node("mini-next").is_none());
    ui.resize(390., 740.);
    assert!(ui.input("agenda-calendar", Input::Activate));
    assert!(ui.input("agenda-chat", Input::Activate));
    assert!(ui.node("draft").is_some());
    ui.resize(1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.node("threads").is_none());
    assert!(ui.input("task-overdue", Input::Activate));
    assert!(ui.input("task-waiting", Input::Activate));
    assert!(ui.input("task-all", Input::Activate));
    assert!(ui.input("tasks-chat", Input::Activate));
    assert!(ui.node("threads").is_some());
}

#[test]
fn agenda_rail_preference_round_trips_but_calendar_starts_in_the_current_month() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let original = json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],"calendar_mode":"week","calendar_anchor":"1999-01-01","calendar_rail_hidden":true}).to_string();
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(
        ui.node("calendar-unscheduled").is_none(),
        "hidden rail reappeared"
    );
    assert!(ui.node("calendar-rail").is_some());
    assert!(ui.node("calendar-cell-41").is_some());
    let today = bruhs_ui::calendar::now().date();
    assert_eq!(
        ui.node("agenda-heading-page").unwrap().control.name(),
        today.format("%B").to_string()
    );
    assert_eq!(
        ui.node("agenda-heading-year").unwrap().control.name(),
        today.format("%Y").to_string()
    );
    assert!(ui.input("calendar-rail", Input::Activate));
    assert!(ui.node("calendar-unscheduled").is_some());
    drop(ui);
    let data: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(data["calendar_rail_hidden"], false);
    assert_eq!(data["calendar_anchor"], "1999-01-01");
    assert_eq!(data["calendar_mode"], "week");
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
}
#[test]
fn agenda_task_board_respects_status_identity_filters_and_workspace_preferences() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let items:Vec<_>=["canceled","todo","in_progress","backlog","done","todo"].iter().enumerate().map(|(i,s)|json!({
        "id":i.to_string(),"title":format!("Task {i}"),"priority":"urgent","updated_at":"now","status":s,
        "due_date":(i==0).then(||bruhs_ui::calendar::now().date().to_string())
    })).collect();
    let original=json!({"threads":[{"id":"a","title":"A","project_name":"","messages":[]}],"work_items":items,"task_view_mode":"board"}).to_string();
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    fn ids(ui: &Session<impl peel::App>, key: &str) -> Vec<u64> {
        let Control::List { rows, .. } = &ui
            .node(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .control
        else {
            panic!("expected task column")
        };
        rows.items().iter().map(|item| item.id).collect()
    }
    assert_eq!(ids(&ui, "board-todo"), [1, 5]);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.node("task-body").is_some());
    assert_eq!(ui.take_focus(), Some("task-todo"));
    assert_eq!(ids(&ui, "board-backlog"), [3]);
    assert_eq!(ids(&ui, "board-progress"), [2]);
    assert_eq!(ids(&ui, "board-done"), [4]);
    assert!(ui.node("task-list").is_none());
    assert!(ui.input("board-todo", Input::Open(5)));
    assert!(ui.input("task-progress", Input::Activate));
    assert_eq!(ids(&ui, "board-todo"), [1]);
    assert_eq!(ids(&ui, "board-progress"), [2, 5]);
    assert!(ui.input("task-hide", Input::Activate));
    assert!(ui.node("board-done").is_none());
    assert!(ui.input("task-search", Input::Edit("Task 5".into())));
    assert_eq!(ids(&ui, "board-progress"), [5]);
    ui.resize(390., 740.);
    let narrow = ui.node("board-progress").unwrap().bounds;
    assert!(narrow.width > 150. && narrow.height > 55., "{narrow:?}");
    assert!(ui.node("task-mode-list").is_some());
    ui.resize(1280., 900.);
    assert!(ui.input("task-mode-list", Input::Activate));
    assert_eq!(ids(&ui, "task-list"), [5]);
    assert!(ui.input("task-search", Input::Edit(String::new())));
    assert!(ui.input("task-hide", Input::Activate));
    assert_eq!(ids(&ui, "task-list"), [0, 1, 2, 3, 4, 5]);
    drop(ui);
    let data: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(data["task_view_mode"], "list");
    assert_eq!(data["work_items"][5]["status"], "in_progress");
    assert_eq!(data["work_items"][1], items[1]);
    assert_eq!(fs::read_to_string(&source).unwrap(), original);
}
#[test]
fn agenda_deleting_a_filed_note_clears_all_links_without_touching_recordings() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let original = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "meeting_notes":[{"id":"same","title":"Plan","body":"remember","created_at":1,"updated_at":2}],
        "meeting_folders":[
            {"id":"f1","name":"Folder","future":42,"items":[{"kind":"meeting","id":"same","keep":11},{"kind":"note","id":"same"}]},
            {"id":"f2","name":"Another","items":[{"kind":"note","id":"same"},{"kind":"note","id":"different"}]},
            {"id":"f3","name":"Unrelated"}]
    });
    fs::write(&source, original.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.input("agenda-delete", Input::Activate));
    assert!(ui.input("agenda-confirm", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(saved["meeting_notes"], json!([]));
    let actual = &saved["meeting_folders"];
    assert_eq!(
        actual[0]["items"],
        json!([{"kind":"meeting","id":"same","keep":11}])
    );
    assert_eq!(actual[0]["future"], 42);
    assert_eq!(
        actual[1]["items"],
        json!([{"kind":"note","id":"different"}])
    );
    assert_eq!(actual[2], original["meeting_folders"][2]);
    assert_eq!(fs::read_to_string(source).unwrap(), original.to_string());
}

#[test]
fn agenda_task_creation_uses_backlog_or_the_chosen_column_and_keeps_selection() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("input");
    let copy = dir.path().join("output");
    let data = json!({"threads":[{"id":"t","title":"t","project_name":"","messages":[]}]});
    fs::write(&source, data.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-title"));
    assert!(ui.input("task-create", Input::Activate));
    assert_eq!(
        ui.node("task-error").unwrap().control.name(),
        "Title is required."
    );
    assert!(ui.input("task-title", Input::Edit("  Try 🍊  ".into())));
    assert!(ui.input("task-description", Input::Edit("line one\nline two".into())));
    assert!(ui.input("task-priority-high", Input::Activate));
    assert!(ui.input("task-due", Input::Edit("2028-02-29".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.node("task-body").is_none());
    assert!(ui.input("task-list", Input::Open(0)));
    assert!(ui.input("task-mode-board", Input::Activate));
    assert!(ui.input("board-new-progress", Input::Activate));
    ui.resize(390., 740.);
    assert!(ui.input("task-title", Input::Edit("Second".into())));
    assert!(ui.input("task-title", Input::Activate));
    let Control::Field { value, .. } = &ui.node("task-detail-title").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "Try 🍊");
    assert!(
        matches!(&ui.node("task-body").unwrap().control,Control::Editor{value,..} if value=="line one\nline two")
    );
    assert!(ui.input("board-new-done", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Discard".into())));
    assert!(ui.input("task-title", Input::Cancel));
    assert!(ui.node("task-title").is_none());
    drop(ui);
    let result: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    let tasks = result["work_items"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0]["status"], "backlog");
    assert_eq!(tasks[0]["title"], "Try 🍊");
    assert_eq!(tasks[0]["description"], "line one\nline two");
    assert_eq!(tasks[0]["priority"], "high");
    assert_eq!(tasks[0]["due_date"], "2028-02-29");
    assert_eq!(tasks[1]["status"], "in_progress");
    assert_eq!(tasks[1]["priority"], "none");
    assert_eq!(tasks[1]["description"], Value::Null);
    assert_eq!(tasks[1]["due_date"], Value::Null);
}

#[test]
fn agenda_task_projects_scope_both_modes_and_keep_the_chat_folder_separate() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("output");
    let task = |id: &str, project: &str, status: &str| {
        json!({
            "id":id,"title":id,"priority":"urgent","project_id":project,"updated_at":"now",
            "status":status,"due_date":"2000-01-01","extra":{"keep":"🍊"}
        })
    };
    let snapshot = json!({
        "threads":[{"id":"a","title":"A","project_name":"Chat","project_path":"/chat","messages":[]}],
        "sidebar_project_filter":["/chat"],"selected_project_id":"b",
        "projects":[{"id":"a","name":"First"},{"id":"b","name":"Second"}],
        "work_items":[task("one","a","todo"),task("two","b","todo"),task("three","b","done")]
    });
    fs::write(&source, snapshot.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    fn rows<'a>(ui: &'a Session<impl peel::App>, key: &str) -> &'a [peel::Item] {
        let Control::List { rows, .. } = &ui
            .node(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .control
        else {
            panic!()
        };
        rows.items()
    }
    let ids = |key: &str, ui: &Session<_>| rows(ui, key).iter().map(|r| r.id).collect::<Vec<_>>();
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert_eq!(ids("task-list", &ui), [0, 1, 2]);
    assert_eq!(rows(&ui, "task-projects")[1].trailing.as_deref(), Some("1"));
    assert!(ui.input("task-projects", Input::Open(1)));
    assert_eq!(ids("task-list", &ui), [1, 2]);
    assert!(ui.input("task-mode-board", Input::Activate));
    assert_eq!(ids("board-todo", &ui), [1]);
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Keep me".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert_eq!(ids("board-backlog", &ui), [3]);
    assert_eq!(rows(&ui, "task-projects")[1].trailing.as_deref(), Some("2"));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Send elsewhere".into())));
    assert!(ui.input("new-task-project", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("new-task-project"));
    assert!(ui.input("new-task-project", Input::Activate));
    assert!(ui.input("task-project-options", Input::Open(1)));
    assert!(ui.input("task-create", Input::Activate));
    assert_eq!(ids("board-backlog", &ui), [3]);
    assert!(ui.input("task-overdue", Input::Activate));
    assert_eq!(ids("board-todo", &ui), [0, 1]);
    ui.resize(390., 740.);
    assert!(ui.input("task-project-menu", Input::Activate));
    assert!(ui.input("task-projects", Input::Open(0)));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ids("board-backlog", &ui), [4]);
    assert!(ui.input("board-todo", Input::Open(0)));
    assert!(ui.input("task-change-project", Input::Activate));
    assert!(ui.input("task-project-options", Input::Open(0)));
    assert!(rows(&ui, "board-todo").is_empty());
    assert!(ui.input("task-project-menu", Input::Activate));
    assert!(ui.input("task-all", Input::Activate));
    assert_eq!(ids("board-todo", &ui), [0, 1]);
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert!(saved["selected_project_id"].is_null());
    assert_eq!(
        saved["sidebar_project_filter"],
        snapshot["sidebar_project_filter"]
    );
    assert_eq!(saved["projects"], snapshot["projects"]);
    let items = &saved["work_items"];
    assert!(items[0]["project_id"].is_null());
    assert_eq!(items[0]["extra"], snapshot["work_items"][0]["extra"]);
    assert_eq!(items[1], snapshot["work_items"][1]);
    assert_eq!(items[3]["project_id"], "b");
    assert_eq!(items[4]["project_id"], "a");
    assert_eq!(items[4]["title"], "Send elsewhere");
    assert_eq!(fs::read_to_string(&source).unwrap(), snapshot.to_string());
}

#[test]
fn agenda_new_task_projects_append_to_the_copy_and_start_unfiltered_on_reopen() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("input");
    let copy = dir.path().join("output");
    let data = json!({"threads":[{"id":"t","title":"Hello","project_name":"","messages":[]}],"projects":[{"name":"Keep","id":"old","extra":[1,2]}]});
    fs::write(&source, data.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    for title in ["Task A", "Task B"] {
        assert!(ui.input("task-new-project", Input::Activate));
        assert!(ui.node("task-empty").is_some());
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit(title.into())));
        assert!(ui.input("task-create", Input::Activate));
    }
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(saved["projects"][0], data["projects"][0]);
    for i in 1..=2 {
        let project = &saved["projects"][i];
        assert_eq!(project["name"], format!("Project {}", i + 1));
        assert!(project["id"].is_string());
        assert_eq!(project["id"], saved["work_items"][i - 1]["project_id"]);
    }
    assert_eq!(saved["selected_project_id"], saved["projects"][2]["id"]);
    let mut reopened = Session::new(bruhs_peel::open_snapshot(&copy).unwrap(), 1280., 900.);
    assert!(reopened.input("apps", Input::Activate));
    assert!(reopened.input("apps-list", Input::Open(1)));
    let Control::List { rows, .. } = &reopened.node("task-list").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
}

#[test]
fn agenda_project_save_does_not_duplicate_a_pending_project_when_the_window_closes() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("input");
    let copy = dir.path().join("output");
    fs::write(
        &source,
        r#"{"threads":[{"id":"t","title":"t","project_name":"","messages":[]}]}"#,
    )
    .unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new-project", Input::Activate));
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    let saved = pending.pop().unwrap().run().unwrap();
    assert!(ui.input("task-new-project", Input::Activate));
    assert!(ui.complete(saved));
    drop(ui);
    let state: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    let projects = state["projects"].as_array().unwrap();
    assert_eq!(projects.len(), 2, "{projects:?}");
    assert_ne!(projects[0]["id"], projects[1]["id"]);
    assert_eq!(state["selected_project_id"], projects[1]["id"]);
}

#[test]
fn agenda_new_project_stays_with_the_task_filters_after_a_resize() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    for height in [900., 600., 1200.] {
        ui.resize(1280., height);
        let waiting = ui.node("task-waiting").unwrap().bounds;
        let new = ui.node("task-new-project").unwrap().bounds;
        assert!(
            new.y > waiting.y && new.y - waiting.y <= 128.,
            "New project detached from the views at {height} pt: {waiting:?} {new:?}"
        );
        let heading = ui.node("task-projects-heading").unwrap().bounds;
        assert!(heading.y >= waiting.y + waiting.height && heading.y + heading.height <= new.y);
    }
    assert!(ui.input("task-new-project", Input::Activate));
    let projects = ui.node("task-projects").unwrap().bounds;
    assert!(projects.height >= 32.);
    let add = ui.node("task-new-project").unwrap().bounds;
    assert!(add.y >= projects.y + projects.height && add.y - projects.y <= 72.);
    for _ in 0..12 {
        assert!(ui.input("task-new-project", Input::Activate));
    }
    ui.resize(1280., 568.);
    let projects = ui.node("task-projects").unwrap().bounds;
    let add = ui.node("task-new-project").unwrap().bounds;
    assert!(projects.height >= 32. && projects.y + projects.height <= add.y);
    assert!(add.y + add.height <= ui.node("tasks-chat").unwrap().bounds.y);
    assert!(ui.input("task-projects", Input::Open(12)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-form-cancel", Input::Activate));
}

#[test]
fn agenda_delete_project_respects_checkout_and_survives_a_pending_save() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("output");
    let task = |id: &str, project: &str, status: &str| {
        json!({
            "id":id,"title":id,"priority":"none","status":status,"project_id":project,
            "updated_at":"now","future":{"preserve":"🍊"}
        })
    };
    let data = json!({
        "threads":[{"id":"t","title":"Hello","project_name":"","messages":[]}],
        "projects":[{"id":"a","name":"Personal"},{"id":"b","name":"Code","future":42},{"id":"c","name":"Empty"}],
        "project_list":{"entries":[{"project_id":"b","name":"Code","path":"/never/open","created":1}]},
        "selected_work_item_id":"a2",
        "work_items":[task("a1","a","todo"),task("b1","b","todo"),task("a2","a","done")]
    });
    fs::write(&source, data.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    let delete = |key| Input::ContextMenu(key, "delete-project");
    assert!(
        !ui.input("task-projects", delete(1)),
        "checkout is protected"
    );
    assert!(ui.input("task-projects", delete(0)));
    assert_eq!(ui.take_focus(), Some("remove-cancel"));
    assert_eq!(
        ui.node("remove-prompt").unwrap().control.name(),
        "Delete project \"Personal\" and 2 tasks?"
    );
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-projects"));
    assert!(ui.take_requests().is_empty());
    assert_eq!(fs::read_to_string(&copy).unwrap(), data.to_string());
    assert!(ui.input("task-list", Input::Open(1)));
    assert!(ui.input("task-progress", Input::Activate));
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    let first = requests.pop().unwrap().run().unwrap();
    assert!(ui.input("task-projects", delete(0)));
    assert!(ui.input("remove-confirm", Input::Activate));
    assert!(
        !ui.input("task-projects", delete(0)),
        "stale project commands must expire"
    );
    assert!(
        !ui.input("task-list", Input::Check(0, true)),
        "deleted row must not alias survivor"
    );
    assert!(ui.node("task-body").is_some());
    assert!(ui.input("task-done", Input::Activate));
    assert!(ui.complete(first));
    assert!(ui.input("task-projects", delete(2)));
    assert!(
        ui.dialog_bounds().is_none(),
        "empty project deletes immediately"
    );
    assert!(!ui.input("task-projects", delete(1)));
    assert!(ui.input("task-new-project", Input::Activate));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Added after delete".into())));
    assert!(ui.input("task-create", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(saved["projects"].as_array().unwrap().len(), 2);
    assert_eq!(saved["projects"][0], data["projects"][1]);
    assert_eq!(saved["project_list"], data["project_list"]);
    assert!(saved["selected_work_item_id"].is_null());
    let items = saved["work_items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], "b1");
    assert_eq!(items[0]["status"], "done");
    assert_eq!(items[0]["future"], data["work_items"][1]["future"]);
    assert_eq!(items[1]["project_id"], saved["projects"][1]["id"]);
    assert_eq!(fs::read_to_string(&source).unwrap(), data.to_string());
}

#[test]
fn agenda_delete_task_and_project_in_compact_board_round_trip() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("output");
    fs::write(
        &source,
        r#"{"threads":[{"id":"t","title":"Hello","project_name":"","messages":[]}]}"#,
    )
    .unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new-project", Input::Activate));
    assert!(ui.input("task-mode-board", Input::Activate));
    for title in ["Discard 🍊", "Another"] {
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit(title.into())));
        assert!(ui.input("task-create", Input::Activate));
    }
    ui.resize(390., 740.);
    assert!(ui.input("board-backlog", Input::Open(0)));
    assert!(ui.input("task-delete", Input::Activate));
    assert_eq!(
        ui.node("remove-prompt").unwrap().control.name(),
        "Delete task \"Discard 🍊\"?"
    );
    assert!(ui.input("remove-cancel", Input::Activate));
    assert!(ui.input("task-delete", Input::Activate));
    assert!(ui.input("remove-confirm", Input::Activate));
    assert!(ui.node("task-body").is_none());
    assert!(!ui.input("board-backlog", Input::Open(0)));
    assert!(ui.input("task-project-menu", Input::Activate));
    assert!(ui.input("task-projects", Input::ContextMenu(0, "delete-project")));
    assert_eq!(
        ui.node("remove-prompt").unwrap().control.name(),
        "Delete project \"Project 1\" and 1 task?"
    );
    assert!(ui.dismiss_dialog());
    assert!(ui.input("task-projects", Input::ContextMenu(0, "delete-project")));
    assert!(ui.input("remove-confirm", Input::Activate));
    assert!(ui.node("task-projects").is_none());
    assert!(ui.dismiss_dialog());
    assert_eq!(
        ui.node("tasks-heading").unwrap().control.name(),
        "All tasks"
    );
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert!(saved["selected_project_id"].is_null());
    assert_eq!(saved["projects"], json!([]));
    assert_eq!(saved["work_items"], json!([]));
}

#[test]
fn agenda_checkout_chooser_uses_saved_identity_without_retargeting_chat() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("input");
    let copy = dir.path().join("output");
    let first = json!({"name":"A","path":"/not-mounted/A"});
    let next = json!({"name":"Another","path":"/not-mounted/B"});
    let data = json!({
      "threads":[{"id":"t","title":"Hello","project_name":"Chat","project_path":"/chat","messages":[]}],
      "recent_projects":[first,next],"projects":[{"id":"saved","name":"A"}],
      "project_list":{"mode":"manual","future":43,"entries":[{"project_id":"saved","name":"A","path":first["path"],"created":7,"other":"untouched"}]},
      "sidebar_project_filter":["/chat"],
      "work_items":[{"id":"existing","title":"Saved task","project_id":"saved","status":"todo","priority":"low","updated_at":"now"}]
    });
    fs::write(&source, data.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("draft", Input::Edit("Keep 🍊".into())));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-folder", Input::Activate));
    assert_eq!(ui.take_focus(), Some("project-filter"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-folder"));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("task-folder", Input::Activate));
    assert!(ui.input("projects", Input::Open(0)));
    assert_eq!(ui.node("tasks-heading").unwrap().control.name(), "A");
    assert!(ui.node("task-list").is_some());
    ui.resize(390., 740.);
    assert!(ui.input("task-project-menu", Input::Activate));
    assert!(ui.input("task-folder", Input::Activate));
    assert!(ui.input("project-filter", Input::Edit("another".into())));
    assert!(ui.input("projects", Input::Open(1)));
    assert!(ui.dialog_bounds().is_none());
    assert_eq!(ui.take_focus(), Some("task-project-menu"));
    assert_eq!(ui.node("tasks-heading").unwrap().control.name(), "Another");
    assert!(ui.node("task-empty").is_some());
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Added".into())));
    assert!(ui.input("task-create", Input::Activate));
    ui.resize(1280., 900.);
    assert!(!ui.input("task-projects", Input::ContextMenu(1, "delete-project")));
    assert!(ui.input("tasks-chat", Input::Activate));
    assert!(
        matches!(&ui.node("draft").unwrap().control,Control::Editor{value,..} if value=="Keep 🍊")
    );
    assert_eq!(ui.node("project-crumb").unwrap().control.name(), "Chat");
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    assert_eq!(saved["threads"], data["threads"]);
    assert_eq!(
        saved["sidebar_project_filter"],
        data["sidebar_project_filter"]
    );
    assert_eq!(saved["active_project"], next);
    assert_eq!(saved["recent_projects"], json!([next, first]));
    assert_eq!(
        saved["project_list"]["entries"][0],
        data["project_list"]["entries"][0]
    );
    assert_eq!(saved["project_list"]["future"], 43);
    let id = &saved["project_list"]["entries"][1]["project_id"];
    use sha2::{Digest, Sha256};
    assert_eq!(
        id,
        &format!("checkout-{:x}", Sha256::digest(b"/not-mounted/B"))
    );
    assert_eq!(saved["projects"].as_array().unwrap().len(), 2);
    assert_eq!(id, &saved["projects"][1]["id"]);
    assert_eq!(id, &saved["selected_project_id"]);
    assert_eq!(id, &saved["work_items"][1]["project_id"]);
    assert_eq!(fs::read_to_string(&source).unwrap(), data.to_string());
}

#[test]
fn agenda_import_legacy_checkout_keeps_links_and_unknown_fields() {
    use sha2::{Digest, Sha256};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("input");
    let copy = dir.path().join("output");
    let path = "/not-mounted/legacy";
    let id = format!("checkout-{:x}", Sha256::digest(path.as_bytes()));
    let data = json!({
        "threads":[{"id":"t","title":"Hello","project_name":"No path","messages":[]}],
        "projects":[{"id":id,"name":"Legacy"}],
        "project_list":{"entries":[{"name":"Legacy","path":path,"created":5,"future":42}]},
        "work_items":[{"id":"t","title":"Linked","project_id":id,"status":"todo","priority":"low","updated_at":"now"}]
    });
    fs::write(&source, data.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(!ui.input("task-projects", Input::ContextMenu(0, "delete-project")));
    for _ in 0..2 {
        assert!(ui.input("task-folder", Input::Activate));
        assert!(ui.input("project-filter", Input::Edit("no path".into())));
        assert!(ui.node("empty-projects").is_some());
        assert!(ui.input("project-filter", Input::Edit("legacy".into())));
        assert!(ui.input("projects", Input::Open(0)));
        assert_eq!(ui.node("tasks-heading").unwrap().control.name(), "Legacy");
        assert!(ui.node("task-list").is_some());
    }
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    let mut expected = data["project_list"].clone();
    expected["entries"][0]["project_id"] = json!(id);
    assert_eq!(saved["project_list"], expected);
    assert_eq!(saved["projects"], data["projects"]);
    assert_eq!(saved["selected_project_id"], id);
    assert_eq!(saved["work_items"], data["work_items"]);
}

#[test]
fn agenda_import_ambiguous_deletion_ids_fail_before_installing_copy() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("input");
    let copy = dir.path().join("output");
    for field in ["work_items", "projects"] {
        for ids in [vec!["same", "same"], vec![" "]] {
            let mut data =
                json!({"threads":[{"id":"t","title":"Hi","project_name":"","messages":[]}]});
            data[field]=Value::Array(ids.iter().map(|id|json!({"id":id,"title":"Task","name":"Personal","status":"todo","priority":"none","updated_at":"now"})).collect());
            fs::write(&source, data.to_string()).unwrap();
            assert!(
                matches!(bruhs_peel::open_workspace_copy(&source,&copy),Err(e) if e.kind()==std::io::ErrorKind::InvalidData),
                "{field} {ids:?}"
            );
            assert!(!copy.exists());
        }
    }
}

#[test]
fn agenda_task_inline_edits_keep_the_same_record_through_filter_and_reopen() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("output");
    let data = json!({
      "threads":[{"id":"t","title":"Hello","project_name":"","messages":[]}],
      "work_items":[
          {"id":"one","title":"Alpha","status":"todo","priority":"low","updated_at":"now","future":42,
           "planning":{"dependency_ids":["two"],"time_block_event_ids":["e"],"waiting_on":"Review","future":77}},
          {"id":"two","title":"Beta","status":"todo","priority":"low","updated_at":"now","description":"Keep"}
      ]
    });
    fs::write(&source, data.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-search", Input::Edit("Alpha".into())));
    assert!(ui.input("task-list", Input::Open(0)));
    assert!(ui.input("task-detail-title", Input::Edit("".into())));
    assert!(ui.input("task-detail-title", Input::Edit("Release 🍊".into())));
    let first = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("task-body", Input::Edit("日本語\nline two".into())));
    assert!(ui.input("task-detail-due", Input::Edit("2028-02-29".into())));
    assert!(ui.input("task-detail-priority", Input::Activate));
    assert!(ui.input("task-detail-menu", Input::Open(2)));
    assert!(ui.input("task-progress", Input::Activate));
    assert!(
        ui.node("task-progress")
            .unwrap()
            .control
            .accessibility_label()
            .unwrap()
            .ends_with(", selected"),
        "new status should be active after editing a filtered task"
    );
    assert!(ui.complete(first));
    ui.resize(390., 740.);
    assert!(ui.input("task-detail-close", Input::Activate));
    assert!(ui.node("task-body").is_none());
    assert!(ui.node("task-empty").is_some());
    assert!(ui.input("task-search", Input::Edit(String::new())));
    assert!(ui.input("task-mode-board", Input::Activate));
    assert!(ui.input("board-todo", Input::Open(1)));
    let Control::Editor {
        document_id: other,
        value,
        ..
    } = &ui.node("task-body").unwrap().control
    else {
        panic!()
    };
    assert_eq!(value, "Keep");
    let other = *other;
    assert!(ui.input("board-progress", Input::Open(0)));
    let Control::Editor {
        document_id, value, ..
    } = &ui.node("task-body").unwrap().control
    else {
        panic!()
    };
    assert_ne!(*document_id, other);
    assert_eq!(value, "日本語\nline two");
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    let edited = &saved["work_items"][0];
    assert_eq!(edited["title"], "Release 🍊");
    assert_eq!(edited["description"], "日本語\nline two");
    assert_eq!(edited["priority"], "high");
    assert_eq!(edited["due_date"], "2028-02-29");
    assert_eq!(edited["future"], 42);
    assert_eq!(edited["planning"], data["work_items"][0]["planning"]);
    assert_eq!(saved["work_items"][1], data["work_items"][1]);
    assert_eq!(fs::read_to_string(&source).unwrap(), data.to_string());
    let mut ui = Session::new(bruhs_peel::open_snapshot(&copy).unwrap(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("board-progress", Input::Open(0)));
    assert!(
        matches!(&ui.node("task-detail-title").unwrap().control,Control::Field{value,..} if value=="Release 🍊")
    );
}

#[test]
fn agenda_import_rejects_ambiguous_checkout_paths_and_ids() {
    for second in [
        json!({"path":"/a","project_id":"b"}),
        json!({"path":"/b","project_id":"a"}),
    ] {
        let dir = bruhs_os::temp::tempdir().unwrap();
        let source = dir.path().join("in");
        let copy = dir.path().join("out");
        let data = json!({"threads":[{"id":"t","title":"Hello","project_name":"","messages":[]}],"project_list":{"entries":[{"path":"/a","project_id":"a"},second]}});
        fs::write(&source, data.to_string()).unwrap();
        assert!(
            matches!(bruhs_peel::open_workspace_copy(&source,&copy),Err(e) if e.kind()==std::io::ErrorKind::InvalidData)
        );
        assert!(!copy.exists());
    }
}

#[test]
fn agenda_task_planning_preserves_links_edits_dependencies_and_repeats() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let data = json!({
        "threads":[{"id":"t","title":"Hello","project_name":"","messages":[]}],
        "work_items":[
            {"id":"a","title":"Review","status":"todo","priority":"high","due_date":"2028-02-29","updated_at":"now",
            "planning":{"dependency_ids":["gone","b"],"time_block_event_ids":["event"],"future":{"extra":42}}},
            {"id":"b","title":"Design","status":"done","priority":"low","updated_at":"now"},
            {"id":"c","title":"Tests","status":"todo","priority":"low","updated_at":"now"}
        ]
    });
    fs::write(&source, data.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-list", Input::Open(0)));
    for label in [
        "No estimate",
        "15 minutes",
        "30 minutes",
        "45 minutes",
        "60 minutes",
        "90 minutes",
        "120 minutes",
        "240 minutes",
        "No estimate",
    ] {
        assert_eq!(
            ui.node("task-estimate")
                .expect("estimate control")
                .control
                .name(),
            label
        );
        assert!(ui.input("task-estimate", Input::Activate));
    }
    for label in [
        "Does not repeat",
        "Daily",
        "Weekdays",
        "Weekly",
        "Monthly",
        "Does not repeat",
    ] {
        assert_eq!(ui.node("task-repeat").unwrap().control.name(), label);
        assert!(ui.input("task-repeat", Input::Activate));
    }
    assert!(ui.input("task-cycle", Input::Edit("Release 🍊".into())));
    assert!(ui.input("task-dependencies", Input::Activate));
    assert!(!ui.input("task-add-dependency", Input::Open(0)));
    let Control::List { rows, .. } = &ui.node("task-remove-dependency").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].label.as_ref(), "Missing task");
    assert!(ui.input("task-remove-dependency", Input::Open(0)));
    assert_eq!(ui.take_focus(), Some("task-dependencies"));
    ui.resize(390., 740.);
    assert!(ui.input("task-planning", Input::Activate));
    assert!(ui.input("task-waiting-on", Input::Edit("Review".into())));
    assert!(ui.input("task-dependencies", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.node("task-waiting-on").is_some());
    for id in [1, 2, 2] {
        assert!(ui.input("task-dependencies", Input::Activate));
        assert!(ui.input("task-add-dependency", Input::Open(id)));
    }
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-planning"));
    assert!(ui.input("task-planning", Input::Activate));
    ui.resize(1280., 900.);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-estimate"));
    assert!(ui.input("task-dependencies", Input::Activate));
    ui.resize(390., 740.);
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-planning"));
    assert!(ui.input("task-done", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    let tasks = saved["work_items"].as_array().unwrap();
    assert_eq!(tasks.len(), 4);
    let plan = &tasks[0]["planning"];
    assert_eq!(plan["dependency_ids"], json!(["b", "c"]));
    assert_eq!(plan["time_block_event_ids"], json!(["event"]));
    assert_eq!(plan["estimate_minutes"], 15);
    assert_eq!(plan["recurrence"], "daily");
    assert_eq!(plan["cycle"], "Release 🍊");
    assert_eq!(plan["waiting_on"], "Review");
    assert_eq!(plan["future"]["extra"], 42);
    assert_eq!(tasks[3]["due_date"], "2028-03-01");
    assert_eq!(
        tasks[3]["planning"]["dependency_ids"],
        plan["dependency_ids"]
    );
    assert_eq!(tasks[3]["planning"]["time_block_event_ids"], json!([]));
    assert_eq!(tasks[1], data["work_items"][1]);
    assert_eq!(tasks[2], data["work_items"][2]);
    assert_eq!(fs::read_to_string(&source).unwrap(), data.to_string());
}

#[test]
fn agenda_due_calendar_chooses_leap_day_and_restores_the_right_editor() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Ship".into())));
    assert!(ui.input("task-due", Input::Edit("2027-12-31".into())));
    assert!(ui.input("task-due-picker", Input::Activate));
    assert_eq!(ui.node("month").unwrap().control.name(), "December 2027");
    assert!(ui.input("next-month", Input::Activate));
    assert!(ui.input("next-month", Input::Activate));
    ui.resize(390., 740.);
    assert_eq!(ui.node("month").unwrap().control.name(), "February 2028");
    assert!(ui.node("day-30").is_none());
    assert!(ui.input("day-29", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-due-picker"));
    assert!(
        matches!(&ui.node("task-due").unwrap().control, Control::Field { value,.. } if value=="2028-02-29")
    );
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    ui.resize(1280., 900.);
    let trigger = ui.node("task-detail-due-picker").unwrap().bounds;
    assert!(ui.input("task-detail-due-picker", Input::Activate));
    let popover = ui.dialog_bounds().unwrap();
    assert!(
        popover.x <= trigger.x && trigger.x < popover.x + popover.width,
        "calendar detached from its field: {trigger:?} vs {popover:?}"
    );
    assert!(popover.y >= trigger.y + trigger.height && popover.y + popover.height <= 900.);
    assert!(matches!(
        peel::App::dialog_backdrop(ui.model()),
        Some((_, 0))
    ));
    ui.resize(390., 740.);
    let compact = ui.dialog_bounds().unwrap();
    assert!(compact.x >= 0. && compact.x + compact.width <= 390.);
    assert!(compact.y >= 0. && compact.y + compact.height <= 740.);
    assert_eq!(ui.node("month").unwrap().control.name(), "February 2028");
    assert!(ui.input("previous-month", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("task-detail-due-picker"));
    assert!(
        matches!(&ui.node("task-detail-due").unwrap().control, Control::Field { value,.. } if value=="2028-02-29")
    );
    assert!(ui.input("task-detail-due-picker", Input::Activate));
    assert!(ui.input("next-month", Input::Activate));
    assert!(ui.input("day-1", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-detail-due-picker"));
    assert!(
        matches!(&ui.node("task-detail-due").unwrap().control, Control::Field { value,.. } if value=="2028-03-01")
    );
}

#[test]
fn agenda_sidebar_counts_ignore_search_and_follow_live_edits() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert_eq!(sidebar_name(&ui, "task-all"), "All tasks");
    for title in ["Alpha", "Beta"] {
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit(title.into())));
        assert!(ui.input("task-due", Input::Edit("2000-01-01".into())));
        assert!(ui.input("task-create", Input::Activate));
    }
    assert!(ui.input("task-search", Input::Edit("Alpha".into())));
    assert_eq!(sidebar_name(&ui, "task-all"), "All tasks, 2");
    assert_eq!(sidebar_name(&ui, "task-overdue"), "Overdue, 2");
    assert!(ui.input("task-list", Input::Open(0)));
    assert!(ui.input("task-waiting-on", Input::Edit("Review".into())));
    assert_eq!(sidebar_name(&ui, "task-waiting"), "Waiting on, 1");
    assert!(ui.input("task-waiting-on", Input::Edit("Someone else".into())));
    assert_eq!(sidebar_name(&ui, "task-waiting"), "Waiting on, 1");
    assert!(ui.input("task-waiting-on", Input::Edit(" ".into())));
    assert_eq!(sidebar_name(&ui, "task-waiting"), "Waiting on");
    assert!(ui.input("task-waiting-on", Input::Edit("Team".into())));
    assert!(ui.input("task-detail-due", Input::Edit(String::new())));
    assert_eq!(sidebar_name(&ui, "task-overdue"), "Overdue, 1");
    assert!(ui.input("task-done", Input::Activate));
    assert_eq!(sidebar_name(&ui, "task-all"), "All tasks, 1");
    assert_eq!(sidebar_name(&ui, "task-waiting"), "Waiting on");
}

#[test]
fn agenda_task_board_drag_to_empty_column_preserves_details_and_recurrence() {
    use peel::RowPointer::*;
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let original = json!({"threads":[{"id":"t","title":"A","project_name":"","messages":[]}],
        "work_items":[
            {"id":"a","title":"Review","priority":"low","updated_at":"now","status":"todo",
             "due_date":"2028-01-01","planning":{"recurrence":"daily"}},
            {"id":"b","title":"Leave open","priority":"low","updated_at":"now","status":"backlog"}
        ], "task_view_mode":"board"})
    .to_string();
    fs::write(&source, &original).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("board-backlog", Input::Open(1)));
    for (width, from, to) in [
        (1280., "board-todo", "board-progress-title"),
        (720., "board-progress", "empty-done"),
    ] {
        ui.resize(width, 1000.);
        let a = ui.node(from).unwrap().bounds;
        let b = ui.node(to).unwrap().bounds;
        let revision = ui.revision();
        assert!(ui.row_pointer(Press(from, 0, a.x + 40., a.y + 8.)));
        assert!(ui.row_pointer(Move(b.x + 10., b.y + 10.)));
        let preview = ui.row_preview().unwrap();
        assert_eq!(preview.item.label.as_ref(), "Review");
        assert_eq!(preview.item.leading.as_deref(), Some("▼"));
        let (key, area) = ui.row_drop_target().unwrap();
        assert!(area.contains(b.x + 10., b.y + 10.));
        let fill = ui
            .backgrounds()
            .iter()
            .find(|p| p.drop_list == Some(key))
            .unwrap();
        let layers: Vec<_> = fill.layers().collect();
        assert_eq!(layers.len(), 2);
        assert_eq!(Some(layers[0].color), preview.accent);
        assert_eq!(layers[1].bounds.width, area.width - 4.);
        assert_eq!(ui.revision(), revision);
        assert!(ui.row_pointer(Release(b.x + 10., b.y + 10.)));
        assert!(ui.row_preview().is_none());
        assert!(ui.backgrounds().iter().all(|p| p.layers().count() == 1));
        assert!(ui.revision() > revision);
        assert_eq!(ui.node("board-backlog").unwrap().selected, Some(1));
        assert!(ui.node("task-body").is_some());
    }
    assert!(ui.input("board-done", Input::Open(0)));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(&copy).unwrap()).unwrap();
    let tasks = saved["work_items"].as_array().unwrap();
    assert_eq!(tasks.len(), 2);
    assert_eq!(tasks[0]["status"], "done");
    assert_eq!(tasks[0]["planning"]["recurrence"], "daily");
    assert_eq!(tasks[1]["status"], "backlog");
    assert_eq!(fs::read_to_string(source).unwrap(), original);
}

#[test]
fn meetings_folders_filter_notes_and_keep_recording_metadata_after_refiling() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let original = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "meeting_notes":[
            {"id":"other","title":"Private","body":"unfiled","created_at":1,"updated_at":2},
            {"id":"same","title":"Plan","body":"remember","created_at":1,"updated_at":2}
        ],
        "meeting_folders":[
            {"id":"design","name":"Design","future":42,"items":[{"kind":"meeting","id":"same","keep":11},{"kind":"note","id":"same"}]},
            {"id":"launch","name":"Launch"}]
    });
    fs::write(&source, original.to_string()).unwrap();
    let mut ui = Session::new(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(
        ui.input("meeting-folders", Input::Activate),
        "missing meeting folder navigation"
    );
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(
        matches!(&ui.node("agenda-title").unwrap().control, Control::Field{value,..} if value=="Plan")
    );
    assert!(ui.input("note-folders", Input::ToggleCheck));
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(ui.input("note-folders", Input::ToggleCheck));
    assert_eq!(ui.node("note-folders").unwrap().selected, Some(0));
    assert!(ui.input("note-folders", Input::Down));
    assert_eq!(ui.node("note-folders").unwrap().selected, Some(1));
    assert!(ui.input("note-folders", Input::ToggleCheck));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.node("agenda-list").is_none());
    assert_eq!(ui.node("meeting-folders").unwrap().selected, Some(0));
    assert!(ui.input("meeting-folders", Input::Down));
    assert_eq!(ui.node("meeting-folders").unwrap().selected, Some(1));
    assert!(ui.input("meeting-folders", Input::Activate));
    assert!(ui.node("agenda-list").is_some());
    assert!(ui.input("meeting-folder-rename", Input::Activate));
    assert!(ui.input("meeting-folder-name", Input::Edit("  Rollout 🍊 ".into())));
    assert!(ui.input("meeting-folder-save", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(saved["meeting_notes"], original["meeting_notes"]);
    let folders = &saved["meeting_folders"];
    assert_eq!(folders[0]["future"], 42);
    assert_eq!(
        folders[0]["items"],
        json!([{"kind":"meeting","id":"same","keep":11}])
    );
    assert_eq!(folders[1]["name"], "Rollout 🍊");
    assert_eq!(folders[1]["items"], json!([{"kind":"note","id":"same"}]));
    assert_eq!(fs::read_to_string(source).unwrap(), original.to_string());
}

#[test]
fn meetings_compact_folder_creation_and_deletion_leave_the_note_and_guard_stale_rows() {
    let mut ui = Session::new(bruhs_peel::sidebar(), 390., 740.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.input("meeting-folder-choose", Input::Activate));
    assert!(ui.input("meeting-folder-new", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-folder-name"));
    assert!(ui.input("meeting-folder-name", Input::Edit("   ".into())));
    assert!(!ui.input("meeting-folder-save", Input::Activate));
    assert!(ui.input("meeting-folder-name", Input::Edit("Work".into())));
    assert!(ui.input("meeting-folder-save", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-folder-choose"));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("A note".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    assert!(ui.node("agenda-list").is_some());
    assert!(ui.input("meeting-folder-choose", Input::Activate));
    assert!(ui.input("meeting-folder-delete", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-folder-cancel"));
    assert!(ui.input("meeting-folder-cancel", Input::Activate));
    assert!(ui.input("meeting-folder-choose", Input::Activate));
    ui.resize(1280., 900.);
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.input("meeting-folder-delete", Input::Activate));
    assert!(ui.input("meeting-folder-confirm", Input::Activate));
    assert!(ui.node("meeting-folders").is_none());
    assert!(ui.node("agenda-list").is_some());
    assert!(ui.input("meeting-folder-new", Input::Activate));
    assert!(ui.input("meeting-folder-name", Input::Edit("Second".into())));
    assert!(ui.input("meeting-folder-save", Input::Activate));
    assert!(!ui.input("meeting-folders", Input::Open(0)));
    assert!(ui.node("agenda-list").is_none());
    assert!(ui.input("meeting-notes", Input::Activate));
    assert!(ui.input("agenda-list", Input::Activate));
    assert!(
        matches!(&ui.node("agenda-title").unwrap().control, Control::Field{value,..} if value=="A note")
    );
}

#[test]
fn meetings_unknown_folder_links_do_not_block_chat_or_rewrite_foreign_records() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("copy");
    let original = json!({
        "threads":[{"id":"a","title":"A","project_name":"","messages":[]}],
        "meeting_folders":[{"id":"folder","name":"Research","items":[{"kind":"future","id":"unknown"}]}]
    });
    fs::write(&source, original.to_string()).unwrap();
    let app = bruhs_peel::open_workspace_copy(&source, &copy)
        .expect("newer folder data must not block the workspace");
    let mut ui = Session::new(app, 1280., 900.);
    assert!(ui.node("draft").is_some());
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(2)));
    assert!(ui.input("agenda-meetings", Input::Activate));
    assert!(ui.node("meeting-folder-unavailable").is_some());
    assert!(!ui.input("meeting-folder-new", Input::Activate));
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(ui.input("agenda-title", Input::Edit("New".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    drop(ui);
    let saved: Value = serde_json::from_slice(&fs::read(copy).unwrap()).unwrap();
    assert_eq!(saved["meeting_folders"], original["meeting_folders"]);
    assert_eq!(saved["meeting_notes"][0]["title"], "New");
}

fn meetings_desktop(path: &std::path::Path) -> Session<impl peel::App> {
    use bruhs_peel::chat::{desktop_with_files, DesktopServices, FileStore};
    let files = FileStore::new(|_, _| unreachable!(), |_| false);
    let model = desktop_with_files(
        None,
        path.parent(),
        "codex/fixture".into(),
        |_| unreachable!(),
        None,
        DesktopServices::from(files).with_desktop_history(path.to_owned()),
        |_| unreachable!(),
    )
    .expect("open disposable desktop workspace");
    let mut ui = Session::new(model, 1220., 780.);
    ui.take_requests();
    assert!(ui.input("draft", Input::Edit("unfinished 🍊".into())));
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(3)));
    ui.take_requests();
    ui
}

fn finish_meetings_read(ui: &mut Session<impl peel::App>) {
    let mut jobs = ui.take_requests();
    assert_eq!(jobs.len(), 1);
    assert!(ui.complete(
        jobs.pop()
            .expect("one read")
            .run()
            .expect("current request")
    ));
}

#[test]
fn meetings_history_follows_recent_actions_to_the_right_person() {
    use bruhs_models::{EpochMs, ObservationKind, PersonObservation, PersonProfile};
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    let now = EpochMs::now().as_millis();
    let mut person = PersonProfile::new("Riley");
    for (kind, age, text) in [
        (ObservationKind::ActionItemOwner, 15, "Too old"),
        (ObservationKind::Topic, 1, "Unrelated"),
        (ObservationKind::ActionItemOwner, 2, "Send report"),
        (ObservationKind::ActionItemOwner, 1, "Book room"),
    ] {
        person.observations.push(PersonObservation {
            at_meeting_id: "orchard".into(),
            kind,
            text: text.into(),
            created_at: now - age * 86_400_000,
        });
    }
    let bytes = serde_json::to_vec(
        &json!({"people_cache":{"records":[PersonProfile::new("Morgan"),person]}}),
    )
    .unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = meetings_desktop(&path);
    assert!(
        ui.input("meeting-follow-ups", Input::Activate),
        "missing meeting follow ups"
    );
    finish_meetings_read(&mut ui);
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
    assert_eq!(rows.items()[0].label.as_ref(), "Riley");
    assert_eq!(rows.items()[0].detail.as_deref(), Some("Book room"));
    assert_eq!(rows.items()[1].detail.as_deref(), Some("Send report"));
    ui.resize(390., 640.);
    assert!(ui.input("meeting-history", Input::Down));
    assert!(ui.input("meeting-history", Input::Activate));
    finish_meetings_read(&mut ui);
    assert_eq!(ui.take_focus(), Some("people-profile"));
    let Control::Document { text, .. } = &ui.node("people-profile").unwrap().control else {
        panic!()
    };
    assert!(text.text().contains("Riley"));
    assert!(ui.input("library-chat", Input::Activate));
    assert_eq!(ui.take_focus(), Some("draft"));
    let Control::Editor { value, .. } = &ui.node("draft").unwrap().control else {
        panic!()
    };
    assert_eq!(value.as_str(), "unfinished 🍊");
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

fn saved_meeting(id: &str, title: &str, age: i64) -> Value {
    let mut m = bruhs_models::Meeting::new(
        title,
        bruhs_models::EpochMs::new(bruhs_models::EpochMs::now().as_millis() - age * 86_400_000)
            .expect("valid meeting time")
            .as_f64(),
    );
    m.id = id.to_owned();
    m.audio_path = Some("/private/hidden-audio".into());
    let mut data = json!(m);
    data["summary"] = json!({
        "tldr":format!("Overview for {id}"),
        "decisions":[format!("Decision for {id}")],
        "action_items":[{"text":"Make a plan","due_hint":"by Friday"}],
        "topics":[{"title":"The plan", "bullets":["Next step"]}]
    });
    data
}

#[test]
fn meetings_history_decisions_open_the_saved_summary_and_return_to_the_list() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    let data = json!({"meeting_cache":{"records":{
        "a":saved_meeting("a","Duplicate", 2),
        "b":saved_meeting("b","Duplicate", 0),
        "c":saved_meeting("c","Archive", 15)},
        "transcripts":{"b":[{"text":"sensitive text"}]}
    }});
    let bytes = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &bytes).unwrap();
    let mut ui = meetings_desktop(&path);
    assert!(ui.input("meeting-notes", Input::Activate));
    assert!(ui.input("agenda-search", Input::Edit("retain filter".into())));
    assert!(ui.input("meeting-decisions", Input::Activate));
    finish_meetings_read(&mut ui);
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 2);
    assert_eq!(rows.items()[0].label.as_ref(), "Decision for b");
    assert_eq!(rows.items()[1].label.as_ref(), "Decision for a");
    assert!(ui.input("meeting-history", Input::Down));
    assert!(ui.input("meeting-history", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    ui.resize(360., 620.);
    let Control::Document { text, .. } = &ui.node("meeting-summary").unwrap().control else {
        panic!()
    };
    let text = text.text();
    for needle in [
        "Overview for a",
        "Decision for a",
        "Make a plan",
        "by Friday",
        "Next step",
    ] {
        assert!(text.contains(needle), "{text}");
    }
    for needle in ["sensitive text", "hidden-audio", "Decision for b"] {
        assert!(!text.contains(needle));
    }
    assert!(ui.input("meeting-summary", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("meeting-history"));
    assert!(ui.input("meeting-all", Input::Activate));
    finish_meetings_read(&mut ui);
    let Control::List { rows, .. } = &ui.node("meeting-history").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items().len(), 3);
    assert_eq!(rows.items()[2].label.as_ref(), "Archive");
    assert!(ui.input("meeting-notes", Input::Activate));
    let Control::Field { value, .. } = &ui.node("agenda-search").unwrap().control else {
        panic!()
    };
    assert_eq!(value, "retain filter");
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn meetings_history_cancels_stale_reads_and_does_not_steal_focus() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    fs::write(&path, b"{}").unwrap();
    let mut ui = meetings_desktop(&path);
    assert!(ui.input("meeting-decisions", Input::Activate));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("meeting-follow-ups", Input::Activate));
    assert!(!ui.complete(stale));
    assert!(ui.input("apps", Input::Activate));
    assert_eq!(ui.take_focus(), Some("apps-list"));
    finish_meetings_read(&mut ui);
    assert_eq!(ui.take_focus(), None);
    assert!(ui.input("apps-list", Input::Cancel));
    assert!(ui.node("meeting-history-empty").is_some());
    assert!(ui.input("meeting-history-reload", Input::Activate));
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("agenda-calendar", Input::Activate));
    assert!(!ui.complete(late));
    assert!(ui.node("meeting-history-empty").is_none());
}

#[test]
fn meetings_history_refuses_mismatched_and_duplicate_records_and_reloads() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    let one = saved_meeting("a", "Visit", 1);
    let mut ui = meetings_desktop(&path);
    for records in [
        format!(r#"{{"b":{one}}}"#),
        format!(r#"{{"a":{one},"a":{one}}}"#),
    ] {
        fs::write(
            &path,
            format!(r#"{{"meeting_cache":{{"records":{records}}}}}"#),
        )
        .unwrap();
        assert!(ui.input("meeting-all", Input::Activate));
        finish_meetings_read(&mut ui);
        assert!(ui.node("meeting-history-error").is_some());
        assert_eq!(ui.take_focus(), Some("meeting-history-reload"));
    }
    fs::write(
        &path,
        serde_json::to_vec(&json!({"meeting_cache":{"records":{"a":one}}})).unwrap(),
    )
    .unwrap();
    assert!(ui.input("meeting-history-reload", Input::Activate));
    finish_meetings_read(&mut ui);
    assert_eq!(ui.take_focus(), Some("meeting-history"));
}

#[test]
fn meetings_history_leaves_the_folder_before_creating_a_note() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let path = dir.path().join("saved.json");
    fs::write(&path, b"{}").unwrap();
    let mut ui = meetings_desktop(&path);
    assert!(ui.node("meeting-history-loading").is_some());
    assert!(ui.input("meeting-folder-new", Input::Activate));
    assert!(ui.input("meeting-folder-name", Input::Edit("Private".into())));
    assert!(ui.input("meeting-folder-save", Input::Activate));
    assert!(ui.node("meeting-folder-rename").is_some());
    assert!(ui.input("meeting-decisions", Input::Activate));
    assert!(ui.node("meeting-folder-rename").is_none());
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("agenda-new", Input::Activate));
    assert!(!ui.complete(stale));
    let Control::List { rows, .. } = &ui.node("note-folders").unwrap().control else {
        panic!()
    };
    assert_eq!(rows.items()[0].checked, Some(false));
    assert!(ui.input("agenda-cancel", Input::Activate));
    assert!(ui.node("agenda-search").is_some());
    assert!(ui.node("meeting-history-loading").is_none());
}

fn sidebar_name(ui: &Session<impl peel::App>, key: &str) -> String {
    let control = &ui.node(key).expect("sidebar row").control;
    control
        .accessibility_label()
        .unwrap_or(control.name())
        .to_owned()
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[test]
fn docked_task_panel_scrolls_at_its_natural_height_in_short_windows() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let source = dir.path().join("source");
    let copy = dir.path().join("output");
    let data = json!({
      "threads":[{"id":"t","title":"Hello","project_name":"","messages":[]}],
      "work_items":[{"id":"one","title":"Alpha","status":"todo","priority":"low","updated_at":"now"}]
    });
    fs::write(&source, data.to_string()).unwrap();
    let mut ui = Session::with_scroll_areas(
        bruhs_peel::open_workspace_copy(&source, &copy).unwrap(),
        1280.,
        900.,
    );
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-list", Input::Open(0)));
    let area = |ui: &Session<_>| {
        *ui.scroll_areas()
            .iter()
            .find(|area| area.key == "task-detail-scroll")
            .expect("task panel scroll area")
    };
    let tall = area(&ui);
    assert_eq!(tall.content_height, tall.viewport.height);
    let natural = ui.node("task-dependencies").unwrap().bounds;
    ui.resize(1280., 560.);
    let short = area(&ui);
    assert!(short.viewport.height < short.content_height - 100.);
    assert!(short.content_height <= tall.viewport.height);
    let dependencies = ui.node("task-dependencies").unwrap();
    assert_eq!(dependencies.scroll, Some("task-detail-scroll"));
    assert_eq!(
        dependencies.bounds, natural,
        "short windows keep field sizes"
    );
    assert!(dependencies.bounds.y + dependencies.bounds.height <= short.content_height);
    let delete = ui.node("task-delete").unwrap();
    assert_eq!(
        delete.scroll, None,
        "the footer stays outside the scroll area"
    );
    assert!(delete.bounds.y + delete.bounds.height <= 560.);
    assert!(ui.node("task-planning").is_none(), "planning stays inline");
    let trigger = ui.node("task-detail-due-picker").unwrap().bounds;
    ui.set_scroll_offset("task-detail-scroll", 260.);
    assert!(ui.input("task-detail-due-picker", Input::Activate));
    let dialog = ui.dialog_bounds().expect("date picker");
    let top = short.viewport.y + trigger.y - 260.;
    let field_bottom = top + (trigger.height - 32.) / 2. + 32.;
    assert_eq!(
        dialog.y,
        field_bottom + 4.,
        "the picker opens below the scrolled field"
    );
}
