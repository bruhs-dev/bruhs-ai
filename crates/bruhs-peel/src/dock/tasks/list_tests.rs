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
    let list = ui.node("task-list").unwrap().bounds;
    let due = ui.node("task-column-due").expect("a heading").bounds;
    assert!((list.x + list.width - 420.).abs() < 1., "{list:?}");
    assert!(due.y + due.height <= list.y, "{due:?} {list:?}");
}

#[cfg(target_os = "macos")]
#[test]
fn narrow_task_search_keeps_a_gap_under_the_toolbar() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 800., 700.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    for width in [420., 700., 740.] {
        ui.resize(width, 700.);
        let pane = if width < 640. { 0. } else { 248. };
        let search = ui.node("task-search").expect("search").bounds;
        assert!(
            search.y >= 44. + 6. && search.x >= pane + 16.,
            "search touches the toolbar at {width}: {search:?}"
        );
        let heading = ui.node("task-column-title").expect("a heading").bounds;
        assert!(search.y + search.height <= heading.y, "{heading:?}");
    }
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
fn task_status_buttons_fit_their_tracked_labels() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    let widths = [
        "task-backlog",
        "task-todo",
        "task-progress",
        "task-done",
        "task-cancel",
    ]
    .map(|key| ui.node(key).expect("a status button").bounds.width);
    assert_eq!(widths, [94., 72., 125., 67., 99.]);
    let repeat = ui.node("task-repeat").expect("the repeat button").bounds;
    assert_eq!(repeat.width, 134., "Does not repeat is cut short");
}

#[test]
fn fields_in_tasks_and_settings_use_the_desktop_text_inset() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    let inset = |ui: &Session<Sidebar>, key: &'static str| {
        let Control::Field {
            style: Some(style), ..
        } = &ui.node(key).expect(key).control
        else {
            panic!("{key} is not a styled field")
        };
        f32::from(style.text_padding.expect(key).0)
    };
    let desktop = bruhs_ui::tokens::FIELD_PADDING_X_PX;
    for key in ["task-detail-title", "task-cycle", "task-waiting-on"] {
        assert_eq!(inset(&ui, key), desktop, "{key} text is misplaced");
    }
    let settings = peel::Shortcut::character(',', false, false);
    assert!(ui.shortcut(settings, None));
    assert!(ui.input("settings-keyboard", Input::Activate));
    assert_eq!(inset(&ui, "keyboard-search"), desktop);
}

#[cfg(target_os = "macos")]
#[test]
fn task_section_headings_are_centered_in_their_rows() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    assert!(ui.input("task-new", Input::Activate));
    assert!(ui.input("task-title", Input::Edit("Review".into())));
    assert!(ui.input("task-create", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    for (key, line) in [("task-planning-label", 18.), ("task-projects-heading", 32.)] {
        let node = ui.node(key).expect("a section heading");
        let Control::Label {
            style: Some(style), ..
        } = &node.control
        else {
            panic!("expected a styled heading")
        };
        assert_eq!(style.line_height, Some(line), "{key}");
        assert_eq!(node.bounds.height, line, "{key}");
    }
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

#[cfg(target_os = "macos")]
const LONG_TITLE: &str =
    "Compare the imported irrigation schedule with last season's notes and write down what changed";

#[cfg(target_os = "macos")]
fn mac_board(width: f64) -> Session<Sidebar> {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    for title in ["Review", LONG_TITLE] {
        assert!(ui.input("task-new", Input::Activate));
        assert!(ui.input("task-title", Input::Edit(title.into())));
        assert!(ui.input("task-create", Input::Activate));
    }
    assert!(ui.input("task-mode-board", Input::Activate));
    ui.resize(width, 900.);
    ui
}

#[cfg(target_os = "macos")]
#[test]
fn mac_board_columns_widen_for_long_titles_and_keep_one_width() {
    for width in [800., 1280.] {
        let ui = mac_board(width);
        let widths = COLUMN_KEYS
            .iter()
            .filter_map(|key| ui.node(key))
            .map(|node| node.bounds.width)
            .collect::<Vec<_>>();
        assert!(!widths.is_empty());
        assert!(
            widths
                .iter()
                .all(|column| (column - widths[0]).abs() < 1. && (280. ..=400.).contains(column)),
            "columns should follow their titles: {widths:?} at {width}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn mac_board_scrolls_to_the_window_edge() {
    for width in [800., 1280.] {
        let ui = mac_board(width);
        let board = ui
            .scroll_areas()
            .iter()
            .find(|area| area.key == "task-columns")
            .expect("a board that scrolls")
            .viewport;
        assert!(
            (board.x + board.width - width).abs() < 1.,
            "the board should end at the window: {board:?} at {width}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn mac_board_cards_are_only_as_tall_as_their_own_title() {
    let ui = mac_board(1280.);
    let mut heights = COLUMN_KEYS
        .iter()
        .filter_map(|key| ui.node(key))
        .flat_map(|node| {
            let Control::List { rows, .. } = &node.control else {
                panic!("expected cards")
            };
            (0..rows.items().len())
                .map(|index| rows.cell_height_at(index).expect("a card height"))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    heights.sort_unstable();
    assert_eq!(heights.len(), 2);
    assert_eq!(
        heights[1] - heights[0],
        18,
        "only the long title needs a second line: {heights:?}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn compact_mac_task_search_sits_in_the_toolbar_when_it_fits() {
    let mut ui = mac_board(800.);
    let search = ui.node("task-search").unwrap().bounds;
    let create = ui.node("task-new").unwrap().bounds;
    assert!(
        search.y < create.y + create.height,
        "search should share the toolbar: {search:?} {create:?}"
    );
    for step in 0..60 {
        let width = 420. + f64::from(step) * 10.;
        ui.resize(width, 700.);
        let search = ui.node("task-search").unwrap().bounds;
        let create = ui.node("task-new").unwrap().bounds;
        let title = ui.node("tasks-heading").unwrap().bounds;
        if search.y < create.y + create.height && search.width < 148. {
            assert!(search.width >= 120., "{search:?} at {width}");
            assert!(title.width >= 9. * 9.3, "{title:?} at {width}");
            assert!(title.x + title.width <= search.x, "{title:?} {search:?}");
        }
    }
    ui.resize(420., 700.);
    let search = ui.node("task-search").unwrap().bounds;
    let create = ui.node("task-new").unwrap().bounds;
    assert!(
        search.y >= create.y + create.height,
        "{search:?} {create:?}"
    );
}

#[test]
fn board_card_titles_take_the_desktop_line_at_the_top_of_the_card() {
    struct Card(peel::Rows);
    impl App for Card {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, appearance::theme()).expect("a drawn card")
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    const LINE: f64 = 18.;
    const INSET: f64 = 13.;
    let long = "Compare every Settings page with the desktop";
    for (title, width, lines) in [("Review", 140, 1.), (long, 140, 2.), (long, 380, 1.)] {
        for due in [None, Some("2026-12-24")] {
            let mut item = Item::new(1, title);
            if let Some(due) = due {
                item = item.detail(due);
            }
            let day = Date::new(2026, 12, 21).unwrap();
            let rows = cards::column_rows(vec![item], width, day);
            let height = f64::from(rows.cell_height_at(0).expect("a measured card"));
            let ui = Session::new(Card(rows), f64::from(width) + 45., height);
            let node = ui.node("title").unwrap();
            let Control::Label {
                style: Some(style), ..
            } = &node.control
            else {
                panic!("expected a styled title")
            };
            let case = format!("{title} at {width} due {due:?}");
            assert_eq!(style.line_height, Some(LINE), "board title line: {case}");
            assert_eq!(style.wrap_label, lines > 1., "{case}");
            assert_eq!(node.control.name(), title);
            assert_eq!(node.bounds.y, INSET, "{case}");
            assert!(node.bounds.height >= lines * LINE, "{case}");
            assert!(node.bounds.y + node.bounds.height <= height, "{case}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn mac_task_text_is_centered_on_the_desktop_line() {
    let line = |ui: &Session<Sidebar>, key| match &ui.node(key).unwrap().control {
        Control::Label {
            style: Some(style), ..
        } => style.line_height,
        _ => panic!("expected a styled label for {key}"),
    };
    let row = row(Item::new(1, "Review").detail("2026-12-24"));
    for key in ["title", "due"] {
        let node = row.node(key).unwrap();
        let Control::Label {
            style: Some(style), ..
        } = &node.control
        else {
            panic!("expected a styled {key}")
        };
        let middle = node.bounds.y + node.bounds.height / 2.;
        assert_eq!((style.line_height, middle), (Some(18.), 17.), "{key} line");
    }
    let mut ui = mac_board(1280.);
    assert_eq!(line(&ui, HEADINGS[0]), Some(18.), "board heading line");
    assert!(ui.input("task-mode-list", Input::Activate));
    assert!(ui.input("task-list", Input::Open(0)));
    assert_eq!(
        line(&ui, "task-detail-title-label"),
        Some(20.),
        "field line"
    );
    assert!(ui.input("task-delete", Input::Activate));
    assert_eq!(line(&ui, "remove-prompt"), Some(22.), "delete prompt line");
}

#[cfg(target_os = "macos")]
#[test]
fn board_due_dates_start_under_the_priority_bars() {
    struct Card(peel::Rows);
    impl App for Card {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, appearance::theme()).expect("a drawn card")
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    const LABEL_TEXT_INSET: f64 = 2.;
    let day = Date::new(2026, 12, 21).unwrap();
    let item = Item::new(1, "Review").detail("2026-12-24");
    let ui = Session::new(Card(cards::column_rows(vec![item], 140, day)), 185., 80.);
    let bars = ui
        .backgrounds()
        .iter()
        .filter(|fill| fill.bounds.width == 2.)
        .map(|fill| fill.bounds.x)
        .fold(f64::INFINITY, f64::min);
    let due = ui.node("due").unwrap().bounds.x;
    assert_eq!(due + LABEL_TEXT_INSET, bars, "due date edge");
}

#[cfg(target_os = "macos")]
#[test]
fn the_new_task_button_draws_the_plus_and_keeps_its_words() {
    let mut ui = Session::with_scroll_areas(Sidebar::fixture(), 1280., 900.);
    assert!(ui.input("apps", Input::Activate));
    assert!(ui.input("apps-list", Input::Open(1)));
    let Control::Button {
        title,
        style: Some(style),
        ..
    } = &ui.node("task-new").unwrap().control
    else {
        panic!("expected the new task button")
    };
    assert_eq!(title, "New task", "new task words");
    assert_eq!((style.svg_size, style.icon_only), (Some(12), false));
}
