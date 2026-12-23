use super::*;
use bruhs_ui::calendar::Date;
use peel::{App, Control, Input, Session, View};

struct Row(Item);

impl App for Row {
    type Action = ();
    fn view(&self) -> View<()> {
        cards::list_row(
            &self.0,
            appearance::theme(),
            Date::new(2026, 12, 21).unwrap(),
        )
    }
    fn update(&mut self, (): (), _: &mut Context<()>) {}
}

fn row(item: Item) -> Session<Row> {
    Session::new(Row(item), 500., f64::from(cards::ROW_HEIGHT))
}

#[test]
fn tasks_without_a_priority_keep_their_empty_bars() {
    let bars = |ui: &Session<Row>| {
        ui.backgrounds()
            .iter()
            .filter(|fill| fill.bounds.width == 2.)
            .count()
    };
    assert_eq!(bars(&row(Item::new(1, "Plain"))), 4);
    let high = Item::new(1, "High").trailing(Priority::High.label());
    assert_eq!(bars(&row(high)), 4);
}

#[test]
fn completed_tasks_keep_plain_titles_beside_their_check() {
    let ui = row(Item::new(1, "Finished").checked(true));
    let Control::Label {
        style: Some(style), ..
    } = &ui.node("title").unwrap().control
    else {
        panic!("expected a styled title")
    };
    assert!(!style.text.strikethrough);
}

#[test]
#[cfg(target_os = "macos")]
fn compact_mac_windows_open_task_details_beside_the_list() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 800., 700.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    let list = ui.node("task-list").unwrap().bounds;
    let areas = ui.scroll_areas();
    let detail = areas
        .iter()
        .find(|area| area.key == panel::SCROLL)
        .expect("the full detail panel")
        .viewport;
    assert!(list.width >= 140., "{list:?}");
    assert!(detail.x >= list.x + list.width, "{list:?} {detail:?}");
    ui.resize(420., 700.);
    assert!(ui.node("task-detail-title").is_some());
}

#[test]
#[cfg(target_os = "macos")]
fn compact_mac_lists_reach_both_edges_under_their_columns() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 800., 700.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    let list = ui.node("task-list").unwrap().bounds;
    assert!((list.x + list.width - 800.).abs() < 1., "{list:?}");
    for column in [
        "task-column-title",
        "task-column-priority",
        "task-column-due",
    ] {
        let heading = ui.node(column).expect("a column heading").bounds;
        assert!(heading.y + heading.height <= list.y, "{heading:?} {list:?}");
    }
    ui.resize(420., 700.);
    assert!(ui.node("task-column-title").is_none());
}

#[test]
fn the_status_picker_shows_its_icon_beside_a_plain_label() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    let Control::Button {
        title,
        style: Some(style),
        ..
    } = &ui.node("task-detail-status").unwrap().control
    else {
        panic!("expected a styled status picker")
    };
    assert!(style.svg.is_some());
    assert!(
        Status::all().iter().any(|status| *title == status.label()),
        "{title:?}"
    );
}

#[test]
fn an_untouched_task_list_highlights_no_task_until_one_opens() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    let selected = |ui: &Session<Sidebar>| match &ui.node("task-list").unwrap().control {
        Control::List {
            active,
            auto_select,
            ..
        } => (*active, *auto_select),
        _ => panic!("expected the task list"),
    };
    assert_eq!(selected(&ui), (None, false));
    assert!(ui.input("task-list", Input::Down));
    assert!(ui.input("task-list", Input::Activate));
    assert!(ui.node("task-detail-title").is_some());
}

#[cfg(target_os = "macos")]
#[test]
fn a_compact_task_bar_leaves_room_around_open_only() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 800., 700.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    let open_only = ui.node("task-hide").unwrap().bounds;
    let create = ui.node("task-new").unwrap().bounds;
    assert_eq!(open_only.width, 96.);
    assert!(open_only.x + open_only.width <= create.x);
}

#[cfg(target_os = "macos")]
#[test]
fn the_compact_new_task_button_draws_a_small_icon() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 800., 700.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    let Control::Button {
        style: Some(style), ..
    } = &ui.node("task-new").unwrap().control
    else {
        panic!("expected the new task button")
    };
    assert_eq!((style.svg_size, style.icon_only), (Some(12), true));
}

#[cfg(target_os = "macos")]
#[test]
fn mac_task_lists_draw_their_checks_smaller_than_other_lists() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 800., 700.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    let Control::List { rows, .. } = &ui.node("task-list").unwrap().control else {
        panic!("expected the task list")
    };
    let checks = appearance::theme().checks.expect("themed checks");
    assert_ne!(checks.size, 16);
    let small = peel::CheckStyle { size: 16, ..checks };
    assert!(rows.same_snapshot(&rows.clone().with_check_style(small)));
}

#[test]
fn task_planning_fields_show_examples_and_keep_their_names() {
    let mut ui = Session::new(Sidebar::fixture(), 1280., 2400.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    for (key, name, example) in [
        ("task-cycle", "Cycle", "e.g. 2026 W37"),
        ("task-waiting-on", "Waiting on", "Person or condition"),
    ] {
        let control = &ui.node(key).unwrap().control;
        assert_eq!(control.accessibility_label(), Some(name));
        assert_eq!(control.name(), example);
    }
}
