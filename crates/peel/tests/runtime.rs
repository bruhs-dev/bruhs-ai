use peel::*;

#[test]
fn viewport_scrollbar_reaches_the_last_row_and_cancels_a_stale_grab() {
    use ViewportPointer::*;
    const REST: Rgb = Rgb(120, 100, 96);
    const ACTIVE: Rgb = Rgb(150, 140, 115);
    #[derive(Default)]
    struct Model {
        offset: f64,
        binding: ButtonBinding,
    }
    #[derive(Clone)]
    enum Action {
        Scroll(f64),
        Replace,
    }
    impl App for Model {
        type Action = Action;
        fn view(&self) -> View<Action> {
            vertical_viewport(800., self.offset, Action::Scroll, |r| {
                [("first", 0.), ("last", 760.)]
                    .into_iter()
                    .map(|(key, y)| {
                        (
                            Rect {
                                x: 0.,
                                y,
                                width: r.width,
                                height: 40.,
                            },
                            label(key, key),
                        )
                    })
                    .collect()
            })
            .vertical_scrollbar("bar", "Scroll rows", &self.binding, REST, ACTIVE)
        }
        fn update(&mut self, action: Action, _: &mut Context<Action>) {
            match action {
                Action::Scroll(y) => self.offset = y,
                Action::Replace => self.binding = ButtonBinding::default(),
            }
        }
    }
    let mut ui = Session::new(Model::default(), 160., 120.);
    assert_eq!(ui.node("first").unwrap().bounds.width, 144.);
    assert!(ui.node("last").is_none());
    assert_eq!(
        ui.backgrounds()[0].bounds,
        Rect {
            x: 150.,
            y: 4.,
            width: 6.,
            height: 48.
        }
    );
    assert_eq!(ui.backgrounds()[0].color, REST);
    let initial = ui.revision();
    assert!(!ui.hover_scrollbar("missing", true));
    assert!(ui.hover_scrollbar("bar", true));
    assert_eq!(ui.backgrounds()[0].color, ACTIVE);
    assert!(!ui.hover_scrollbar("bar", true));
    assert!(!ui.hover_scrollbar("missing", false));
    assert!(ui.viewport_pointer(Press(152., 8.)));
    assert!(ui.hover_scrollbar("bar", false));
    assert_eq!(ui.revision(), initial);
    assert_eq!(ui.backgrounds()[0].bounds.width, 8.);
    assert_eq!(ui.backgrounds()[0].color, ACTIVE);
    assert!(ui.viewport_pointer(Move(152., 40.)));
    assert_eq!(ui.model().offset, 340.);
    assert_eq!(ui.backgrounds()[0].bounds.y, 36.);
    assert_eq!(ui.backgrounds()[0].color, ACTIVE);
    assert!(ui.viewport_pointer(Move(152., 112.)));
    assert_eq!(ui.model().offset, 680.);
    let at_end = ui.revision();
    assert!(ui.viewport_pointer(Move(-100., 240.)));
    assert!(ui.viewport_pointer(Release(152., 112.)));
    assert_eq!(ui.revision(), at_end);
    assert_eq!(ui.backgrounds()[0].color, REST);
    assert_eq!(ui.node("last").unwrap().bounds.y, 80.);
    assert!(!ui.viewport_pointer(Move(152., 20.)));
    assert!(ui.viewport_pointer(Press(152., 60.)));
    assert_eq!(ui.model().offset, 340.);
    assert!(ui.viewport_pointer(Cancel));
    assert!(!ui.viewport_pointer(Release(152., 0.)));
    assert_eq!(ui.model().offset, 340.);
    assert!(ui.viewport_pointer(Press(152., 60.)));
    ui.dispatch(Action::Replace);
    assert!(!ui.viewport_pointer(Release(152., 0.)));
    assert_eq!(ui.model().offset, 340.);
    assert!(ui.viewport_pointer(Press(152., 60.)));
    ui.resize(160., 200.);
    assert!(!ui.viewport_pointer(Move(152., 190.)));
    assert_eq!(ui.backgrounds()[0].bounds.height, 48.);
    assert!(ui.scroll_at(152., 5., 1000.));
    assert_eq!(ui.model().offset, 600.);
    assert!(ui.input("bar", Input::Activate));
    assert_eq!(ui.model().offset, 0.);
    assert!(ui.input("bar", Input::Activate));
    assert_eq!(ui.model().offset, 200.);
    ui.resize(160., 400.);
    assert_eq!(ui.backgrounds()[0].bounds.height, 196.);
    ui.resize(160., 799.75);
    assert!(
        ui.node("bar").is_none(),
        "subpixel overflow showed a scrollbar"
    );
    for h in [50., 800., 920.] {
        ui.resize(160., h);
        assert!(ui.node("bar").is_none());
        assert!(ui.backgrounds().is_empty());
    }
    assert_eq!(ui.node("first").unwrap().bounds.width, 160.);
}

#[test]
fn viewport_clips_positions_and_routes_only_visible_scroll_input() {
    struct Panel(f64);
    impl App for Panel {
        type Action = f64;
        fn view(&self) -> View<f64> {
            column([
                spacer().height(20),
                vertical_viewport(
                    240.,
                    self.0,
                    |y| y,
                    |visible| {
                        assert_eq!(visible.width, 180.);
                        ["first", "middle", "last"]
                            .into_iter()
                            .zip([0., 80., 160.])
                            .map(|(key, y)| {
                                (
                                    Rect {
                                        x: -10.,
                                        y,
                                        width: 210.,
                                        height: 80.,
                                    },
                                    button(key, key, y),
                                )
                            })
                            .collect()
                    },
                ),
            ])
            .padding(10)
            .gap(0)
        }
        fn update(&mut self, value: f64, _: &mut Context<f64>) {
            self.0 = value;
        }
    }
    let mut ui = Session::new(Panel(0.), 200., 120.);
    assert_eq!(ui.nodes().len(), 1);
    assert_eq!(
        ui.node("first").unwrap().bounds,
        Rect {
            x: 10.,
            y: 30.,
            width: 180.,
            height: 80.
        }
    );
    assert!(!ui.scroll_at(20., 20., 40.));
    assert!(!ui.scroll_at(20., 32., f64::NAN));
    assert!(!ui.scroll_at(20., 32., -40.));
    assert!(ui.scroll_at(20., 32., 32.5));
    assert_eq!(ui.node("first").unwrap().bounds.height, 47.5);
    assert_eq!(ui.node("middle").unwrap().bounds.y, 77.5);
    assert_eq!(ui.node("middle").unwrap().bounds.height, 32.5);
    assert!(ui.scroll_at(20., 32., 500.));
    assert_eq!(ui.model().0, 160.);
    assert_eq!(ui.nodes().len(), 1);
    assert!(!ui.input("first", Input::Activate));
    ui.resize(200., 300.);
    assert_eq!(ui.nodes().len(), 3);
    assert_eq!(ui.node("last").unwrap().bounds.y, 190.);
    assert!(!ui.scroll_at(20., 32., -40.));
}

#[test]
fn viewport_drop_groups_share_a_target_and_use_unclipped_content_coordinates() {
    use ViewportPointer::*;
    #[derive(Default)]
    struct Model {
        binding: ButtonBinding,
        saved: Vec<Key>,
        scrollbar: bool,
    }
    impl App for Model {
        type Action = Key;
        fn view(&self) -> View<Key> {
            let binding = self.binding.clone();
            let bounds = Rect {
                x: 0.,
                y: 60.,
                width: 50.,
                height: 40.,
            };
            let mut view = vertical_viewport(
                240.,
                80.,
                |_| "scroll",
                move |_| {
                    ["first", "second"]
                        .into_iter()
                        .zip([0., 50.])
                        .map(|(key, x)| {
                            (
                                Rect { x, ..bounds },
                                button(key, key, "click")
                                    .button_binding(&binding)
                                    .drag_to_viewport(key, 42),
                            )
                        })
                        .collect()
                },
            );
            for group in ["first", "second"] {
                view = view.accept_drop(group, move |drop| {
                    assert_eq!(drop.id, 42);
                    assert_eq!((drop.press_y, drop.y), (85., 130.));
                    Some(DropPreview {
                        bounds: Rect {
                            x: drop.x - 25.,
                            y: drop.y,
                            ..bounds
                        },
                        color: Rgb(5, 6, 7),
                        action: group,
                    })
                });
            }
            if self.scrollbar {
                view = view.vertical_scrollbar(
                    "track",
                    "Scroll rows",
                    &self.binding,
                    Rgb(1, 2, 3),
                    Rgb(4, 5, 6),
                );
            }
            view
        }
        fn update(&mut self, action: Key, _: &mut Context<Key>) {
            if action == "replace" {
                self.binding = Default::default();
            } else {
                self.saved.push(action);
            }
        }
    }
    let mut ui = Session::new(Model::default(), 100., 100.);
    for x in [25., 75.] {
        assert!(ui.viewport_pointer(Press(x, 5.)));
        assert!(ui.viewport_pointer(Move(x, 50.)));
        assert!(ui.viewport_pointer(Release(x, 50.)));
    }
    assert!(ui.viewport_pointer(Press(25., 5.)));
    assert!(ui.viewport_pointer(Move(25., 50.)));
    ui.dispatch("replace");
    assert!(!ui.viewport_pointer(Release(25., 50.)));
    assert_eq!(ui.model().saved, ["first", "second"]);

    let mut ui = Session::new(
        Model {
            scrollbar: true,
            ..Model::default()
        },
        100.,
        100.,
    );
    let rest = ui.backgrounds().to_vec();
    assert!(ui.viewport_pointer(Press(75., 5.)));
    assert!(ui.viewport_pointer(Move(95., 50.)));
    assert_eq!(ui.backgrounds(), rest, "preview under the scrollbar");
    assert!(ui.viewport_pointer(Release(95., 50.)));
    assert!(ui.model().saved.is_empty());
    assert!(ui.viewport_pointer(Press(75., 5.)));
    assert!(ui.viewport_pointer(Move(79., 50.)));
    let preview = ui.backgrounds().last().unwrap().bounds;
    assert_eq!(preview.x + preview.width, 84.);
    assert!(ui.viewport_pointer(Release(79., 50.)));
    assert_eq!(ui.model().saved, ["second"]);
}

#[test]
fn viewport_range_is_clipped_and_cancels_on_replacement_or_movement() {
    use ViewportPointer::*;
    #[derive(Clone, Debug, PartialEq)]
    enum Action {
        Select(std::ops::Range<u16>),
        Click,
        Replace,
        Redraw,
    }
    #[derive(Default)]
    struct Model {
        binding: ButtonBinding,
        saved: Vec<Action>,
        anchor: Option<Rect>,
    }
    impl App for Model {
        type Action = Action;
        fn view(&self) -> View<Action> {
            let binding = self.binding.clone();
            vertical_viewport(
                240.,
                80.,
                |_| Action::Redraw,
                move |_| {
                    vec![(
                        Rect {
                            x: 4.,
                            y: 120.,
                            width: 92.,
                            height: 40.,
                        },
                        button("slot", "Pick", Action::Click)
                            .button_binding(&binding)
                            .select_vertical(10., 24, Rgb(5, 6, 7), Action::Select),
                    )]
                },
            )
        }
        fn update(&mut self, action: Action, cx: &mut Context<Action>) {
            match action {
                Action::Redraw => {}
                Action::Replace => self.binding = Default::default(),
                other => {
                    self.saved.push(other);
                    self.anchor = cx.button_anchor();
                }
            }
        }
    }
    let mut ui = Session::new(Model::default(), 100., 100.);
    assert!(!ui.viewport_pointer(Press(0., 44.)));
    let begin = |ui: &mut Session<Model>| {
        assert!(ui.viewport_pointer(Press(10., 44.)));
        assert!(ui.viewport_pointer(Move(10., -100.)));
        assert_eq!(ui.backgrounds().len(), 1);
        assert_eq!(
            ui.backgrounds()[0].bounds,
            Rect {
                x: 4.,
                y: 0.,
                width: 92.,
                height: 40.
            }
        );
    };
    begin(&mut ui);
    ui.dispatch(Action::Replace);
    assert!(!ui.viewport_pointer(Release(10., -100.)));
    assert!(ui.backgrounds().is_empty());
    begin(&mut ui);
    ui.resize(100., 90.);
    assert!(ui.backgrounds().is_empty());
    assert!(!ui.viewport_pointer(Release(10., -100.)));
    begin(&mut ui);
    ui.set_active(false);
    assert!(ui.backgrounds().is_empty());
    ui.set_active(true);
    begin(&mut ui);
    ui.dispatch(Action::Redraw);
    let anchor = ui.backgrounds()[0].bounds;
    assert!(ui.viewport_pointer(Release(10., -100.)));
    assert_eq!(ui.model().anchor, Some(anchor));
    assert!(ui.viewport_pointer(Press(10., 44.)));
    assert!(ui.viewport_pointer(Release(10., 45.)));
    assert!(ui.viewport_pointer(Press(10., 44.)));
    assert!(ui.viewport_pointer(Release(10., 500.)));
    assert_eq!(
        ui.model().saved,
        [Action::Select(0..12), Action::Click, Action::Select(12..24)]
    );
}

#[test]
fn popover_anchor_tracks_button_layout_and_expires_after_activation() {
    struct Form(Option<Rect>);
    impl App for Form {
        type Action = ();
        fn view(&self) -> View<()> {
            row([spacer(), button("date", "Date", ()).width(32)]).padding(8)
        }
        fn update(&mut self, (): (), cx: &mut Context<()>) {
            self.0 = cx.button_anchor();
        }
    }
    let mut ui = Session::new(Form(None), 800., 480.);
    ui.resize(600., 400.);
    let trigger = ui.node("date").unwrap().bounds;
    assert!(ui.input("date", Input::Activate));
    assert_eq!(ui.model().0, Some(trigger));
    ui.dispatch(());
    assert_eq!(ui.model().0, None);
    let area = Rect {
        x: 12.,
        y: 24.,
        width: 600.,
        height: 400.,
    };
    let menu = trigger.popover_below(area, (240., 230.), 4., 8.);
    assert_eq!(menu.x + menu.width, 604.);
    assert_eq!(menu.y, trigger.y + trigger.height + 4.);
    let tiny = trigger.popover_below(area, (640., 440.), 4., 8.);
    assert_eq!(
        tiny,
        Rect {
            x: 20.,
            y: 32.,
            width: 584.,
            height: 384.
        }
    );
}

#[test]
fn panel_divider_gutter_leaves_room_for_dragging_beside_document() {
    struct Panel;
    impl App for Panel {
        type Action = ();
        fn view(&self) -> View<()> {
            column([
                label("header", "Files").height(32).padding_xy(4, 0),
                document("content", "Patch", TextBuffer::default().snapshot()),
            ])
            .gap(4)
            .padding_xy(4, 8)
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let ui = Session::new(Panel, 640., 420.);
    let head = ui.node("header").unwrap().bounds;
    let doc = ui.node("content").unwrap().bounds;
    assert_eq!(
        (head.x, head.y, head.width, head.height),
        (8., 8., 624., 32.)
    );
    assert_eq!((doc.x, doc.y, doc.width, doc.height), (4., 44., 632., 368.));
}

#[test]
fn panel_divider_expands_hit_area_without_moving_either_neighbor() {
    #[derive(Default)]
    struct Split(Vec<DividerEvent>);
    impl App for Split {
        type Action = DividerEvent;
        fn view(&self) -> View<DividerEvent> {
            row([
                label("left", "Document"),
                vertical_divider("split", "Resize", |event| event).background(Rgb(34, 30, 25)),
                label("right", "Details").width(60),
            ])
            .gap(0)
        }
        fn update(&mut self, event: DividerEvent, _: &mut Context<DividerEvent>) {
            self.0.push(event);
        }
    }
    let mut ui = Session::new(Split::default(), 200., 100.);
    let divider = ui.find(Role::Divider, "Resize").unwrap().bounds;
    let strip = ui.backgrounds()[0].bounds;
    assert_eq!((divider.x, divider.width, divider.height), (135., 9., 100.));
    assert_eq!((strip.x, strip.width), (139., 1.));
    assert_eq!(ui.node("left").unwrap().bounds.width, 139.);
    assert_eq!(ui.node("right").unwrap().bounds.x, 140.);
    assert!(!ui.input("left", Input::Divider(DividerEvent::Release)));
    assert!(!ui.input("split", Input::Activate));
    let events = [
        DividerEvent::Press(137),
        DividerEvent::Move(-20),
        DividerEvent::Release,
    ];
    for event in events {
        assert!(ui.input("split", Input::Divider(event)));
    }
    assert_eq!(ui.model().0, events);
}

#[test]
fn background_inset_keeps_the_entire_hit_target_even_when_the_fill_collapses() {
    struct Toolbar;
    impl App for Toolbar {
        type Action = ();
        fn view(&self) -> View<()> {
            button("details", "Details", ())
                .background(Rgb(60, 40, 20))
                .background_inset(2)
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let mut ui = Session::new(Toolbar, 32., 32.);
    let fill = ui.backgrounds()[0].bounds;
    assert_eq!(
        (fill.x, fill.y, fill.width, fill.height),
        (2., 2., 28., 28.)
    );
    assert!(!fill.contains(1., 1.));
    assert!(ui.node("details").unwrap().bounds.contains(1., 1.));
    ui.resize(2., 6.);
    let fill = ui.backgrounds()[0].bounds;
    assert_eq!((fill.x, fill.y, fill.width, fill.height), (1., 1., 0., 4.));
    assert!(ui.node("details").unwrap().bounds.contains(1., 1.));
}

#[test]
fn square_edges_join_stacked_rounded_fills_into_one_card() {
    struct Section;
    impl App for Section {
        type Action = ();
        fn view(&self) -> View<()> {
            let fill = Rgb(30, 25, 20);
            column([
                spacer()
                    .height(40)
                    .background(fill)
                    .corner_radius(14)
                    .square_corners(false, true),
                spacer()
                    .height(40)
                    .background(fill)
                    .corner_radius(14)
                    .square_corners(true, false),
                spacer().height(10).background(fill).corner_radius(14),
                spacer()
                    .height(8)
                    .background(fill)
                    .corner_radius(14)
                    .square_corners(true, true),
            ])
            .gap(0)
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let ui = Session::new(Section, 100., 98.);
    let painted: Vec<_> = ui
        .backgrounds()
        .iter()
        .flat_map(peel::Background::layers)
        .map(|fill| (fill.bounds.y, fill.bounds.height, fill.radius))
        .collect();
    assert_eq!(
        painted,
        [
            (0., 40., 14),
            (26., 14., 0),
            (40., 40., 14),
            (40., 14., 0),
            (80., 10., 14),
            (90., 8., 14),
            (90., 8., 0),
            (90., 8., 0),
        ]
    );
}

#[test]
fn square_sides_join_side_by_side_fills_into_one_frame() {
    struct Panes;
    impl App for Panes {
        type Action = ();
        fn view(&self) -> View<()> {
            row([
                spacer()
                    .width(30)
                    .background(Rgb(30, 25, 20))
                    .corner_radius(10)
                    .square_sides(false, true),
                spacer()
                    .background(Rgb(20, 18, 16))
                    .corner_radius(10)
                    .square_sides(true, false)
                    .square_corners(false, true),
            ])
            .gap(0)
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let ui = Session::new(Panes, 100., 50.);
    let painted: Vec<_> = ui
        .backgrounds()
        .iter()
        .flat_map(peel::Background::layers)
        .map(|fill| {
            let b = fill.bounds;
            (b.x, b.y, b.width, b.height, fill.radius)
        })
        .collect();
    assert_eq!(
        painted,
        [
            (0., 0., 30., 50., 10),
            (20., 0., 10., 50., 0),
            (30., 0., 70., 50., 10),
            (30., 40., 70., 10., 0),
            (30., 0., 10., 50., 0),
        ]
    );
}

#[test]
fn prepare_view_runs_before_dialog_selection_on_initial_layout_resize_and_action() {
    struct Adaptive {
        wide: bool,
        expanded: bool,
        commits: u32,
    }
    impl App for Adaptive {
        type Action = ();
        fn prepare_view(&mut self, bounds: Rect) {
            self.wide = self.expanded && bounds.width >= 600.;
            self.commits += 1;
        }
        fn dialog(&self, bounds: Rect) -> Option<Dialog<()>> {
            (!self.wide).then(|| Dialog {
                bounds,
                body: button("close", "Close", ()),
                dismiss: (),
            })
        }
        fn view(&self) -> View<()> {
            button("hide", "Hide", ())
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {
            self.expanded = !self.expanded;
        }
    }
    let mut ui = Session::new(
        Adaptive {
            wide: false,
            expanded: true,
            commits: 0,
        },
        600.,
        400.,
    );
    assert!(ui.node("hide").is_some());
    ui.resize(599., 400.);
    assert!(ui.dialog_bounds().is_some());
    ui.resize(600., 400.);
    assert!(ui.dialog_bounds().is_none());
    assert!(ui.input("hide", Input::Activate));
    assert!(ui.node("close").is_some());
    assert_eq!(ui.model().commits, 4);
}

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

struct Model(Vec<u8>);
impl App for Model {
    type Action = u8;
    fn view(&self) -> View<u8> {
        button("go", "Start", 1)
    }
    fn update(&mut self, n: u8, cx: &mut Context<u8>) {
        self.0.push(n);
        if n == 1 {
            cx.emit(2);
            cx.emit(3);
        }
        if n == 2 {
            cx.emit(4);
        }
    }
}

#[test]
fn nested_actions_drain_in_order_in_a_single_commit() {
    let mut ui = Session::new(Model(vec![]), 200., 100.);
    let before = ui.revision();
    ui.input("go", Input::Activate);
    assert_eq!(ui.model().0, [1, 2, 3, 4]);
    assert_eq!(ui.revision(), before + 1);
}

#[test]
fn canvas_updates_are_isolated_and_preserve_paint_order() {
    let mut scene = Scene::new(Rgb(0, 0, 0));
    scene.fill(-0.1, 0., 0.6, 0.5, Rgb(255, 0, 0));
    let first = scene.clone();
    assert!(scene.same_snapshot(&first));
    scene.fill(0.25, 0.25, 0.5, 0.5, Rgb(0, 0, 255));
    scene.fill(0., 0., f32::NAN, 1., Rgb(255, 255, 255));
    assert_eq!(scene.instances().len(), 2);
    assert!(!scene.same_snapshot(&first));
    assert_eq!(first.sample(0.25, 0.25), Some([1., 0., 0., 1.]));
    assert_eq!(scene.sample(0.25, 0.25), Some([0., 0., 1., 1.]));
    assert_eq!(scene.sample(0.75, 0.5), Some([0., 0., 0., 1.]));
    assert_eq!(scene.sample(1., 1.), None);
}

#[test]
fn streamed_snapshots_freeze_prefix_and_detect_replacements() {
    let mut buffer = TextBuffer::default();
    buffer.push("hello 🍊");
    let start = buffer.snapshot();
    buffer.push("再见");
    let end = buffer.snapshot();
    assert_eq!(start.text(), "hello 🍊");
    assert_eq!(end.appended_since(&start), Some("hello 🍊".len()));
    assert_eq!(end.text(), "hello 🍊再见");
    assert_eq!(start.appended_since(&end), None);
    assert_eq!(end.appended_since(&TextBuffer::default().snapshot()), None);
}

#[test]
fn styled_stream_freezes_runs_and_maps_utf8_to_utf16() {
    let mut buffer = TextBuffer::default();
    let strong = TextStyle {
        font: Font::Bold,
        ..TextStyle::default()
    };
    buffer.push("🍊");
    buffer.push_styled("", strong);
    buffer.push_styled("café", strong);
    let before = buffer.snapshot();
    buffer.push("\n");
    buffer.push_styled("👩🏽‍💻", TextStyle::default());
    let after = buffer.snapshot();
    assert_eq!(before.text(), "🍊café");
    assert_eq!(before.runs().len(), 1);
    assert_eq!(before.runs()[0].bytes, 4..9);
    assert_eq!(before.runs()[0].utf16, 2..6);
    assert!(before.runs()[0].style == strong);
    assert_eq!(after.appended_since(&before), Some(9));
    assert_eq!(after.runs()[1].utf16, 7..14);
    assert_eq!(&after.text()[after.runs()[1].bytes.clone()], "👩🏽‍💻");
    assert_eq!(after.utf16_len(), 14);
}

#[test]
fn editor_rejects_invalid_native_ranges_and_bad_replacements() {
    use edit::{resolve_command, Command, TextEdit};
    let source = "🍊";
    let invalid: edit::CommandHandler = |_, _, _| Some(TextEdit::insert(1..4, String::new(), 0));
    assert!(resolve_command(invalid, source, 0..4, Command::Tab).is_none());
    let split_caret: edit::CommandHandler = |_, _, _| Some(TextEdit::insert(0..0, "é".into(), 1));
    assert!(resolve_command(split_caret, source, 0..0, Command::Tab).is_none());
    assert!(resolve_command(
        |_, _, _| panic!("must validate platform selection before invoking app code"),
        source,
        2..4,
        Command::Enter
    )
    .is_none());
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
fn submission_is_exclusive_until_delivered_and_independent_of_reads() {
    #[derive(Default)]
    struct Form {
        accepted: usize,
        completed: usize,
    }
    impl App for Form {
        type Action = bool;
        fn view(&self) -> View<bool> {
            button("send", "Send", true)
        }
        fn update(&mut self, send: bool, cx: &mut Context<bool>) {
            if send {
                self.accepted += usize::from(cx.submit("form", || false));
                cx.latest("form", || panic!("cancelled read ran"));
                cx.cancel("form");
            } else {
                self.completed += 1;
            }
        }
    }
    let mut ui = Session::new(Form::default(), 100., 50.);
    let mut other = Session::new(Form::default(), 100., 50.);
    for app in [&mut ui, &mut other] {
        assert!(app.input("send", Input::Activate));
        assert!(app.input("send", Input::Activate));
        assert_eq!(app.model().accepted, 1);
    }
    let mut work = ui.take_requests();
    assert_eq!(work.len(), 1);
    let done = work.pop().unwrap().run().unwrap();
    assert!(ui.input("send", Input::Activate));
    assert!(ui.take_requests().is_empty());
    assert!(!ui.complete(other.take_requests().pop().unwrap().run().unwrap()));
    assert!(ui.complete(done));
    assert_eq!(ui.model().completed, 1);
    assert!(ui.input("send", Input::Activate));
    assert_eq!(ui.model().accepted, 2);
}

#[test]
fn startup_dispatches_before_the_first_view_and_never_on_relayout() {
    struct Startup(u8);
    impl App for Startup {
        type Action = u8;
        fn start(&mut self, cx: &mut Context<u8>) {
            assert_eq!(self.0, 0);
            cx.emit(1);
            cx.latest("startup", || 4);
        }
        fn update(&mut self, action: u8, cx: &mut Context<u8>) {
            self.0 += action;
            if action == 1 {
                cx.emit(2);
            }
        }
        fn view(&self) -> View<u8> {
            assert!(self.0 >= 3);
            label("status", self.0.to_string())
        }
    }
    let mut ui = Session::new(Startup(0), 300., 200.);
    assert_eq!(ui.node("status").unwrap().control.name(), "3");
    ui.resize(200., 300.);
    ui.set_system_dark(true);
    let mut pending = ui.take_requests();
    assert_eq!(pending.len(), 1);
    assert!(ui.complete(pending.pop().unwrap().run().unwrap()));
    assert_eq!(ui.node("status").unwrap().control.name(), "7");
    assert!(ui.take_requests().is_empty());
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
fn delayed_actions_are_one_shot_and_cancelled_with_their_read_slot() {
    use std::time::Duration;
    struct Countdown(bool);
    impl App for Countdown {
        type Action = u8;
        fn update(&mut self, event: u8, cx: &mut Context<u8>) {
            match event {
                0 => cx.after("timer", Duration::from_secs(3), 1),
                1 => self.0 = true,
                _ => cx.cancel("timer"),
            }
        }
        fn view(&self) -> View<u8> {
            label("result", if self.0 { "Done" } else { "Waiting" })
        }
    }
    let mut ui = Session::new(Countdown(false), 100., 60.);
    ui.dispatch(0);
    let stale = ui.take_requests().pop().unwrap();
    ui.dispatch(0);
    assert!(stale.run().is_none());
    let late = ui.take_requests().pop().unwrap().run().unwrap();
    ui.dispatch(2);
    assert!(!ui.complete(late));
    assert!(!ui.model().0);
    ui.dispatch(0);
    let timer = ui.take_requests().pop().unwrap();
    assert_eq!(timer.delay(), Some(Duration::from_secs(3)));
    assert!(ui.complete(timer.run().unwrap()));
    assert!(ui.model().0);
    assert!(ui.take_requests().is_empty());
}

#[test]
fn paragraph_layout_stays_with_its_original_utf16_run() {
    let mut text = TextBuffer::default();
    let user = Paragraph {
        right_aligned: true,
        inset: 44,
        line_height: 24,
        ..Default::default()
    };
    text.set_paragraph(Some(user));
    text.push_styled("🍋\n", TextStyle::default());
    let first = text.snapshot();
    text.set_paragraph(None);
    text.push_styled("Reply", TextStyle::default());
    let second = text.snapshot();
    assert_eq!(first.runs().len(), 1);
    assert_eq!(second.appended_since(&first), Some(5));
    let runs = second.runs();
    assert_eq!(runs[0].utf16, 0..3);
    assert!(runs[0].paragraph == Some(user));
    assert_eq!(runs[1].utf16, 3..8);
    assert!(runs[1].paragraph.is_none());
}

#[test]
fn local_futures_stay_on_the_ui_thread_and_ignore_stale_wakes() {
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        task::{Poll, Waker},
    };
    #[derive(Default)]
    struct Picker {
        polls: Rc<Cell<u32>>,
        ready: Rc<Cell<bool>>,
        wake: Rc<RefCell<Option<Waker>>>,
        results: usize,
    }
    impl App for Picker {
        type Action = u8;
        fn view(&self) -> View<u8> {
            button("picker", "Pick", 0)
        }
        fn update(&mut self, event: u8, cx: &mut Context<u8>) {
            match event {
                0 => {
                    let polls = self.polls.clone();
                    let wake = self.wake.clone();
                    let ready = self.ready.clone();
                    let ui = std::thread::current().id();
                    cx.local(
                        "picker",
                        std::future::poll_fn(move |cx| {
                            assert_eq!(std::thread::current().id(), ui);
                            polls.set(polls.get() + 1);
                            if ready.get() {
                                Poll::Ready(1)
                            } else {
                                *wake.borrow_mut() = Some(cx.waker().clone());
                                Poll::Pending
                            }
                        }),
                    );
                }
                1 => self.results += 1,
                _ => cx.cancel("picker"),
            }
        }
    }
    let mut ui = Session::new(Picker::default(), 390., 844.);
    ui.dispatch(0);
    ui.poll_local(|| {});
    let waker = ui.model().wake.borrow_mut().take().unwrap();
    ui.poll_local(|| {});
    assert_eq!(ui.model().polls.get(), 1);
    ui.dispatch(2);
    ui.dispatch(0);
    ui.poll_local(|| {});
    ui.model().ready.set(true);
    waker.wake();
    ui.poll_local(|| {});
    assert_eq!(ui.model().results, 0);
    let current = ui.model().wake.borrow_mut().take().unwrap();
    std::thread::spawn(move || current.wake()).join().unwrap();
    ui.poll_local(|| {});
    ui.poll_local(|| {});
    assert_eq!(ui.model().results, 1);
    assert_eq!(ui.model().polls.get(), 3);
}

#[test]
fn text_actions_only_dispatch_from_the_current_document() {
    struct Document(u8);
    impl App for Document {
        type Action = u8;
        fn view(&self) -> View<u8> {
            let mut text = TextBuffer::default();
            text.push("abc🍊");
            document("text", "Document", text.snapshot())
                .text_actions([TextAction::new(3..5, "Orange", self.0 + 1)].into())
        }
        fn update(&mut self, event: u8, _: &mut Context<u8>) {
            self.0 = event;
        }
    }
    let mut ui = Session::new(Document(0), 100., 100.);
    let Control::Document { actions, .. } = &ui.node("text").unwrap().control else {
        panic!("missing document")
    };
    let first = actions[0].id();
    assert!(!ui.input("text", Input::Activate));
    assert!(ui.input("text", Input::Open(first)));
    assert!(!ui.input("text", Input::Open(first)));
    assert_eq!(ui.model().0, 1);
}

#[test]
fn scroll_areas_keep_layout_local_and_leave_other_controls_in_the_window() {
    struct Form;
    impl App for Form {
        type Action = ();
        fn view(&self) -> View<()> {
            let page = column([
                label("heading", "Choose").height(44),
                button("apply", "Apply", ()).height(44),
            ])
            .gap(0)
            .background(Rgb(1, 2, 3))
            .scroll_y("form", 88);
            column([label("outside", "Title").height(24), page]).gap(0)
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let mut ui = Session::with_scroll_areas(Form, 320., 80.);
    for height in [80., 260., 80.] {
        ui.resize(320., height);
        let [area] = ui.scroll_areas() else { panic!() };
        assert_eq!(area.key, "form");
        assert_eq!(area.viewport.y, 24.);
        assert_eq!(area.viewport.height, height - 24.);
        assert_eq!(area.content_height, (height - 24.).max(88.));
        assert_eq!(ui.node("outside").unwrap().scroll, None);
        assert_eq!(ui.node("heading").unwrap().bounds.y, 0.);
        assert_eq!(ui.node("apply").unwrap().bounds.y, 44.);
        assert_eq!(ui.node("apply").unwrap().scroll, Some("form"));
        assert_eq!(ui.backgrounds()[0].scroll, Some("form"));
        assert_eq!(ui.backgrounds()[0].bounds.height, area.content_height);
    }
    let flat = Session::new(Form, 320., 80.);
    assert!(flat.scroll_areas().is_empty());
    assert_eq!(flat.node("heading").unwrap().bounds.y, 24.);
    assert_eq!(flat.node("apply").unwrap().bounds.height, 28.);
}

#[test]
fn scroll_area_buttons_anchor_at_the_reported_offset() {
    #[derive(Default)]
    struct Form(Vec<Option<Rect>>);
    impl App for Form {
        type Action = ();
        fn view(&self) -> View<()> {
            let page = column([
                label("heading", "Choose").height(60),
                button("apply", "Apply", ()).height(30),
            ])
            .gap(10)
            .padding_xy(0, 5)
            .scroll_y_fit("form");
            column([label("outside", "Title").height(24), page]).gap(0)
        }
        fn update(&mut self, (): (), cx: &mut Context<()>) {
            self.0.push(cx.button_anchor());
        }
    }
    let mut ui = Session::with_scroll_areas(Form::default(), 320., 84.);
    let [area] = ui.scroll_areas() else { panic!() };
    assert_eq!(area.content_height, 110.);
    assert!(ui.input("apply", Input::Activate));
    assert_eq!(ui.model().0, [None], "unreported offsets have no anchor");
    ui.set_scroll_offset("form", 40.);
    ui.set_scroll_offset("missing", 10.);
    assert_eq!(ui.scroll_offset("form"), Some(40.));
    assert_eq!(ui.scroll_offset("missing"), None);
    assert!(ui.input("apply", Input::Activate));
    let anchor = Rect {
        x: 0.,
        y: 24. + 75. - 40.,
        width: 320.,
        height: 30.,
    };
    assert_eq!(ui.model().0[1], Some(anchor));
    ui.set_scroll_offset("form", 500.);
    assert_eq!(
        ui.scroll_offset("form"),
        Some(50.),
        "offsets stay inside the content"
    );
    ui.resize(320., 80.);
    assert_eq!(
        ui.scroll_offset("form"),
        Some(50.),
        "a kept area keeps its offset"
    );
    ui.resize(320., 400.);
    assert_eq!(
        ui.scroll_offset("form"),
        Some(0.),
        "taller viewports have no scroll range"
    );
}

#[test]
fn natural_height_sums_fixed_children_gaps_and_padding() {
    let page: View<()> = column([
        label("a", "A").height(20),
        spacer().flex_basis(6),
        row([label("b", "B").height(40)]).height(40),
        spacer(),
    ])
    .gap(4)
    .padding_xy(3, 8);
    assert_eq!(page.natural_height(), 20. + 6. + 40. + 3. * 4. + 16.);
    let nested: View<()> = column([
        label("d", "D").height(10),
        column([label("e", "E").height(30), label("f", "F").height(30)]).gap(5),
    ])
    .gap(2);
    assert_eq!(nested.natural_height(), 10. + 2. + 65.);
    assert_eq!(page.height(50).natural_height(), 50.);
    let flat: View<()> = row([label("c", "C").height(12)]).padding_xy(0, 2);
    assert_eq!(flat.natural_height(), 4.);
}

#[test]
fn stack_wrapped_caption_uses_the_remaining_height_after_the_title() {
    struct Caption;
    impl App for Caption {
        type Action = ();
        fn update(&mut self, (): (), _: &mut Context<()>) {}
        fn view(&self) -> View<()> {
            column([
                label("title", "Focus protection").height(18),
                label("detail", "120 min/day, minimum 45 min")
                    .control_style(peel::ControlStyle {
                        wrap_label: true,
                        ..Default::default()
                    })
                    .fill_height(),
            ])
            .gap(0)
        }
    }
    let mut ui = Session::new(Caption, 146., 54.);
    assert_eq!(ui.node("detail").unwrap().bounds.height, 36.);
    ui.resize(146., 44.);
    assert_eq!(ui.node("detail").unwrap().bounds.height, 26.);
    ui.resize(146., 12.);
    assert_eq!(ui.node("detail").unwrap().bounds.height, 0.);
}

#[test]
fn stack_reserves_flexible_space_before_sharing_or_shrinking() {
    struct Layout;
    impl App for Layout {
        type Action = ();
        fn update(&mut self, (): (), _: &mut Context<()>) {}
        fn view(&self) -> View<()> {
            column([
                label("fixed", "").height(60).flex_basis(100),
                document("reader", "", TextBuffer::default().snapshot()).flex_basis(40),
                document("other", "", TextBuffer::default().snapshot()),
            ])
            .gap(4)
        }
    }
    let mut ui = Session::new(Layout, 80., 148.);
    let sizes = |ui: &Session<Layout>| {
        ["fixed", "reader", "other"].map(|key| ui.node(key).unwrap().bounds.height)
    };
    assert_eq!(sizes(&ui), [60., 60., 20.]);
    ui.resize(80., 58.);
    assert_eq!(sizes(&ui), [30., 20., 0.]);
    assert_eq!(ui.node("reader").unwrap().bounds.y, 34.);
}

#[test]
fn stack_centers_children_after_padding_and_clamps_oversized_cross_axes() {
    struct Layout;
    impl App for Layout {
        type Action = ();
        fn update(&mut self, (): (), _: &mut Context<()>) {}
        fn view(&self) -> View<()> {
            column([
                row([label("start", "").height(12), label("tall", "").height(200)])
                    .center_items()
                    .padding(4)
                    .height(32)
                    .width(80),
                label("wide", "").width(200),
            ])
            .center_items()
            .padding(10)
        }
    }
    let ui = Session::new(Layout, 140., 120.);
    let first = ui.node("start").unwrap().bounds;
    assert_eq!((first.x, first.y, first.height), (34., 20., 12.));
    let tall = ui.node("tall").unwrap().bounds;
    assert_eq!((tall.y, tall.height), (14., 24.));
    let wide = ui.node("wide").unwrap().bounds;
    assert_eq!((wide.x, wide.width), (10., 120.));
}

#[test]
fn local_futures_coalesce_cross_thread_wakes_and_disarm_removed_jobs() {
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
        task::{Poll, Waker},
    };
    static POSTS: AtomicUsize = AtomicUsize::new(0);
    #[derive(Default)]
    struct Tasks {
        wakes: Rc<RefCell<Vec<Waker>>>,
        finished: u32,
    }
    impl App for Tasks {
        type Action = ();
        fn start(&mut self, cx: &mut Context<()>) {
            for id in 0..32 {
                let wakes = self.wakes.clone();
                let mut first = true;
                cx.local_for(
                    "request",
                    id,
                    std::future::poll_fn(move |cx| {
                        if std::mem::take(&mut first) {
                            wakes.borrow_mut().push(cx.waker().clone());
                            Poll::Pending
                        } else {
                            Poll::Ready(())
                        }
                    }),
                );
            }
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {
            self.finished += 1;
        }
        fn view(&self) -> View<()> {
            button("active", "Next", ())
        }
    }
    let mut ui = Session::new(Tasks::default(), 800., 600.);
    let notify = || {
        POSTS.fetch_add(1, Relaxed);
    };
    ui.poll_local(notify);
    let wakes = ui.model().wakes.take();
    assert_eq!(wakes.len(), 32);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for w in &wakes {
                w.wake_by_ref();
                w.wake_by_ref();
            }
        });
    });
    assert_eq!(POSTS.load(Relaxed), 1);
    ui.poll_local(notify);
    assert_eq!(ui.model().finished, 32);
    for w in wakes {
        w.wake();
    }
    assert_eq!(POSTS.load(Relaxed), 1);
}

#[test]
fn local_futures_yield_at_deadline_without_starving_siblings_or_polling_replacements() {
    use std::{
        sync::atomic::{AtomicUsize, Ordering::Relaxed},
        time::Instant,
    };
    static POSTS: AtomicUsize = AtomicUsize::new(0);
    struct Burst(Vec<u64>);
    impl App for Burst {
        type Action = u64;
        fn start(&mut self, cx: &mut Context<u64>) {
            for id in 0..4 {
                cx.local_for("request", id, std::future::ready(id));
            }
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            self.0.push(id);
            if id == 0 {
                cx.local_for("request", 1, std::future::ready(10));
            }
        }
        fn view(&self) -> View<u64> {
            button("next", "Next", 1)
        }
    }
    let mut ui = Session::new(Burst(vec![]), 800., 600.);
    for n in 1..=4 {
        ui.poll_local_until(Instant::now(), || {
            POSTS.fetch_add(1, Relaxed);
        });
        assert_eq!(ui.model().0.len(), n);
        assert_eq!(POSTS.load(Relaxed), n.min(3));
    }
    assert_eq!(ui.model().0, [0, 2, 3, 10]);
    ui.poll_local(|| panic!("idle"));
}

#[test]
fn local_futures_share_one_layout_per_poll_without_delaying_updates() {
    struct Replies {
        count: u64,
        seen: u64,
    }
    impl App for Replies {
        type Action = u64;
        fn start(&mut self, cx: &mut Context<u64>) {
            for id in 0..self.count {
                cx.local_for("reply", id, std::future::ready(id));
            }
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            self.seen |= 1 << id;
            cx.focus("active");
        }
        fn view(&self) -> View<u64> {
            button("active", self.seen.to_string(), 0)
        }
    }
    let mut ui = Session::new(Replies { count: 32, seen: 0 }, 800., 600.);
    let start = ui.revision();
    ui.poll_local(|| panic!("no pending work"));
    assert_eq!(ui.model().seen, u64::from(u32::MAX));
    assert_eq!(
        ui.node("active").unwrap().control.name(),
        u32::MAX.to_string()
    );
    assert_eq!(ui.take_focus(), Some("active"));
    assert_eq!(ui.revision() - start, 1);
    ui.poll_local(|| panic!("idle"));
    assert_eq!(ui.revision() - start, 1);
}

#[test]
fn local_futures_apply_cancellation_before_polling_the_next_sibling() {
    #[derive(Default)]
    struct Race(Vec<u64>);
    impl App for Race {
        type Action = u64;
        fn start(&mut self, cx: &mut Context<u64>) {
            for id in 0..2 {
                cx.local_for("task", id, std::future::ready(id));
            }
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            self.0.push(id);
            if id < 2 {
                cx.emit(2);
            } else {
                cx.cancel_local_for("task", 1 - self.0[0]);
            }
        }
        fn view(&self) -> View<u64> {
            button("result", self.0.len().to_string(), 0)
        }
    }
    let mut ui = Session::new(Race::default(), 800., 600.);
    ui.poll_local(|| panic!("losing task should be cancelled"));
    assert!(matches!(ui.model().0.as_slice(), [0 | 1, 2]));
    assert_eq!(ui.node("result").unwrap().control.name(), "2");
}

#[test]
fn captions_preserve_unicode_and_move_long_owned_text() {
    assert!(std::mem::size_of::<Caption>() <= 4 * std::mem::size_of::<usize>());
    for len in 0..=32 {
        let value = format!("{}🍊", "a".repeat(len));
        let borrowed = Caption::from(value.as_str());
        let owned = Caption::from(value.clone());
        assert_eq!(borrowed, owned);
        assert_eq!(borrowed, value.as_str());
        assert_eq!(&owned, value.as_str());
    }
    let mut long = "報告".repeat(32);
    long.reserve(512);
    let ptr = long.as_ptr();
    let caption = Caption::from(long);
    assert_eq!(caption.as_ptr(), ptr);
    assert_eq!(caption.as_str(), "報告".repeat(32));
}

#[test]
fn focus_group_skips_disabled_collapsed_and_unrelated_buttons() {
    struct Menu(Option<Key>);
    impl App for Menu {
        type Action = Key;
        fn view(&self) -> View<Key> {
            let item = |key| button(key, key, key).height(24).focus_group("pages");
            column([
                item("start"),
                item("disabled").enabled(false),
                item("collapsed").height(0),
                item("other").focus_group("links"),
                item("end"),
            ])
        }
        fn update(&mut self, key: Key, _: &mut Context<Key>) {
            self.0 = Some(key);
        }
    }
    let mut ui = Session::new(Menu(None), 320., 320.);
    let revision = ui.revision();
    for (from, input, to) in [
        ("start", Input::Up, "start"),
        ("start", Input::Down, "end"),
        ("end", Input::Home, "start"),
        ("start", Input::End, "end"),
        ("end", Input::Up, "start"),
    ] {
        assert!(ui.input(from, input));
        assert_eq!(ui.take_focus(), Some(to));
    }
    assert!(!ui.input("disabled", Input::Up));
    assert_eq!(ui.revision(), revision);
    assert_eq!(ui.model().0, None);
    assert!(ui.input("end", Input::Activate));
    assert_eq!(ui.model().0, Some("end"));
}

#[test]
fn dialog_keeps_background_selection_separate_from_wrapping_navigation() {
    struct Picker {
        open: bool,
        applied: Vec<u64>,
    }
    impl App for Picker {
        type Action = u64;
        fn view(&self) -> View<u64> {
            column([
                button("launch", "Pick", 0),
                list_box(
                    "rows",
                    "Inbox",
                    Rows::new([Item::new(1, "First"), Item::new(2, "Second")]).unwrap(),
                    |key| key,
                ),
            ])
        }
        fn page_key(&self, ch: char, _: Option<Key>) -> Option<u64> {
            (ch == 's').then_some(10)
        }
        fn dialog_key(&self, ch: char, _: Option<Key>) -> Option<u64> {
            (ch == '/').then_some(9)
        }
        fn dialog(&self, bounds: Rect) -> Option<Dialog<u64>> {
            self.open.then(|| Dialog {
                bounds,
                body: column([
                    input("search", "Find", "", |_| 4).navigates("rows"),
                    list_box(
                        "rows",
                        "Choices",
                        Rows::new([Item::new(1, "A"), Item::new(2, "B")]).unwrap(),
                        |key| key,
                    )
                    .on_extend(|key| key + 10)
                    .wrap_navigation(),
                ]),
                dismiss: 3,
            })
        }
        fn update(&mut self, id: u64, cx: &mut Context<u64>) {
            match id {
                0 => {
                    self.open = true;
                    cx.focus("search");
                }
                3 => {
                    self.open = false;
                    cx.focus("launch");
                }
                15 => cx.focus("launch"),
                _ => self.applied.push(id),
            }
        }
    }
    let mut ui = Session::new(
        Picker {
            open: false,
            applied: Vec::new(),
        },
        640.,
        420.,
    );
    assert!(!ui.dismiss_dialog());
    assert!(ui.input("rows", Input::Up));
    assert_eq!(ui.node("rows").unwrap().selected, Some(1));
    assert!(ui.input("rows", Input::Down));
    assert!(ui.input("launch", Input::Activate));
    assert!(!ui.input("launch", Input::Activate));
    assert_eq!(ui.take_focus(), Some("search"));
    ui.dispatch(15);
    assert_eq!(ui.take_focus(), None);
    assert_eq!(ui.node("rows").unwrap().selected, Some(1));
    assert!(ui.input("search", Input::Up));
    assert!(ui.input("search", Input::Extend));
    assert!(ui.input("search", Input::Down));
    assert!(ui.input("search", Input::Activate));
    assert_eq!(ui.model().applied, [12, 1]);
    assert!(!ui.character('s', Some("rows")));
    assert!(!ui.character('/', Some("search")));
    assert!(!ui.character('/', Some("launch")));
    assert!(ui.character('/', Some("rows")));
    assert_eq!(ui.model().applied, [12, 1, 9]);
    ui.resize(800., 500.);
    assert_eq!(ui.dialog_bounds().unwrap().width, 800.);
    assert!(ui.input("rows", Input::Cancel));
    assert_eq!(ui.take_focus(), Some("launch"));
    assert!(ui.dialog_bounds().is_none());
    assert!(!ui.character('/', Some("rows")));
    assert!(ui.character('s', Some("rows")));
    assert_eq!(ui.model().applied, [12, 1, 9, 10]);
    assert_eq!(ui.node("rows").unwrap().selected, Some(2));
    assert!(!ui.input("search", Input::Activate));
}

#[test]
fn panel_access_keys_require_unambiguous_enabled_targets_and_local_focus() {
    struct Menu(u8);
    impl App for Menu {
        type Action = u8;
        fn page_key(&self, ch: char, _: Option<Key>) -> Option<u8> {
            matches!(ch, 'z' | '7').then_some(7)
        }
        fn update(&mut self, action: u8, _: &mut Context<u8>) {
            self.0 = action;
        }
        fn view(&self) -> View<u8> {
            column([
                editor("draft", "Draft", 1, "", |_| 0),
                document("terminal", "Terminal", TextBuffer::default().snapshot())
                    .on_document_key(|_| 0),
                button("open", "Open", 1).access_key("panel", 'O'),
                button("save", "Save", 2).access_key("panel", 's'),
                button("post", "Post", 3).access_key("panel", 'p'),
                button("paste", "Paste", 4).access_key("panel", 'P'),
                button("exit", "Exit", 5)
                    .access_key("panel", 'x')
                    .enabled(false),
                button("send", "Send", 6).access_key("composer", 'S'),
            ])
        }
    }
    let mut ui = Session::new(Menu(0), 500., 600.);
    let revision = ui.revision();
    for focus in [None, Some("draft"), Some("terminal"), Some("exit")] {
        assert!(!ui.character('s', focus));
    }
    for ch in ['p', 'x', 'z'] {
        assert!(!ui.character(ch, Some("open")));
    }
    assert_eq!(ui.revision(), revision);
    assert!(ui.character('S', Some("open")));
    assert_eq!(ui.model().0, 2);
    assert!(ui.character('s', Some("send")));
    assert_eq!(ui.model().0, 6);
    for focus in ["draft", "terminal"] {
        assert!(!ui.character('z', Some(focus)));
        assert!(!ui.character('7', Some(focus)));
    }
    assert!(ui.character('Z', None));
    assert_eq!(ui.model().0, 7);
    assert!(ui.character('7', None));
}

#[test]
fn number_keys_ignore_editors_disabled_buttons_and_ambiguous_choices() {
    struct Numbers(u8);
    impl App for Numbers {
        type Action = u8;
        fn update(&mut self, action: u8, _: &mut Context<u8>) {
            self.0 = action;
        }
        fn view(&self) -> View<u8> {
            column([
                editor("text", "Answer", 1, "", |_| 0),
                input("search", "Search", "", |_| 0),
                document("terminal", "Terminal", TextBuffer::default().snapshot())
                    .on_document_key(|_| 5),
                document("article", "Article", TextBuffer::default().snapshot()),
                button("one", "First", 1).digit('1'),
                button("two", "Second", 2).digit('2').enabled(false),
                button("three", "Third", 3).digit('3'),
                button("also-three", "Duplicate", 4).digit('3'),
            ])
        }
    }
    let mut ui = Session::new(Numbers(0), 400., 400.);
    let revision = ui.revision();
    assert!(!ui.digit('1', Some("text")));
    assert!(!ui.digit('1', Some("search")));
    assert!(
        !ui.digit('1', Some("terminal")),
        "typing in a terminal must not approve an unrelated prompt"
    );
    assert!(!ui.input("article", Input::DocumentKey(DocumentKey::Text("1".into()))));
    assert!(!ui.digit('2', None));
    assert!(!ui.digit('3', None));
    assert!(!ui.digit('9', None));
    assert_eq!(ui.revision(), revision);
    assert!(ui.input(
        "terminal",
        Input::DocumentKey(DocumentKey::Text("1".into()))
    ));
    assert_eq!(ui.model().0, 5);
    assert!(ui.digit('1', Some("article")));
    assert_eq!(ui.model().0, 1);
}

#[test]
fn file_prompt_is_single_use_and_bound_to_the_initiating_session() {
    struct Picker(Vec<String>);
    #[derive(Clone)]
    enum Message {
        Open,
        Picked(usize),
    }
    impl App for Picker {
        type Action = Message;
        fn view(&self) -> View<Message> {
            button("open", "Open", Message::Open)
        }
        fn update(&mut self, action: Message, cx: &mut Context<Message>) {
            match action {
                Message::Open => {
                    if cx.pick_files("Pick", |files| Message::Picked(files.unwrap().len())) {
                        self.0.push("open".into());
                    }
                }
                Message::Picked(n) => self.0.push(format!("{n}")),
            }
        }
    }
    let window = || Session::new(Picker(Vec::new()), 320., 540.);
    let mut a = window();
    let mut b = window();
    for ui in [&mut a, &mut b] {
        ui.dispatch(Message::Open);
        ui.dispatch(Message::Open);
        assert_eq!(ui.model().0, ["open"]);
    }
    let prompt = a.take_file_prompt().unwrap();
    assert_eq!(prompt.title, "Pick");
    assert!(a.take_file_prompt().is_none());
    assert!(!b.complete(prompt.finish(Ok(vec!["one".into()])).unwrap()));
    let cancel = b.take_file_prompt().unwrap().finish(Ok(vec![])).unwrap();
    assert!(b.complete(cancel));
    assert_eq!(b.model().0, ["open", "0"]);
    b.dispatch(Message::Open);
    let closed = b.take_file_prompt().unwrap();
    drop(b);
    assert!(closed.finish(Ok(vec![])).is_none());
}

#[test]
fn shortcut_focus_follows_the_mounted_control_and_document_input_handler() {
    #[derive(Default)]
    struct Keys {
        received: Vec<Option<ShortcutFocus>>,
    }
    impl App for Keys {
        type Action = Option<ShortcutFocus>;
        fn view(&self) -> View<Self::Action> {
            let doc = document("same", "Log", TextBuffer::default().snapshot());
            match self.received.len() {
                0 => input("same", "Filter", "", |_| None),
                1 => doc,
                2 => doc.on_document_key(|_| None),
                3 => editor("same", "Draft", 1, "", |_| None),
                _ => button("other", "Done", None),
            }
        }
        fn shortcut_press(
            &self,
            _: Shortcut,
            focus: Option<ShortcutFocus>,
            _: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
        ) -> Option<ShortcutPress<Self::Action>> {
            Some(ShortcutPress::Action(focus))
        }
        fn update(&mut self, action: Self::Action, _: &mut Context<Self::Action>) {
            self.received.push(action);
        }
    }

    let mut ui = Session::new(Keys::default(), 320., 100.);
    let primary = Shortcut::character('r', false, false);
    let alt = Shortcut {
        primary: false,
        alt: true,
        ..primary
    };
    let focus = Some("same");
    let read = |_| panic!("shortcut focus should not read the native selection");
    assert!(!ui.shortcut(alt, focus));
    assert!(ui.press_shortcut(primary, focus, 0, false, read));
    assert!(ui.shortcut(alt, focus));
    assert!(!ui.press_shortcut(alt, focus, 0, false, read));
    assert!(ui.shortcut(primary, focus));
    assert!(ui.press_shortcut(primary, focus, 0, false, read));
    assert!(!ui.shortcut(alt, focus));
    assert!(ui.shortcut(primary, focus));
    let text = Some(ShortcutFocus {
        key: "same",
        accepts_text: true,
    });
    let log = Some(ShortcutFocus {
        key: "same",
        accepts_text: false,
    });
    assert_eq!(ui.model().received, [text, log, text, text, None]);
}

#[test]
fn option_arrows_reach_the_app_from_text_while_option_letters_stay_text() {
    struct Keys(Vec<ShortcutKey>);
    impl App for Keys {
        type Action = ShortcutKey;
        fn view(&self) -> View<Self::Action> {
            editor("draft", "Draft", 1, "", |_| ShortcutKey::Tab)
        }
        fn shortcut_press(
            &self,
            key: Shortcut,
            _: Option<ShortcutFocus>,
            _: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
        ) -> Option<ShortcutPress<Self::Action>> {
            Some(ShortcutPress::Action(key.key))
        }
        fn update(&mut self, key: Self::Action, _: &mut Context<Self::Action>) {
            self.0.push(key);
        }
    }
    let mut ui = Session::new(Keys(Vec::new()), 320., 100.);
    let alt = |key| Shortcut {
        primary: false,
        shift: false,
        alt: true,
        key,
    };
    assert!(!ui.shortcut(alt(ShortcutKey::Character('r')), Some("draft")));
    assert!(!ui.shortcut(alt(ShortcutKey::Left), Some("draft")));
    assert!(ui.shortcut(alt(ShortcutKey::Up), Some("draft")));
    assert!(ui.shortcut(alt(ShortcutKey::Down), Some("draft")));
    assert_eq!(ui.model().0, [ShortcutKey::Up, ShortcutKey::Down]);
}

#[test]
fn held_shortcut_tracks_physical_release_without_swallowing_ordinary_repeats() {
    struct Keys(Vec<u8>);
    impl App for Keys {
        type Action = u8;
        fn view(&self) -> View<u8> {
            button("action", "Play", 0)
        }
        fn shortcut_press(
            &self,
            key: Shortcut,
            _: Option<ShortcutFocus>,
            _: &dyn Fn(Key) -> Option<std::ops::Range<usize>>,
        ) -> Option<ShortcutPress<u8>> {
            match key.key {
                ShortcutKey::Character('h') => Some(ShortcutPress::Hold {
                    action: 1,
                    release: Box::new(|_| Some(2)),
                }),
                ShortcutKey::Up => Some(ShortcutPress::Action(3)),
                _ => None,
            }
        }
        fn update(&mut self, n: u8, _: &mut Context<u8>) {
            self.0.push(n);
        }
    }
    let mut ui = Session::new(Keys(Vec::new()), 100., 100.);
    let hold = Shortcut::character('h', true, false);
    let up = Shortcut {
        primary: true,
        key: ShortcutKey::Up,
        shift: false,
        alt: false,
    };
    let read = |_| panic!("unexpected selection read");
    assert!(ui.press_shortcut(hold, None, 4, false, read));
    let revision = ui.revision();
    assert!(ui.press_shortcut(hold, None, 4, true, read));
    assert!(!ui.release_shortcut(ShortcutRelease::Key(5)));
    assert!(!ui.release_shortcut(ShortcutRelease::Alt));
    assert_eq!(ui.revision(), revision);
    assert!(ui.press_shortcut(up, None, 5, true, read));
    assert!(ui.release_shortcut(ShortcutRelease::Shift));
    assert!(!ui.release_shortcut(ShortcutRelease::Key(4)));
    assert!(ui.press_shortcut(hold, None, 4, true, read));
    assert_eq!(ui.model().0, [1, 3, 2]);
    assert!(ui.shortcut(hold, None));
    assert_eq!(ui.model().0, [1, 3, 2, 1, 2]);
    let alt = Shortcut {
        primary: false,
        alt: true,
        ..hold
    };
    assert!(ui.press_shortcut(alt, None, 4, false, read));
    assert!(!ui.release_shortcut(ShortcutRelease::Primary));
    assert!(ui.release_shortcut(ShortcutRelease::Alt));
    assert_eq!(ui.model().0, [1, 3, 2, 1, 2, 1, 2]);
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
fn terminal_wheel_remainder_is_scoped_to_the_document_and_normal_text_keeps_native_scrolling() {
    struct Reader {
        page: TextSnapshot,
        lines: i32,
    }
    impl App for Reader {
        type Action = i32;
        fn view(&self) -> View<i32> {
            column([
                document("article", "Article", TextBuffer::default().snapshot()),
                document("terminal", "Terminal", self.page.clone()).on_document_scroll(17, |n| n),
                button("switch", "Switch", 0),
            ])
        }
        fn update(&mut self, n: i32, _: &mut Context<i32>) {
            if n == 0 {
                self.page = TextBuffer::default().snapshot();
            }
            self.lines += n;
        }
    }
    let mut ui = Session::new(
        Reader {
            page: TextBuffer::default().snapshot(),
            lines: 0,
        },
        500.,
        300.,
    );
    assert!(!ui.scroll_document("article", 1., false));
    assert!(!ui.scroll_document("terminal", f64::NAN, true));
    let revision = ui.revision();
    assert!(ui.scroll_document("terminal", 16., true));
    assert_eq!(ui.revision(), revision);
    assert!(ui.input("switch", Input::Activate));
    assert!(ui.scroll_document("terminal", 1., true));
    assert_eq!(ui.model().lines, 0);
    assert!(ui.scroll_document("terminal", 16., true));
    assert_eq!(ui.model().lines, 1);
    assert!(ui.scroll_document("terminal", -3., false));
    assert_eq!(ui.model().lines, -2);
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
fn commit_preserves_key_identity_across_reorder_replacement_and_dialogs() {
    const KEYS: [Key; 10] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
    struct Page(usize);
    impl App for Page {
        type Action = usize;
        fn view(&self) -> View<usize> {
            let mut order = KEYS;
            if self.0 > 0 {
                order.reverse();
            }
            if self.0 >= 2 {
                order[4] = "replacement";
            }
            let count = if self.0 == 4 { 3 } else { order.len() };
            column(order[..count].iter().map(|&k| button(k, k, self.0 + 1)))
        }
        fn update(&mut self, n: usize, _: &mut Context<usize>) {
            self.0 = n;
        }
        fn dialog(&self, bounds: Rect) -> Option<Dialog<usize>> {
            (self.0 == 5).then(|| Dialog {
                bounds,
                body: button("j", "Close", 6),
                dismiss: 6,
            })
        }
    }
    let mut ui = Session::new(Page(0), 320., 320.);
    for step in 0..=6 {
        assert_eq!(ui.model().0, step);
        for n in ui.nodes() {
            assert!(std::ptr::eq(n, ui.node(n.key).expect("current control")));
        }
        assert!(ui.node("unknown").is_none());
        assert_eq!(ui.node("f").is_some(), step < 2);
        assert_eq!(ui.node("replacement").is_some(), matches!(step, 2 | 3 | 6));
        if step == 5 {
            assert_eq!(ui.node("j").unwrap().control.name(), "Close");
        }
        assert!(ui.input("j", Input::Activate));
    }
}

#[test]
#[should_panic(expected = "duplicate Peel control key: a")]
fn commit_rejects_a_duplicate_in_an_indexed_view() {
    struct Duplicate;
    impl App for Duplicate {
        type Action = ();
        fn view(&self) -> View<()> {
            column(["a", "b", "c", "d", "e", "f", "g", "h", "a"].map(|k| label(k, k)))
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    Session::new(Duplicate, 320., 320.);
}

#[test]
fn commit_tracks_presentation_independently_of_action_and_geometry() {
    struct State(u8);
    impl App for State {
        type Action = u8;
        fn view(&self) -> View<u8> {
            column([
                label("title", "Title"),
                button("go", "Go", self.0 + 1)
                    .enabled(self.0 != 4)
                    .control_style(ControlStyle {
                        accessibility_label: Some(
                            if self.0 < 2 { "Next" } else { "Continue" }.into(),
                        ),
                        centered: self.0 == 3,
                        ..Default::default()
                    }),
                editor("edit", "Edit", 1, "", |_| 0),
            ])
        }
        fn update(&mut self, step: u8, _: &mut Context<u8>) {
            self.0 = step;
        }
    }
    let mut ui = Session::new(State(0), 480., 320.);
    let version = |ui: &Session<State>, key| ui.node(key).unwrap().presentation_revision;
    let initial = ui.revision();
    assert_eq!(version(&ui, "go"), initial);
    assert!(ui.input("go", Input::Activate));
    assert_eq!(version(&ui, "go"), initial, "new action, same native title");
    assert!(ui.input("go", Input::Activate));
    assert_eq!(ui.model().0, 2);
    assert_eq!(version(&ui, "go"), ui.revision(), "accessibility changed");
    ui.dispatch(3);
    assert_eq!(version(&ui, "go"), ui.revision(), "style changed");
    ui.dispatch(4);
    assert_eq!(version(&ui, "go"), ui.revision(), "disabled");
    assert!(!ui.input("go", Input::Activate));
    ui.resize(640., 320.);
    assert_eq!(ui.node("go").unwrap().bounds.width, 640.);
    assert_eq!(version(&ui, "title"), initial);
    assert_eq!(
        version(&ui, "edit"),
        ui.revision(),
        "native editor still reconciles"
    );
}

#[test]
fn radio_group_arrows_select_and_wrap_without_visiting_disabled_or_hidden_buttons() {
    struct Choice(Key, usize);
    impl App for Choice {
        type Action = Key;
        fn view(&self) -> View<Key> {
            let item = |key| button(key, key, key).radio_group("mode", self.0 == key);
            row([
                item("list"),
                item("disabled").enabled(false),
                item("hidden").width(0),
                item("other").radio_group("side", false),
                item("board"),
                item("calendar"),
            ])
        }
        fn update(&mut self, key: Key, _: &mut Context<Key>) {
            self.0 = key;
            self.1 += 1;
        }
    }
    let mut ui = Session::new(Choice("list", 0), 500., 100.);
    for (from, input, to) in [
        ("list", Input::Right, "board"),
        ("board", Input::Home, "list"),
        ("list", Input::Left, "calendar"),
        ("calendar", Input::Right, "list"),
        ("list", Input::End, "calendar"),
        ("calendar", Input::Left, "board"),
        ("list", Input::Activate, "list"),
    ] {
        assert!(ui.input(from, input));
        assert_eq!(ui.take_focus(), Some(to));
        assert_eq!(ui.model().0, to);
    }
    assert!(!ui.input("disabled", Input::Left));
    assert!(!ui.input("board", Input::Up));
    assert!(ui.input("list", Input::Home));
    assert_eq!(ui.model().1, 7);
}

#[test]
fn editor_selection_validates_utf8_ranges_and_external_edits() {
    struct Model;
    impl App for Model {
        type Action = std::ops::Range<usize>;
        fn view(&self) -> View<Self::Action> {
            editor("text", "Input", 1, "🍊 Rust", |_| 0..0)
        }
        fn update(&mut self, range: Self::Action, cx: &mut Context<Self::Action>) {
            cx.focus_selection("text", range);
        }
    }
    let mut ui = Session::new(Model, 200., 80.);
    for range in [
        0..4,
        5..9,
        9..9,
        1..4,
        0..3,
        0..12,
        std::ops::Range { start: 5, end: 4 },
    ] {
        ui.dispatch(range.clone());
        let valid = "🍊 Rust".get(range.clone()).map(|_| range);
        assert_eq!(ui.take_editor_selection(), Some(("text", valid)));
        assert_eq!(ui.take_focus(), None);
    }
    let mut change = edit::TextEdit {
        range: 5..7,
        text: "Rust".into(),
        selection: 5..9,
    };
    assert!(change.transforms("🍊 rs", "🍊 Rust"));
    assert!(!change.transforms("🍊 rs!", "🍊 Rust"));
    assert!(!change.transforms("🍋 rs", "🍊 Rust"));
    assert!(!change.transforms("🍊 rs", "🍊 rust"));
    assert!(!change.transforms("🍊", "🍊 Rust"));
    change.selection = 1..3;
    assert!(!change.transforms("🍊 rs", "🍊 Rust"));
}

#[test]
fn input_style_is_shared_and_preserves_explicit_and_plain_fields() {
    struct Form(u8);

    impl App for Form {
        type Action = u8;
        fn view(&self) -> View<u8> {
            column([
                input("name", "Name", "", |_| 0),
                input("email", "Email", "", |_| 0),
                editor("note", "Notes", 1, "", |_| 0),
                column([input("panel", "Panel", "", |_| 0)]).background(Rgb(1, 2, 3)),
                input("query", "Search", "", |_| 0).plain_field(),
                input("forced", "Fixed", "", |_| 0).control_style(ControlStyle {
                    fill: Some(Rgb(2, 3, 4)),
                    ..Default::default()
                }),
            ])
        }
        fn input_style(&self, multiline: bool, background: Option<Rgb>) -> Option<ControlStyle> {
            Some(ControlStyle {
                fill: Some(background.unwrap_or(Rgb(self.0, u8::from(multiline), 0))),
                ..Default::default()
            })
        }
        fn update(&mut self, value: u8, _: &mut Context<u8>) {
            self.0 = value;
        }
    }

    let mut ui = Session::new(Form(42), 500., 400.);
    let style = |ui: &Session<Form>, key| match &ui.node(key).unwrap().control {
        Control::Field { style, .. } | Control::Editor { style, .. } => style.clone(),
        _ => unreachable!(),
    };
    let name = style(&ui, "name").unwrap();
    assert_eq!(name.fill, Some(Rgb(42, 0, 0)));
    assert!(std::rc::Rc::ptr_eq(&name, &style(&ui, "email").unwrap()));
    assert_eq!(style(&ui, "note").unwrap().fill, Some(Rgb(42, 1, 0)));
    assert_eq!(style(&ui, "panel").unwrap().fill, Some(Rgb(1, 2, 3)));
    ui.resize(550., 410.);
    assert!(std::rc::Rc::ptr_eq(&name, &style(&ui, "name").unwrap()));
    ui.dispatch(7);
    assert_eq!(style(&ui, "name").unwrap().fill, Some(Rgb(7, 0, 0)));
    assert_eq!(style(&ui, "note").unwrap().fill, Some(Rgb(7, 1, 0)));
    assert_eq!(style(&ui, "forced").unwrap().fill, Some(Rgb(2, 3, 4)));
    assert!(style(&ui, "query").is_none());
}

#[test]
fn disclosure_headers_toggle_without_opening_and_never_match_search() {
    #[derive(Clone, Debug, PartialEq)]
    enum Action {
        Open(u64),
        Toggle(u64),
        Menu(u64),
        Check(u64),
    }
    struct Shelves {
        open: bool,
        log: Vec<Action>,
        active: u64,
    }
    impl Shelves {
        fn rows(&self) -> Rows {
            let menu = [RowCommand {
                key: "pin",
                label: "Pin".into(),
            }];
            let mut items = vec![
                Item::new(1, "First").context_menu(menu.clone()),
                Item::new(99, "Settled (1)")
                    .disclosure(self.open)
                    .context_menu(menu)
                    .checked(false),
            ];
            if self.open {
                items.push(Item::new(2, "Second"));
            }
            Rows::new(items).unwrap()
        }
    }
    impl App for Shelves {
        type Action = Action;
        fn view(&self) -> View<Action> {
            list_box("rows", "Threads", self.rows(), |id| {
                if id == 99 {
                    Action::Toggle(id)
                } else {
                    Action::Open(id)
                }
            })
            .on_context_menu(|id, _| Action::Menu(id))
            .on_check(|id, _| Action::Check(id))
            .active_row(self.active)
        }
        fn update(&mut self, action: Action, _: &mut Context<Action>) {
            if let Action::Toggle(_) = action {
                self.open = !self.open;
            }
            if let Action::Open(id) = action {
                self.active = id;
            }
            self.log.push(action);
        }
    }
    let rows = Shelves {
        open: false,
        log: Vec::new(),
        active: 1,
    }
    .rows();
    let header = &rows.items()[1];
    assert!(header.is_disclosure() && rows.has_disclosures());
    assert!(header.commands.is_none() && header.checked.is_none());
    assert_eq!(header.primary_text(), "Settled (1)  ▸");
    let mut search = rows.searchable(|t| t.to_lowercase(), |item| item.label.to_string());
    assert!(search.set_query("settled"));
    assert!(search.rows().items().is_empty());
    assert!(search.set_query("first"));
    assert_eq!(search.rows().items().len(), 1);

    let mut ui = Session::new(
        Shelves {
            open: false,
            log: Vec::new(),
            active: 1,
        },
        320.,
        200.,
    );
    let selected = |ui: &Session<Shelves>| ui.node("rows").unwrap().selected;
    assert_eq!(selected(&ui), Some(1));
    assert!(ui.input("rows", Input::Down));
    assert_eq!(selected(&ui), Some(99), "the keyboard lands on headers");
    assert!(ui.input("rows", Input::Activate));
    assert!(ui.model().open);
    assert_eq!(selected(&ui), Some(99), "Return keeps the header");
    assert!(ui.input("rows", Input::ToggleCheck));
    assert!(!ui.model().open);
    assert_eq!(selected(&ui), Some(99));
    assert!(!ui.input("rows", Input::ContextMenu(99, "pin")));
    assert!(!ui.input("rows", Input::Check(99, true)));
    assert!(!ui.input("rows", Input::DoubleClick(99)));
    assert!(!ui.input("rows", Input::EditRow));
    assert!(ui.input("rows", Input::Open(99)));
    assert!(ui.model().open);
    assert_eq!(selected(&ui), Some(1), "a click leaves the active row");
    assert_eq!(
        ui.model().log,
        [Action::Toggle(99), Action::Toggle(99), Action::Toggle(99)]
    );
    assert!(ui.input("rows", Input::Open(2)));
    assert_eq!(ui.model().log.last(), Some(&Action::Open(2)));
}
