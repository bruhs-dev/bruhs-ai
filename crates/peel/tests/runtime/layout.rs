use peel::*;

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
fn exact_heights_place_the_next_row_on_a_half_point() {
    struct HalfPoints;
    impl App for HalfPoints {
        type Action = ();
        fn view(&self) -> View<()> {
            column([
                label("title", "Title").exact_height(19.5),
                label("card", "Card").height(40),
            ])
            .gap(8)
        }
        fn update(&mut self, _: (), _: &mut Context<()>) {}
    }
    let ui = Session::new(HalfPoints, 200., 200.);
    let title = ui.node("title").unwrap().bounds;
    let card = ui.node("card").unwrap().bounds;
    assert_eq!((title.y, title.height), (0., 19.5));
    assert_eq!((card.y, card.height), (27.5, 40.));
}
