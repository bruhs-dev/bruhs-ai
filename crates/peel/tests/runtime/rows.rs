use peel::*;

#[test]
fn row_identity_is_unique() {
    assert_eq!(
        Rows::new([Item::new(8, "one"), Item::new(8, "two")]).unwrap_err(),
        8
    );
}

#[test]
fn height_lookup_matches_linear_layout_after_measurements() {
    for len in [0_usize, 1, 3, 7, 16, 31, 50] {
        let mut rows = vec![13_u32; len];
        let mut index = Heights::new(rows.iter().copied());
        for pass in 0..=len {
            if pass < len {
                let height = u32::try_from((pass * 17) % 29).unwrap();
                rows[pass] = height;
                index.measure(pass, height, 0, 70, false);
            }
            let mut top = 0;
            for (row, &size) in rows.iter().enumerate() {
                assert_eq!(index.top(row), top);
                for point in top..top + u64::from(size) {
                    assert_eq!(index.at(point), row);
                }
                top += u64::from(size);
            }
            assert_eq!(index.top(len), top);
            assert_eq!(index.at(top), len);
            assert_eq!(index.visible(top, 20), len..len);
        }
    }
}

#[test]
fn estimated_heights_match_dense_layout_after_out_of_order_measurement() {
    for n in [0_usize, 1, 2, 7, 31, 32, 33, 199] {
        for initial in [0, 24, u32::MAX] {
            let mut dense = Heights::new(std::iter::repeat_n(initial, n));
            let mut sparse = Heights::estimated(n, initial);
            assert_eq!(dense.visible(0, 700), sparse.visible(0, 700));
            for i in 0..4 * n {
                let row = (i * 37) % n;
                let h = [0, 17, u32::MAX, initial][i / n];
                let offset = dense.top((i * 13) % n) + 3;
                let follow = i % 5 == 0;
                assert_eq!(
                    dense.measure(row, h, offset, 700, follow),
                    sparse.measure(row, h, offset, 700, follow)
                );
                assert_eq!(dense.top(n), sparse.top(n));
                assert_eq!(dense.top(row), sparse.top(row));
                for y in [offset, 0, dense.top(row), u64::MAX] {
                    assert_eq!(dense.visible(y, 700), sparse.visible(y, 700));
                }
            }
        }
    }
}

#[test]
fn estimated_heights_seek_a_billion_rows_and_preserve_a_distant_anchor() {
    let mut index = Heights::estimated(1_000_000_000, 32);
    let top = 31_999_999_968;
    assert_eq!(index.visible(top, 100), 999_999_999..1_000_000_000);
    assert_eq!(index.measure(1, 0, top + 5, 12, false), top - 27);
    assert_eq!(index.measure(2, 64, top - 27, 12, false), top + 5);
    assert_eq!(index.measure(1, 32, 0, 12, true), top + 52);
    assert_eq!(index.measure(2, 32, 0, 12, true), top + 20);
}

#[test]
fn viewport_clips_partially_visible_rows_and_large_offsets() {
    let heights = Heights::new([12, 16, 40, 60]);
    assert_eq!(heights.visible(12, 16), 1..2);
    assert_eq!(heights.visible(11, 18), 0..3);
    assert_eq!(heights.visible(15, 0), 1..1);
    assert_eq!(heights.visible(27, u64::MAX), 1..4);
}

#[test]
fn late_images_preserve_anchor_and_only_follow_when_requested() {
    let mut heights = Heights::new([50, 100, 200, 40]);
    let at = heights.measure(0, 90, 70, 100, false);
    assert_eq!(at, 110);
    let at = heights.measure(1, 10, at, 100, false);
    assert_eq!(at, 99);
    assert_eq!(heights.measure(3, 60, at, 100, false), 99);
    assert_eq!(heights.measure(3, 80, at, 100, true), 280);
}

#[test]
fn temporary_row_preview_restores_selection_and_respects_direct_navigation() {
    struct Picker(Rows, Option<u64>);
    impl App for Picker {
        type Action = Option<u64>;
        fn view(&self) -> View<Self::Action> {
            list_box("rows", "Pick", self.0.clone(), Some)
                .active_row(0)
                .preview_row(self.1)
        }
        fn update(&mut self, preview: Self::Action, _: &mut Context<Self::Action>) {
            self.1 = preview;
        }
    }
    let rows = Rows::new([Item::new(1, "First"), Item::new(2, "Second")]).unwrap();
    let mut ui = Session::new(Picker(rows, None), 320., 80.);
    let selected = |ui: &Session<Picker>| ui.node("rows").unwrap().selected;
    ui.dispatch(Some(2));
    assert_eq!(selected(&ui), Some(2));
    ui.dispatch(None);
    assert_eq!(selected(&ui), None);
    assert!(ui.input("rows", Input::Select(2)));
    ui.dispatch(Some(1));
    assert_eq!(selected(&ui), Some(1));
    ui.resize(420., 80.);
    ui.dispatch(None);
    assert_eq!(selected(&ui), Some(2));
    ui.dispatch(Some(2));
    assert!(ui.input("rows", Input::Up));
    ui.resize(320., 80.);
    assert_eq!(selected(&ui), Some(1));
    ui.dispatch(None);
    assert_eq!(selected(&ui), Some(1));
}

#[test]
fn selection_in_place_requires_the_same_list_and_does_not_override_keyboard() {
    struct Picker(Rows);
    impl App for Picker {
        type Action = u64;
        fn view(&self) -> View<u64> {
            list_box("rows", "Pick", self.0.clone(), |id| id)
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            if id == 3 {
                self.0 = Rows::new([Item::new(3, "New")]).unwrap();
            }
            cx.select_in_place("rows", id);
        }
    }
    let rows = Rows::new([Item::new(1, "First"), Item::new(2, "Second")]).unwrap();
    let mut ui = Session::new(Picker(rows), 320., 80.);
    let state = |ui: &Session<Picker>| {
        let list = ui.node("rows").unwrap();
        (list.selected, list.preserve_scroll)
    };
    assert_eq!(state(&ui), (Some(1), false));
    ui.dispatch(2);
    assert_eq!(state(&ui), (Some(2), true));
    assert!(ui.input("rows", Input::Up));
    assert_eq!(state(&ui), (Some(1), false));
    ui.dispatch(3);
    assert_eq!(state(&ui), (Some(3), false));
}

#[test]
fn selection_in_place_keeps_scroll_when_rebuilt_rows_keep_the_row_in_place() {
    struct Picker(Rows);
    impl App for Picker {
        type Action = u64;
        fn view(&self) -> View<u64> {
            list_box("rows", "Pick", self.0.clone(), |id| id)
        }
        fn update(&mut self, order: u64, cx: &mut Context<u64>) {
            let items = if order == 0 {
                [
                    Item::new(1, "First, renamed"),
                    Item::new(2, "Second, renamed"),
                ]
            } else {
                [Item::new(2, "Second"), Item::new(1, "First")]
            };
            self.0 = Rows::new(items).unwrap();
            cx.select_in_place("rows", 2);
        }
    }
    let rows = Rows::new([Item::new(1, "First"), Item::new(2, "Second")]).unwrap();
    let mut ui = Session::new(Picker(rows), 320., 80.);
    let state = |ui: &Session<Picker>| {
        let list = ui.node("rows").unwrap();
        (list.selected, list.preserve_scroll)
    };
    ui.dispatch(0);
    assert_eq!(state(&ui), (Some(2), true));
    ui.dispatch(1);
    assert_eq!(state(&ui), (Some(2), false));
}

#[test]
fn initial_selection_survives_remount_but_never_overrides_keyboard_or_context() {
    struct Picker;
    impl App for Picker {
        type Action = u64;
        fn view(&self) -> View<u64> {
            self.view_for(Rect::default())
        }
        fn view_for(&self, bounds: Rect) -> View<u64> {
            if bounds.width < 50. {
                return spacer();
            }
            let rows = Rows::new([
                Item::new(8, "First"),
                Item::new(5, "Second"),
                Item::new(2, "Last"),
            ])
            .unwrap();
            list_box("picker", "Pick", rows, |id| id).initial_selection(if bounds.width > 100. {
                5
            } else {
                999
            })
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            cx.select("picker", id);
        }
    }
    let mut ui = Session::new(Picker, 200., 200.);
    let selected = |ui: &Session<Picker>| ui.node("picker").unwrap().selected;
    assert_eq!(selected(&ui), Some(5));
    assert!(ui.input("picker", Input::Down));
    ui.redraw();
    assert_eq!(selected(&ui), Some(2));
    ui.dispatch(8);
    assert_eq!(selected(&ui), Some(8));
    ui.resize(20., 200.);
    assert!(ui.node("picker").is_none());
    ui.resize(200., 200.);
    assert_eq!(selected(&ui), Some(5));
    ui.resize(20., 200.);
    ui.resize(100., 200.);
    assert_eq!(selected(&ui), Some(8));
}

#[test]
fn list_cell_measurement_is_lazy_shared_and_bound_to_the_template() {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let rows = Rows::new((0..10_000).map(|id| Item::new(id, "Title"))).unwrap();
    let variable = rows.with_variable_cells(
        64,
        |item| {
            CALLS.fetch_add(1, Relaxed);
            if item.id == 0 {
                0
            } else {
                84
            }
        },
        |_, _| panic!("measurement built a view"),
    );
    assert_eq!(CALLS.load(Relaxed), 0);
    let copy = variable.clone();
    for _ in 0..128 {
        assert_eq!(variable.cell_height_at(0), Some(1));
        assert_eq!(copy.cell_height_at(9999), Some(84));
    }
    assert_eq!(CALLS.load(Relaxed), 2);
    let changed = copy.with_variable_cells(64, |_| 29, |_, _| panic!());
    assert_eq!(changed.cell_height_at(9999), Some(29));
    assert_eq!(variable.cell_height_at(9999), Some(84));
}

#[test]
fn mapped_rows_keep_identity_and_template_and_measure_again() {
    let rows = Rows::new((0..4).map(|id| Item::new(id, format!("Row {id}"))))
        .unwrap()
        .with_variable_cells(
            30,
            |item| if item.leading.is_some() { 50 } else { 30 },
            |item, _| label("title", item.label.as_ref()),
        );
    assert_eq!(rows.cell_height_at(2), Some(30));
    let mapped = rows.map_items(|item| match item.id {
        2 => item.clone().leading("Section"),
        _ => item.clone(),
    });
    assert_eq!(
        mapped.items().iter().map(|i| i.id).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    assert_eq!(mapped.position(2), Some(2));
    assert_eq!(mapped.cell_height_at(2), Some(50));
    assert_eq!(mapped.cell_height_at(1), Some(30));
    assert_eq!(
        rows.cell_height_at(2),
        Some(30),
        "the source keeps its heights"
    );
    let theme = Theme {
        dark: false,
        window: Rgb(250, 250, 250),
        surface: Rgb(255, 255, 255),
        selection: Rgb(230, 230, 230),
        checks: None,
        body: TextStyle::default(),
        heading: TextStyle::default(),
        secondary: TextStyle::default(),
    };
    assert!(mapped.cell(2, theme).is_some());
    let banded = mapped
        .clone()
        .with_headers(|item| if item.leading.is_some() { 20 } else { 0 });
    assert_eq!(banded.header_height_at(2), 20);
    assert_eq!(banded.header_height_at(1), 0);
    assert_eq!(rows.header_height_at(2), 0, "headers need with_headers");
    let filtered = banded.map_items(|item| Item::new(item.id, item.label.clone()).leading("Moved"));
    assert_eq!(filtered.header_height_at(0), 20, "map_items keeps the band");
    assert_eq!(filtered.cell_height_at(0), Some(50));
    assert!(!mapped.same_snapshot(&rows));
    let moved = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        rows.map_items(|item| Item::new(item.id + 1, "x"))
    }));
    assert!(moved.is_err(), "changing an id must be rejected");
}

#[test]
fn checkable_lists_inherit_once_per_commit_and_keep_explicit_overrides() {
    use std::cell::Cell;
    const CHECKS: CheckStyle = CheckStyle {
        background: Rgb(5, 6, 7),
        border: Rgb(100, 110, 120),
        selected: Rgb(200, 110, 10),
        mark: Rgb(20, 10, 5),
        size: 24,
    };
    struct Model {
        rows: Rows,
        plain: Rows,
        checks: Option<CheckStyle>,
        reads: Cell<usize>,
    }
    impl App for Model {
        type Action = Option<CheckStyle>;

        fn theme(&self) -> Option<Theme> {
            self.reads.set(self.reads.get() + 1);
            Some(Theme {
                dark: false,
                window: CHECKS.background,
                surface: CHECKS.background,
                body: TextStyle::default(),
                secondary: TextStyle::default(),
                heading: TextStyle::default(),
                selection: CHECKS.selected,
                checks: self.checks,
            })
        }
        fn view(&self) -> View<Self::Action> {
            column([
                list_box("plain", "Plain", self.plain.clone(), |_| None),
                list_box("cards", "Cards", self.plain.clone(), |_| None)
                    .on_row_drop("group", |_, _| None),
                list_box("first", "First", self.rows.clone(), |_| None),
                list_box("other", "Other", self.rows.clone(), |_| None),
                list_box(
                    "fixed",
                    "Fixed",
                    self.rows.clone().with_check_style(CHECKS),
                    |_| None,
                ),
            ])
        }
        fn update(&mut self, checks: Self::Action, _: &mut Context<Self::Action>) {
            self.checks = checks;
        }
    }
    let rows = Rows::new([Item::new(1, "Header"), Item::new(2, "One").checked(false)]).unwrap();
    let plain = Rows::new([Item::new(1, "Plain")]).unwrap();
    let mut ui = Session::new(
        Model {
            rows: rows.clone(),
            plain: plain.clone(),
            checks: None,
            reads: Cell::new(0),
        },
        400.,
        600.,
    );
    let snapshot = |ui: &Session<Model>, key: &str| {
        let Control::List { rows, .. } = &ui.node(key).unwrap().control else {
            panic!()
        };
        rows.clone()
    };
    assert!(snapshot(&ui, "first").same_snapshot(&rows));
    let fixed = snapshot(&ui, "fixed");
    assert!(fixed.same_snapshot(&rows.clone().with_check_style(CHECKS)));
    ui.model().reads.set(0);
    let changed = CheckStyle {
        selected: Rgb(0, 128, 255),
        ..CHECKS
    };
    ui.dispatch(Some(changed));
    assert_eq!(ui.model().reads.get(), 1);
    assert!(snapshot(&ui, "first").same_snapshot(&rows.clone().with_check_style(changed)));
    assert!(snapshot(&ui, "other").same_snapshot(&snapshot(&ui, "first")));
    assert!(snapshot(&ui, "fixed").same_snapshot(&fixed));
    assert!(snapshot(&ui, "plain").same_snapshot(&plain));
    assert!(snapshot(&ui, "cards").same_snapshot(&plain.with_check_style(changed)));
    ui.dispatch(None);
    assert!(snapshot(&ui, "first").same_snapshot(&rows));
}

#[test]
fn list_cell_layout_is_lazy_and_invalidates_only_the_changed_snapshot() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let theme = Theme {
        dark: false,
        window: Rgb(250, 250, 250),
        surface: Rgb(255, 255, 255),
        selection: Rgb(230, 230, 230),
        checks: None,
        body: TextStyle::default(),
        heading: TextStyle::default(),
        secondary: TextStyle::default(),
    };
    let rows = Rows::new((0..10_000).map(|id| Item::new(id, "Title").detail("Context"))).unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let styled = rows.clone().with_cells(64, move |item, _| {
        calls.fetch_add(1, Ordering::Relaxed);
        label("title", item.label.as_ref())
    });
    assert!(!styled.same_snapshot(&rows));
    assert!(styled.same_snapshot(&styled.clone()));
    assert_eq!(styled.cell_height(), Some(64));
    assert_eq!(styled.cell_height_at(0), Some(64));
    let variable = rows.with_variable_cells(
        64,
        |item| if item.id == 0 { 0 } else { 84 },
        |_, _| panic!("height lookup built a view"),
    );
    assert_eq!(variable.cell_height_at(0), Some(1));
    assert_eq!(variable.cell_height_at(9_999), Some(84));
    assert_eq!(variable.cell_height_at(10_000), None);
    assert!(styled.cell(10_000, theme).is_none());
    assert_eq!(count.load(Ordering::Relaxed), 0);
    assert!(styled.cell(9_999, theme).is_some());
    assert_eq!(count.load(Ordering::Relaxed), 1);
    assert_eq!(styled.items()[9_999].display_text(", "), "Title, Context");
}

#[test]
fn row_check_rejects_stale_input_and_keeps_activation_separate() {
    struct Picker(Vec<(u64, Option<bool>)>);
    impl App for Picker {
        type Action = (u64, Option<bool>);
        fn view(&self) -> View<Self::Action> {
            let mut items = [
                Item::new(99, "Active"),
                Item::new(4, "Other").checked(self.0.last() == Some(&(4, Some(true)))),
            ];
            if !self.0.is_empty() {
                items.reverse();
            }
            list_box("rows", "Choose", Rows::new(items).unwrap(), |id| (id, None))
                .on_check(|id, state| (id, Some(state)))
        }
        fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Picker(Vec::new()), 320., 260.);
    assert!(!ui.input("rows", Input::ToggleCheck));
    assert!(!ui.input("rows", Input::Check(99, true)));
    assert!(!ui.input("rows", Input::Check(777, true)));
    assert!(ui.input("rows", Input::Check(4, true)));
    assert_eq!(ui.node("rows").unwrap().selected, Some(99));
    let revision = ui.revision();
    assert!(!ui.input("rows", Input::Check(4, true)));
    assert_eq!(ui.revision(), revision);
    assert!(ui.input("rows", Input::Select(4)));
    assert!(ui.input("rows", Input::ToggleCheck));
    assert!(ui.input("rows", Input::Activate));
    assert_eq!(ui.model().0, [(4, Some(true)), (4, Some(false)), (4, None)]);
}

#[test]
fn row_context_menu_targets_identity_without_changing_selection() {
    struct Picker(Vec<(u64, Key)>);
    impl App for Picker {
        type Action = (u64, Key);
        fn view(&self) -> View<Self::Action> {
            let command = if self.0.is_empty() { "pin" } else { "unpin" };
            let mut items = [
                Item::new(99, "Active"),
                Item::new(4, "Other").context_menu([RowCommand {
                    key: command,
                    label: command.into(),
                }]),
            ];
            if !self.0.is_empty() {
                items.reverse();
            }
            list_box("rows", "Choose", Rows::new(items).unwrap(), |id| {
                (id, "open")
            })
            .on_context_menu(|id, command| (id, command))
        }
        fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Picker(Vec::new()), 320., 260.);
    assert!(!ui.input("rows", Input::ContextMenu(99, "pin")));
    assert!(ui.input("rows", Input::ContextMenu(4, "pin")));
    assert_eq!(ui.node("rows").unwrap().selected, Some(99));
    let revision = ui.revision();
    assert!(!ui.input("rows", Input::ContextMenu(4, "pin")));
    assert!(!ui.input("rows", Input::ContextMenu(1, "unpin")));
    assert_eq!(ui.revision(), revision);
    assert!(ui.input("rows", Input::ContextMenu(4, "unpin")));
    assert_eq!(ui.model().0, [(4, "pin"), (4, "unpin")]);
}

#[test]
fn disabled_row_commands_stay_listed_but_cannot_be_chosen() {
    struct Picker(Vec<(u64, Key)>, bool);
    impl App for Picker {
        type Action = (u64, Key);
        fn view(&self) -> View<Self::Action> {
            let item = Item::new(4, "Busy").context_menu([
                RowCommand {
                    key: "pin",
                    label: "Pin".into(),
                },
                RowCommand {
                    key: "regenerate",
                    label: "Regenerating…".into(),
                },
            ]);
            let item = if self.1 {
                item.disable_commands(["regenerate"])
            } else {
                item
            };
            list_box("rows", "Choose", Rows::new([item]).unwrap(), |id| {
                (id, "open")
            })
            .on_context_menu(|id, command| (id, command))
        }
        fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Picker(Vec::new(), true), 320., 260.);
    let Control::List { rows, .. } = &ui.node("rows").unwrap().control else {
        panic!("list");
    };
    let row = &rows.items()[0];
    assert_eq!(row.commands.as_ref().unwrap().len(), 2);
    assert!(row.command_enabled("pin"));
    assert!(!row.command_enabled("regenerate"));
    assert!(!row.command_enabled(""));
    assert!(!ui.input("rows", Input::ContextMenu(4, "regenerate")));
    assert!(ui.input("rows", Input::ContextMenu(4, "pin")));
    assert_eq!(ui.model().0, [(4, "pin")]);
    let mut ui = Session::new(Picker(Vec::new(), false), 320., 260.);
    assert!(ui.input("rows", Input::ContextMenu(4, "regenerate")));
    assert_eq!(ui.model().0, [(4, "regenerate")]);
}

#[test]
fn row_menu_separators_reopened_menus_and_quick_action_anchors() {
    #[derive(Default)]
    struct Picker {
        chosen: Vec<(u64, Key, Option<Rect>, Option<Rect>)>,
        rename: bool,
    }
    impl App for Picker {
        type Action = (u64, Key);
        fn view(&self) -> View<Self::Action> {
            let commands = [
                RowCommand {
                    key: "pin",
                    label: "Pin".into(),
                },
                RowCommand::separator(),
                RowCommand {
                    key: "rename",
                    label: if self.rename {
                        "Rename again"
                    } else {
                        "Rename"
                    }
                    .into(),
                },
            ];
            let rows = Rows::new([
                Item::new(1, "Open").context_menu(commands.clone()),
                Item::new(2, "Other").context_menu(commands),
            ])
            .unwrap();
            list_box("rows", "Choose", rows, |id| (id, "open"))
                .active_row(1)
                .on_context_menu(|id, cmd| (id, cmd))
        }
        fn update(&mut self, (id, key): Self::Action, cx: &mut Context<Self::Action>) {
            self.chosen
                .push((id, key, cx.menu_anchor(), cx.button_anchor()));
            if key == "pin" {
                cx.open_row_menu("rows", id);
            }
            if key == "rename" {
                self.rename = true;
                cx.keep_selection("rows");
            }
        }
    }
    let mut ui = Session::new(Picker::default(), 320., 260.);
    assert!(RowCommand::separator().is_separator());
    assert!(!ui.input("rows", Input::ContextMenu(2, "")));
    assert_eq!(ui.take_row_menu(), None);
    let row = Rect {
        x: 0.,
        y: 20.,
        width: 300.,
        height: 40.,
    };
    let button = Rect {
        x: 250.,
        y: 28.,
        width: 24.,
        height: 24.,
    };
    assert!(ui.row_action_at("rows", 2, "pin", (row, button)));
    assert_eq!(ui.model().chosen, [(2, "pin", Some(row), Some(button))]);
    assert_eq!(ui.take_row_menu(), Some(("rows", 2)));
    assert_eq!(ui.take_row_menu(), None);
    assert!(ui.context_menu_at("rows", 2, "pin", row));
    assert_eq!(ui.model().chosen[1], (2, "pin", Some(row), None));
    ui.take_row_menu();
    assert!(ui.input("rows", Input::Select(2)));
    assert!(ui.input("rows", Input::ContextMenu(2, "rename")));
    assert_eq!(
        ui.node("rows").unwrap().selected,
        Some(2),
        "replaced rows keep the selection they were asked to keep"
    );
}

#[test]
fn row_edit_routes_f2_to_selection_and_double_click_to_active() {
    struct Picker(Vec<(u64, Key)>);
    impl App for Picker {
        type Action = (u64, Key);
        fn view(&self) -> View<Self::Action> {
            let edit = [RowCommand {
                key: "edit",
                label: "Edit title".into(),
            }];
            let rows = Rows::new([
                Item::new(91, "Open").context_menu(edit.clone()),
                Item::new(42, "Other").context_menu(edit),
                Item::new(2, "Locked"),
            ])
            .unwrap();
            list_box("rows", "Choose", rows, |id| (id, "open"))
                .active_row(91)
                .on_context_menu(|id, cmd| (id, cmd))
                .edit_command("edit")
        }
        fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Picker(Vec::new()), 320., 260.);
    assert!(ui.input("rows", Input::Select(2)));
    assert!(!ui.input("rows", Input::EditRow));
    assert!(ui.input("rows", Input::Select(42)));
    assert!(!ui.input("rows", Input::DoubleClick(42)));
    assert!(ui.input("rows", Input::EditRow));
    assert!(ui.input("rows", Input::DoubleClick(91)));
    assert_eq!(ui.model().0, [(42, "edit"), (91, "edit")]);
}

#[test]
fn row_drag_consumes_cancelled_stale_and_outside_drops_without_replaying_clicks() {
    use RowPointer::*;
    struct Board {
        rows: Rows,
        moves: Vec<(u64, Key)>,
    }
    impl App for Board {
        type Action = (u64, Key);
        fn view(&self) -> View<Self::Action> {
            row(
                [("todo", "tasks"), ("done", "tasks"), ("other", "files")].map(|(key, group)| {
                    let rows = if key == "todo" {
                        self.rows.clone()
                    } else {
                        Rows::default()
                    };
                    column([list_box(key, key, rows, |id| (id, "open"))
                        .on_check(|id, _| (id, "toggle"))
                        .on_row_drop(group, |id, to| (id, to))])
                    .background(Rgb(10, 20, 30))
                    .drop_zone(key)
                    .padding(6)
                }),
            )
        }
        fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
            if action.1 == "replace" {
                self.rows = Rows::new([Item::new(7, "Replacement").checked(false)]).unwrap();
            } else {
                self.moves.push(action);
            }
        }
    }
    let mut ui = Session::new(
        Board {
            rows: Rows::new([Item::new(7, "Review").checked(false)]).unwrap(),
            moves: vec![],
        },
        610.,
        200.,
    );
    let start = Press("todo", 7, 40., 20.);
    let hover = Move(230., 15.);
    let end = Release(230., 15.);
    assert!(!ui.row_pointer(Press("todo", 9, 40., 20.)));
    assert!(!ui.row_pointer(Press("todo", 7, 300., 20.)));
    assert!(ui.row_pointer(start));
    assert!(!ui.row_pointer(Move(42., 21.)));
    assert!(!ui.row_pointer(Release(42., 21.)));
    for x in [-10., 40., 460.] {
        assert!(ui.row_pointer(start));
        assert!(ui.row_pointer(hover));
        assert_eq!(ui.row_drop_target().unwrap().0, "done");
        assert!(ui.row_pointer(Move(x, 15.)));
        let bounds = ui.row_preview().unwrap().bounds(900.);
        assert!(bounds.x >= 0. && bounds.x + bounds.width <= 610.);
        assert!(ui.row_drop_target().is_none());
        assert!(ui.row_pointer(Release(x, 15.)));
    }
    assert_eq!(ui.revision(), 1);
    for i in 0..3 {
        assert!(ui.row_pointer(start));
        assert!(ui.row_pointer(hover));
        match i {
            0 => assert!(ui.row_pointer(Cancel)),
            1 => ui.set_active(false),
            _ => ui.dispatch((7, "replace")),
        }
        assert!(ui.row_drop_target().is_none());
        assert!(ui.row_preview().is_none());
        assert!(ui.row_pointer(end));
        assert!(ui.model().moves.is_empty());
    }
    assert!(ui.row_pointer(start));
    assert!(ui.row_pointer(hover));
    assert!(ui.row_pointer(end));
    assert!(!ui.row_pointer(end));
    assert_eq!(ui.model().moves, [(7, "done")]);
}

#[test]
fn list_return_can_submit_a_form_without_redirecting_row_actions() {
    struct Form(Vec<&'static str>);
    impl App for Form {
        type Action = &'static str;
        fn view(&self) -> View<Self::Action> {
            let rows = Rows::new([Item::new(4, "Mira").checked(false)]).unwrap();
            list_box("members", "Members", rows, |_| "open")
                .on_check(|_, _| "check")
                .on_submit("submit")
        }
        fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Form(Vec::new()), 320., 260.);
    for event in [
        Input::Open(4),
        Input::ToggleCheck,
        Input::Check(4, true),
        Input::Activate,
        Input::Extend,
    ] {
        assert!(ui.input("members", event));
    }
    assert_eq!(ui.model().0, ["open", "check", "check", "submit", "open"]);
}
