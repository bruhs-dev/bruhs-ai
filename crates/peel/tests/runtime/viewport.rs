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
