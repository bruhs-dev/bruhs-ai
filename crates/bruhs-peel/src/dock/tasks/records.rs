use super::*;
use crate::dock::agenda::Edit as AgendaEdit;
use bruhs_models::MeetingNote;
use peel::{App, Control, Input, Session};

struct Visit(Sidebar, fn(&mut Sidebar, &mut Context<Action>));

impl App for Visit {
    type Action = Action;

    fn start(&mut self, cx: &mut Context<Action>) {
        (self.1)(&mut self.0, cx);
    }
    fn prepare_view(&mut self, bounds: Rect) {
        self.0.prepare_view(bounds);
    }
    fn view(&self) -> View<Action> {
        self.0.view()
    }
    fn view_for(&self, bounds: Rect) -> View<Action> {
        self.0.view_for(bounds)
    }
    fn dialog(&self, bounds: Rect) -> Option<Dialog<Action>> {
        self.0.dialog(bounds)
    }
    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        self.0.update(action, cx);
    }
}

fn task(id: &str) -> Arc<Task> {
    Arc::new(Task {
        id: id.into(),
        title: "Review".into(),
        description: Some(format!("Task {id}")),
        project_id: None,
        status: Status::Done.as_str().into(),
        priority: Priority::None.as_str().into(),
        due_date: None,
        planning: Default::default(),
        source: None,
        updated_at: EpochMs::now(),
    })
}

fn visit(follow: fn(&mut Sidebar, &mut Context<Action>)) -> Session<Visit> {
    let mut app = Sidebar::fixture();
    app.dock.page = Page::Boards;
    app.dock.agenda.notes = Arc::new(
        ["one", "two"]
            .map(|id| {
                let mut note = MeetingNote::new("Review".into(), format!("Note {id}"), 1).unwrap();
                note.id = id.into();
                note
            })
            .into(),
    );
    app.dock.board.items = Arc::new(vec![task("one"), task("two")]);
    app.dock.board.set_mode(TaskViewMode::Board);
    Session::new(Visit(app, follow), 1120., 720.)
}

fn text(ui: &Session<Visit>, key: Key) -> &str {
    match &ui.node(key).unwrap().control {
        Control::Editor { value, .. } | Control::Field { value, .. } => value,
        _ => panic!("expected editable text"),
    }
}

#[test]
fn task_link_reveals_a_hidden_done_card_by_id_and_focuses_its_details() {
    let mut ui = visit(|app, cx| {
        let board = &mut app.dock.board;
        board.filter = "never matches".into();
        board.hide_done = true;
        board.view = Filter::Waiting;
        board.refresh();
        assert!(board.rows.items().is_empty());
        app.open_task_record("two", cx).unwrap();
    });
    assert_eq!(ui.take_focus(), Some("task-detail-title"));
    assert_eq!(text(&ui, "task-body"), "Task two");
    assert_eq!(
        ui.node("board-done").unwrap().selected,
        ui.model().0.dock.board.selected
    );
    ui.resize(390., 500.);
    assert_eq!(text(&ui, "task-body"), "Task two");
    assert!(ui.input("task-detail-title", Input::Edit("Updated".into())));
    let board = &ui.model().0.dock.board;
    assert_eq!(board.items[0].title, "Review");
    assert_eq!(board.items[1].title, "Updated");
    assert_eq!(board.mode(), TaskViewMode::Board);
}

#[test]
fn meeting_link_opens_the_exact_saved_note_despite_previous_search() {
    let mut ui = visit(|app, cx| {
        app.show_agenda(true, false, cx);
        app.edit_agenda(AgendaEdit::Search("never matches".into()), cx);
        app.dock.page = Page::Boards;
        app.open_meeting_record("two", cx).unwrap();
    });
    assert_eq!(ui.take_focus(), Some("agenda-title"));
    assert_eq!(text(&ui, "agenda-body"), "Note two");
    assert!(ui.input("agenda-body", Input::Edit("New notes".into())));
    assert!(ui.input("agenda-save", Input::Activate));
    let notes = &ui.model().0.dock.agenda.notes;
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].body, "Note one");
    assert_eq!(notes[1].body, "New notes");
    let Control::List { rows, .. } = &ui.node("agenda-list").unwrap().control else {
        panic!("expected meeting list")
    };
    assert_eq!(rows.items().len(), 2);
}

#[test]
fn invalid_links_preserve_the_page_and_existing_note_draft() {
    let ui = visit(|app, cx| {
        assert!(app.open_meeting_record("missing", cx).is_err());
        assert!(app.open_task_record("missing", cx).is_err());
        Arc::make_mut(&mut app.dock.board.items).push(task("one"));
        assert!(app.open_task_record("one", cx).is_err());
        let notes = Arc::make_mut(&mut app.dock.agenda.notes);
        notes.push(notes[0].clone());
        assert!(app.open_meeting_record("one", cx).is_err());
        assert!(app.dock.page == Page::Boards);
        app.open_meeting_record("two", cx).unwrap();
        app.edit_agenda(AgendaEdit::Body("Local changes".into()), cx);
        assert!(app.open_meeting_record("two", cx).is_err());
        assert!(app.open_task_record("one", cx).is_err());
    });
    assert_eq!(text(&ui, "agenda-body"), "Local changes");
    assert_eq!(ui.model().0.dock.agenda.notes[1].body, "Note two");
}

#[test]
fn task_creation_draft_blocks_both_links() {
    let ui = visit(|app, cx| {
        app.show_tasks(cx);
        app.edit_task(Edit::New(Status::Todo, "task-new"), cx);
        app.edit_task(Edit::Field(form::Field::Title("Not saved".into())), cx);
        assert!(app.open_task_record("one", cx).is_err());
        assert!(app.open_meeting_record("two", cx).is_err());
    });
    assert_eq!(text(&ui, "task-title"), "Not saved");
    assert_eq!(ui.model().0.dock.board.items.len(), 2);
}

#[test]
fn canceled_task_link_opens_even_without_a_board_column() {
    let mut ui = visit(|app, cx| {
        let task = Arc::make_mut(&mut Arc::make_mut(&mut app.dock.board.items)[1]);
        task.status = Status::Canceled.as_str().into();
        app.open_task_record("two", cx).unwrap();
    });
    assert_eq!(ui.take_focus(), Some("task-detail-title"));
    assert_eq!(text(&ui, "task-body"), "Task two");
    assert_eq!(ui.model().0.dock.board.mode(), TaskViewMode::Board);
}

#[cfg(target_os = "macos")]
#[test]
fn task_list_retains_its_columns_when_empty_and_switches_to_board() {
    let mut ui = visit(|app, cx| {
        app.dock.board = Board::default();
        app.dock.board.set_mode(TaskViewMode::List);
        app.show_tasks(cx);
    });
    ui.resize(1280., 900.);
    let title = ui
        .node("task-column-title")
        .expect("missing task list header");
    assert_eq!(title.control.name(), "Title");
    assert!(title.bounds.y > ui.node("tasks-heading").unwrap().bounds.y);
    assert!(title.bounds.y < ui.node("task-empty").unwrap().bounds.y);
    assert!(
        ui.node("task-column-priority").unwrap().bounds.x
            < ui.node("task-column-due").unwrap().bounds.x
    );
    assert!(ui.input("task-mode-board", Input::Activate));
    assert!(ui.node("task-column-title").is_none());
    assert!(ui.input("task-mode-list", Input::Activate));
    assert!(ui.input("task-empty-new", Input::Activate));
    assert!(ui.node("task-title").is_some());
}

#[test]
fn recurring_completion_keeps_the_original_task_editable_outside_the_board() {
    let mut ui = visit(|app, cx| {
        let task = Arc::make_mut(&mut Arc::make_mut(&mut app.dock.board.items)[1]);
        task.status = Status::Todo.as_str().into();
        task.due_date = Some("2026-12-18".into());
        task.planning.recurrence = Some(bruhs_models::RecurrenceRule::Weekdays);
        task.planning.time_block_event_ids.push("keep".into());
        app.open_task_record("two", cx).unwrap();
    });
    assert!(ui.input("task-hide", Input::Activate));
    assert!(ui.input("task-done", Input::Activate));
    assert!(
        ui.node("task-body").is_some(),
        "completing a hidden recurring task lost the original editor"
    );
    assert_eq!(text(&ui, "task-body"), "Task two");
    assert!(ui.node("board-done").is_none());
    assert_eq!(ui.node("board-todo").unwrap().selected, None);
    assert!(ui.input("task-body", Input::Edit("Completed report".into())));
    assert!(ui.input("task-mode-list", Input::Activate));
    assert_eq!(text(&ui, "task-body"), "Completed report");
    let items = &ui.model().0.dock.board.items;
    assert_eq!(items.len(), 3);
    assert_eq!(items[1].description.as_deref(), Some("Completed report"));
    assert_eq!(items[1].planning.time_block_event_ids, ["keep"]);
    assert_ne!(items[2].id, items[1].id);
    assert_eq!(items[2].description.as_deref(), Some("Task two"));
    assert_eq!(items[2].status(), Status::Todo);
    assert_eq!(items[2].due_date.as_deref(), Some("2026-12-21"));
    assert!(items[2].planning.time_block_event_ids.is_empty());
    assert!(ui.input("task-reveal", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-list"));
    assert_eq!(ui.node("task-list").unwrap().selected, Some(1));
    assert!(ui.node("task-reveal").is_none());
}

#[test]
fn filtered_task_survives_neighbor_removal_and_is_closed_by_its_own_deletion() {
    let mut ui = visit(|app, cx| {
        app.open_task_record("two", cx).unwrap();
    });
    assert!(ui.input("task-search", Input::Edit("Task one".into())));
    assert_eq!(text(&ui, "task-body"), "Task two");
    assert!(ui.node("task-reveal").is_some());
    assert!(!ui.input("board-done", Input::Open(1)));
    ui.dispatch(edit(Edit::Drop(1, Status::Todo)));
    assert_eq!(ui.model().0.dock.board.items[1].status(), Status::Done);
    ui.dispatch(edit(Edit::Remove(Remove::Task(0))));
    assert!(ui.input("remove-confirm", Input::Activate));
    assert_eq!(text(&ui, "task-body"), "Task two");
    assert!(ui.input("task-progress", Input::Activate));
    assert!(ui.input("task-reveal", Input::Activate));
    assert_eq!(ui.node("board-progress").unwrap().selected, Some(1));
    assert!(ui.input("task-hide", Input::Activate));
    assert!(ui.input("task-done", Input::Activate));
    assert!(ui.input("task-delete", Input::Activate));
    assert!(ui.input("remove-cancel", Input::Activate));
    assert_eq!(text(&ui, "task-body"), "Task two");
    assert!(ui.input("task-delete", Input::Activate));
    assert!(ui.input("remove-confirm", Input::Activate));
    assert!(ui.node("task-body").is_none());
    assert!(ui.node("task-reveal").is_none());
    assert!(ui.model().0.dock.board.items.is_empty());
    assert_eq!(ui.take_focus(), Some("task-new"));
}

#[test]
fn task_board_reserves_card_width_beside_the_open_editor() {
    let mut ui = visit(|app, cx| {
        let task = Arc::make_mut(&mut Arc::make_mut(&mut app.dock.board.items)[0]);
        task.status = Status::Todo.as_str().into();
        app.open_task_record("two", cx).unwrap();
    });
    ui.resize(1280., 820.);
    let todo = ui.node("board-todo").unwrap().bounds;
    let done = ui.node("board-done").unwrap().bounds;
    assert!(
        todo.width + 16. >= 190. && done.width + 16. >= 190.,
        "the open editor squeezed cards below the task board minimum"
    );
    assert!(done.y >= todo.y + todo.height);
    assert!(ui.input("board-todo", Input::Open(0)));
    assert_eq!(text(&ui, "task-body"), "Task one");
    ui.resize(1640., 820.);
    let todo = ui.node("board-todo").unwrap().bounds;
    let done = ui.node("board-done").unwrap().bounds;
    assert_eq!(todo.y, done.y);
    assert!(done.x >= todo.x + todo.width);
    assert_eq!(ui.node("board-todo").unwrap().selected, Some(0));
}

#[test]
fn task_reveal_brings_a_canceled_task_into_the_short_window_list() {
    let mut ui = visit(|app, cx| app.open_task_record("two", cx).unwrap());
    ui.resize(390., 520.);
    assert!(ui.input("task-cancel", Input::Activate));
    assert!(ui.node("task-list").is_none());
    assert!(ui.input("task-reveal", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-list"));
    assert_eq!(ui.node("task-list").unwrap().selected, Some(1));
    assert!(ui.input("task-list", Input::Open(1)));
    assert_eq!(text(&ui, "task-body"), "Task two");
}

#[test]
fn task_source_meeting_missing_does_not_open_a_same_id_note() {
    let mut ui = visit(|app, cx| {
        let task = Arc::make_mut(&mut Arc::make_mut(&mut app.dock.board.items)[1]);
        task.source = Some(WorkItemSource::Meeting {
            meeting_id: "two".into(),
            title: "Meeting at dawn".into(),
        });
        app.open_task_record("two", cx).unwrap();
    });
    ui.node("task-source-meeting")
        .expect("Saved task detail omitted the meeting that produced it");
    assert!(!ui.input("task-source-meeting", Input::Activate));
    assert_eq!(text(&ui, "task-body"), "Task two");
    ui.resize(390., 500.);
    assert!(ui.node("task-source-meeting").is_some());
    assert!(!ui.input("task-source-meeting", Input::Activate));
}

#[test]
fn task_source_meeting_reveals_only_linked_tasks_and_opens_a_hidden_match() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let bytes = serde_json::to_vec(&serde_json::json!({
        "meeting_cache":{"records":{
            "one":{"id":"one","title":"Workshop","started_at_ms":1,"status":"ended","created_at":1,"updated_at":1},
            "two":{"id":"two","title":"Workshop","started_at_ms":2,"status":"ended","created_at":2,"updated_at":2}
        }}
    })).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    let board = &mut app.dock.board;
    board.items = Arc::new(
        ["one", "two"]
            .map(|id| {
                let mut task = task(id);
                Arc::make_mut(&mut task).source = Some(WorkItemSource::Meeting {
                    meeting_id: id.into(),
                    title: "Old title".into(),
                });
                task
            })
            .into(),
    );
    board.filter = "never matches".into();
    board.hide_done = true;
    board.set_mode(TaskViewMode::Board);
    board.refresh();
    assert!(board.rows.items().is_empty());
    let mut ui = Session::new(
        Visit(app, |app, cx| {
            app.open_saved_meeting("two", None, cx).unwrap();
        }),
        1120.,
        720.,
    );
    let request = ui.take_requests().pop().unwrap();
    assert!(ui.complete(request.run().unwrap()));
    assert_eq!(ui.take_focus(), Some("meeting-summary"));
    let Control::List { rows, .. } = &ui
        .node("meeting-linked-tasks")
        .expect("Meeting summary omitted linked tasks hidden by board filters")
        .control
    else {
        panic!("expected linked tasks");
    };
    assert_eq!(rows.items().len(), 1);
    let key = rows.items()[0].id;
    assert!(ui.input("meeting-linked-tasks", Input::Open(key)));
    assert_eq!(ui.take_focus(), Some("task-detail-title"));
    assert_eq!(text(&ui, "task-body"), "Task two");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn task_source_meeting_rechecks_a_renamed_recording_before_leaving_the_editor() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    let save = |start| {
        let data = serde_json::json!({
            "meeting_cache":{"records":{"two":{"id":"two","title":"New title","started_at_ms":start,"status":"ended","created_at":1,"updated_at":1}}}
        });
        std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    };
    save(1);
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path.clone());
    let mut task = task("two");
    Arc::make_mut(&mut task).source = Some(WorkItemSource::Meeting {
        meeting_id: "two".into(),
        title: "Original title".into(),
    });
    app.dock.board.items = Arc::new(vec![task]);
    let mut ui = Session::new(
        Visit(app, |app, cx| {
            app.open_task_record("two", cx).unwrap();
        }),
        390.,
        540.,
    );
    let link = "task-source-meeting";
    assert!(!ui
        .node(link)
        .expect("Task editor did not resolve the saved recording title")
        .control
        .is_enabled());
    let preview = ui.take_requests().pop().unwrap();
    assert!(ui.complete(preview.run().unwrap()));
    assert_eq!(
        ui.node(link).unwrap().control.accessibility_label(),
        Some("Open source meeting: New title")
    );
    assert!(ui.input("task-body", Input::Edit("Edited here".into())));
    save(2);
    assert!(ui.input(link, Input::Activate));
    let request = ui.take_requests().pop().unwrap();
    assert!(ui.complete(request.run().unwrap()));
    assert!(ui.node("meeting-summary").is_none());
    assert_eq!(ui.take_focus(), Some("task-detail-title"));
    assert_eq!(text(&ui, "task-body"), "Edited here");
    assert!(!ui.node(link).unwrap().control.is_enabled());
    assert_eq!(
        ui.node(link).unwrap().control.accessibility_label(),
        Some("Unavailable: Original title")
    );
    assert!(ui.model().0.dock.board.items[0]
        .source
        .as_ref()
        .unwrap()
        .is_meeting("two"));
}

#[test]
fn task_source_meeting_pages_linked_tasks_and_rejects_a_stale_key() {
    let root = bruhs_os::temp::tempdir().unwrap();
    let path = root.path().join("workspace.json");
    std::fs::write(&path,br#"{"meeting_cache":{"records":{"m":{"id":"m","title":"Workshop","started_at_ms":3,"status":"ended","created_at":1,"updated_at":1}}}}"#).unwrap();
    let mut app = Sidebar::fixture();
    app.dock.library.source = Some(path);
    app.dock.board.items = Arc::new(
        (0..101)
            .map(|i| {
                let mut task = task(&format!("t{i}"));
                Arc::make_mut(&mut task).source = Some(WorkItemSource::Meeting {
                    meeting_id: "m".into(),
                    title: "Workshop".into(),
                });
                task
            })
            .collect(),
    );
    let mut ui = Session::new(
        Visit(app, |app, cx| {
            app.open_saved_meeting("m", None, cx).unwrap()
        }),
        390.,
        540.,
    );
    let request = ui.take_requests().pop().unwrap();
    assert!(ui.complete(request.run().unwrap()));
    ui.node("meeting-tasks-next")
        .expect("Meeting has no next page of linked tasks");
    let rows = |ui: &Session<Visit>| {
        let Control::List { rows, .. } = &ui.node("meeting-linked-tasks").unwrap().control else {
            panic!("task list")
        };
        rows.clone()
    };
    let first = rows(&ui);
    assert_eq!(first.items().len(), 100);
    assert_eq!(first.items()[0].display_text(" "), "Review, Done");
    let old = first.items()[0].id;
    assert!(ui.input("meeting-tasks-next", Input::Activate));
    assert_eq!(ui.take_focus(), Some("meeting-linked-tasks"));
    assert_eq!(rows(&ui).items().len(), 1);
    assert!(!ui.input("meeting-linked-tasks", Input::Open(old)));
    assert!(ui.input("meeting-tasks-previous", Input::Activate));
    assert_eq!(rows(&ui).items().len(), 100);
    assert!(ui.input("meeting-tasks-next", Input::Activate));
    let last = rows(&ui).items()[0].id;
    assert!(ui.input("meeting-linked-tasks", Input::Open(last)));
    assert_eq!(text(&ui, "task-body"), "Task t100");
}

#[cfg(target_os = "macos")]
#[test]
fn task_planning_reveals_and_removes_the_named_dependency_without_losing_scheduled_blocks() {
    let mut ui = visit(|app, cx| {
        let task = Arc::make_mut(&mut Arc::make_mut(&mut app.dock.board.items)[1]);
        task.planning.dependency_ids = vec!["missing".into(), "one".into()];
        task.planning.time_block_event_ids = vec!["a".into(), "b".into()];
        app.open_task_record("two", cx).unwrap();
    });
    ui.resize(1280., 900.);
    assert!(
        ui.node("task-dependency-0").is_some(),
        "Task details must expose removable dependencies beside the picker"
    );
    assert_eq!(
        ui.node("task-dependency-0").unwrap().control.name(),
        "Missing task"
    );
    assert_eq!(
        ui.node("task-dependency-1").unwrap().control.name(),
        "Review"
    );
    let first = ui.node("task-dependency-0").unwrap().bounds;
    let second = ui.node("task-dependency-1").unwrap().bounds;
    assert_eq!(first.y, second.y);
    assert!(first.x + first.width <= second.x);
    assert!(ui.input("task-dependencies", Input::Down));
    assert_eq!(ui.take_focus(), Some("task-dependency-0"));
    assert!(ui.input("task-dependency-0", Input::Right));
    assert_eq!(ui.take_focus(), Some("task-dependency-1"));
    assert!(ui.input("task-dependency-1", Input::Up));
    assert_eq!(ui.take_focus(), Some("task-dependency-0"));
    let blocks = "Scheduled in 2 focus block(s)";
    assert_eq!(ui.node("task-focus-blocks").unwrap().control.name(), blocks);
    let Control::Button { action, .. } = &ui.node("task-dependency-0").unwrap().control else {
        panic!("expected remove button");
    };
    let stale = action.clone();
    assert!(ui.input("task-dependency-0", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-dependencies"));
    ui.dispatch(stale);
    assert_eq!(
        ui.node("task-dependency-0").unwrap().control.name(),
        "Review"
    );
    assert!(ui.node("task-dependency-1").is_none());
    assert_eq!(
        ui.model().0.dock.board.items[1].planning.dependency_ids,
        ["one"]
    );
    ui.resize(390., 570.);
    assert!(ui.input("task-planning", Input::Activate));
    assert_eq!(ui.node("task-focus-blocks").unwrap().control.name(), blocks);
    assert!(ui.input("task-dependency-0", Input::Activate));
    assert_eq!(ui.take_focus(), Some("task-dependencies"));
    assert!(ui.node("task-dependency-0").is_none());
    let plan = &ui.model().0.dock.board.items[1].planning;
    assert!(plan.dependency_ids.is_empty());
    assert_eq!(plan.time_block_event_ids, ["a", "b"]);
}

#[cfg(target_os = "macos")]
#[test]
fn task_planning_ignores_old_remove_rows_and_cross_task_actions() {
    let mut ui = visit(|app, cx| {
        for t in Arc::make_mut(&mut app.dock.board.items) {
            Arc::make_mut(t).planning.dependency_ids = vec!["missing".into(), "retired".into()];
        }
        app.open_task_record("two", cx).unwrap();
    });
    ui.resize(1280., 1100.);
    assert!(ui.node("task-focus-blocks").is_none());
    let Control::Button { action, .. } = &ui.node("task-dependency-0").unwrap().control else {
        panic!("remove button")
    };
    let stale = action.clone();
    assert!(ui.input("task-dependencies", Input::Activate));
    let remove = |ui: &Session<Visit>| {
        let Control::List { rows, activate, .. } =
            &ui.node("task-remove-dependency").unwrap().control
        else {
            panic!("remove menu")
        };
        activate(rows.items()[0].id)
    };
    let action = remove(&ui);
    ui.dispatch(action.clone());
    assert!(ui.input("task-dependencies", Input::Activate));
    ui.dispatch(action);
    assert!(ui.node("task-remove-dependency").is_some());
    assert_eq!(
        ui.model().0.dock.board.items[1].planning.dependency_ids,
        ["retired"]
    );
    assert!(ui.dismiss_dialog());
    assert!(ui.input("board-done", Input::Open(0)));
    assert_eq!(text(&ui, "task-body"), "Task one");
    ui.dispatch(stale);
    assert_eq!(
        ui.model().0.dock.board.items[0].planning.dependency_ids,
        ["missing", "retired"]
    );
}

#[cfg(target_os = "macos")]
#[test]
fn task_planning_can_reach_all_dependencies_and_cancel_the_picker_without_writing() {
    let mut ui = visit(|app, cx| {
        let task = Arc::make_mut(&mut Arc::make_mut(&mut app.dock.board.items)[1]);
        task.planning.dependency_ids = (0..20).map(|i| format!("outside-{i}")).collect();
        app.open_task_record("two", cx).unwrap();
    });
    ui.resize(1280., 1100.);
    let original = ui.model().0.dock.board.items[1].clone();
    assert!(ui.input("task-all-dependencies", Input::Activate));
    let Control::List { rows, .. } = &ui.node("task-add-dependency").unwrap().control else {
        panic!("add menu")
    };
    let placeholder = rows.items()[0].id;
    assert_eq!(rows.items()[0].label.as_ref(), "Add dependency…");
    assert!(ui.input("task-add-dependency", Input::Open(placeholder)));
    assert!(Arc::ptr_eq(&original, &ui.model().0.dock.board.items[1]));
    assert!(ui.input("task-all-dependencies", Input::Activate));
    let Control::List { rows, .. } = &ui.node("task-remove-dependency").unwrap().control else {
        panic!("remove menu")
    };
    assert_eq!(rows.items().len(), 20);
    let key = rows.items()[19].id;
    assert!(ui.input("task-remove-dependency", Input::Open(key)));
    let plan = &ui.model().0.dock.board.items[1].planning;
    assert_eq!(plan.dependency_ids, original.planning.dependency_ids[..19]);
}
