use crate::{button, column, label, row, secure_input, App, Context, Role, SecretText, Session};

#[derive(Default)]
struct Card {
    pressed: bool,
    shown: bool,
    error: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Toggle,
    Reveal,
    Value(SecretText),
}

impl App for Card {
    type Action = Action;
    fn view(&self) -> crate::View<Action> {
        let mut items = vec![
            row([
                secure_input("value", "Enter privately", 0, Action::Value).show_secret(self.shown),
                button(
                    "reveal",
                    if self.shown { "Hide" } else { "Show" },
                    Action::Reveal,
                ),
            ])
            .height(32),
            button("keep", "Keep full thread", Action::Toggle)
                .toggled(self.pressed)
                .height(32),
        ];
        if self.error {
            items.push(
                column([label("error", "Enter a credential to continue.").height(19)])
                    .alert("error-alert", "Enter a credential to continue.")
                    .height(19),
            );
        }
        column([column(items)
            .gap(8)
            .padding(12)
            .accessibility_group("card", "Private credential request")
            .height(180)])
    }
    fn update(&mut self, action: Action, _: &mut Context<Action>) {
        match action {
            Action::Toggle => self.pressed = !self.pressed,
            Action::Reveal => self.shown = !self.shown,
            Action::Value(_) => self.error = true,
        }
    }
}

#[test]
fn a_group_node_sits_behind_its_controls_and_names_their_group() {
    let ui = Session::new(Card::default(), 300., 300.);
    let keys: Vec<_> = ui.nodes().iter().map(|node| node.key).collect();
    assert_eq!(keys, ["card", "value", "reveal", "keep"]);
    let card = ui.node("card").unwrap();
    assert_eq!(card.control.role(), Role::Group);
    assert_eq!(card.control.name(), "Private credential request");
    assert!(!card.control.group().unwrap().alert);
    assert_eq!(card.group, None);
    assert_eq!(card.bounds.height, 180.);
    for key in ["value", "reveal", "keep"] {
        let node = ui.node(key).unwrap();
        assert_eq!(node.group, Some("card"), "{key}");
        assert!(card.bounds.contains(node.bounds.x, node.bounds.y), "{key}");
    }
}

#[test]
fn an_alert_nests_inside_its_group() {
    let mut ui = Session::new(Card::default(), 300., 300.);
    assert!(ui.input("value", crate::Input::Secret(SecretText::from("x"))));
    let alert = ui.node("error-alert").unwrap();
    assert!(alert.control.group().unwrap().alert);
    assert_eq!(alert.group, Some("card"));
    assert_eq!(ui.node("error").unwrap().group, Some("error-alert"));
}

#[test]
fn a_toggle_reports_its_pressed_state_and_presses_like_a_button() {
    let mut ui = Session::new(Card::default(), 300., 300.);
    let keep = ui.node("keep").unwrap();
    assert_eq!(keep.control.toggled(), Some(false));
    assert_eq!(keep.control.role(), Role::Button);
    let before = keep.presentation_revision;
    assert_eq!(ui.node("reveal").unwrap().control.toggled(), None);
    assert!(ui.input("keep", crate::Input::Activate));
    let keep = ui.node("keep").unwrap();
    assert_eq!(keep.control.toggled(), Some(true));
    assert_ne!(keep.presentation_revision, before);
}

#[test]
fn show_secret_changes_the_mask_without_carrying_the_value() {
    let mut ui = Session::new(Card::default(), 300., 300.);
    let field = ui.node("value").unwrap();
    assert!(field.control.is_secure());
    assert!(!field.control.secure_shown());
    assert!(ui.input("reveal", crate::Input::Activate));
    let field = ui.node("value").unwrap();
    assert!(field.control.is_secure());
    assert!(field.control.secure_shown());
    assert_eq!(field.control.secure_clear(), Some(0));
    let crate::Control::Field { value, .. } = &field.control else {
        panic!("field")
    };
    assert!(value.is_empty());
}

#[test]
fn a_checkbox_reports_its_state_apart_from_a_pressed_toggle() {
    struct Options(bool);
    impl App for Options {
        type Action = ();
        fn view(&self) -> crate::View<()> {
            column([
                button("include", "Include saved values", ()).checked(self.0),
                button("pressed", "Keep full thread", ()).toggled(self.0),
                button("plain", "Close", ()),
            ])
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {
            self.0 = !self.0;
        }
    }
    let mut ui = Session::new(Options(false), 300., 300.);
    let include = ui.node("include").unwrap();
    assert!(include.control.is_checkbox());
    assert_eq!(include.control.toggled(), Some(false));
    let before = include.presentation_revision;
    assert!(!ui.node("pressed").unwrap().control.is_checkbox());
    assert!(!ui.node("plain").unwrap().control.is_checkbox());
    assert!(ui.input("include", crate::Input::Activate));
    let include = ui.node("include").unwrap();
    assert_eq!(include.control.toggled(), Some(true));
    assert_ne!(include.presentation_revision, before);
}

#[test]
fn a_row_dropped_on_a_list_inside_a_group_reaches_that_list() {
    use crate::{list_box, Item, Key, RowPointer, Rows};
    struct Board(Vec<(u64, Key)>);
    impl App for Board {
        type Action = (u64, Key);
        fn view(&self) -> crate::View<(u64, Key)> {
            row(["todo", "done"].map(|key| {
                let rows = if key == "todo" {
                    Rows::new([Item::new(7, "Review")]).unwrap()
                } else {
                    Rows::default()
                };
                column([list_box(key, key, rows, |id| (id, "open"))
                    .on_row_drop("tasks", |id, to| (id, to))])
                .padding(6)
                .accessibility_group(
                    if key == "todo" {
                        "todo-group"
                    } else {
                        "done-group"
                    },
                    key,
                )
            }))
        }
        fn update(&mut self, action: (u64, Key), _: &mut Context<(u64, Key)>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Board(Vec::new()), 400., 200.);
    let done = ui.node("done").unwrap().bounds;
    let (x, y) = (done.x + 20., done.y + 20.);
    assert_eq!(ui.node("done").unwrap().group, Some("done-group"));
    assert!(ui.row_pointer(RowPointer::Press("todo", 7, 20., 20.)));
    assert!(ui.row_pointer(RowPointer::Move(x, y)));
    assert_eq!(ui.row_drop_target().map(|(key, _)| key), Some("done"));
    assert!(ui.row_pointer(RowPointer::Release(x, y)));
    assert_eq!(ui.model().0, [(7, "done")]);
}

#[test]
fn disabled_fields_ignore_input_and_can_be_reenabled_in_place() {
    use crate::{input, Input};

    struct Form(bool);
    impl App for Form {
        type Action = bool;
        fn view(&self) -> crate::View<bool> {
            column([
                input("name", "Name", "", |_| false)
                    .on_submit(false)
                    .enabled(self.0),
                secure_input("token", "Credential", 0, |_| false).enabled(self.0),
                button("enable", "Enable", true),
            ])
        }
        fn update(&mut self, enabled: bool, _: &mut Context<bool>) {
            self.0 = enabled;
        }
    }
    let mut form = Session::new(Form(false), 300., 160.);
    assert!(!form.input("name", Input::Edit("ignored".into())));
    assert!(!form.input("name", Input::Activate));
    assert!(!form.input("token", Input::Secret(SecretText::from("ignored"))));
    assert!(form.input("enable", Input::Activate));
    assert!(form.node("name").unwrap().control.is_enabled());
    assert!(form.input("name", Input::Edit("accepted".into())));
    assert!(!form.node("token").unwrap().control.is_enabled());
    assert!(form.input("enable", Input::Activate));
    assert!(form.input("token", Input::Secret(SecretText::from("accepted"))));
    assert!(!form.input("name", Input::Activate));
}

#[test]
fn arrow_actions_nudge_only_enabled_fields_that_opt_in() {
    use crate::{input, list_box, Input, Item, Rows};

    struct Form(Vec<i32>);
    impl App for Form {
        type Action = i32;
        fn view(&self) -> crate::View<i32> {
            column([
                input("count", "Attendees", "2", |_| 0)
                    .on_arrows(1, -1)
                    .on_submit(2)
                    .on_blur(3),
                input("delay", "Delay", "60", |_| 0)
                    .on_arrows(5, -5)
                    .enabled(false),
                input("title", "Title", "", |_| 0),
                input("find", "Find", "", |_| 0)
                    .on_arrows(9, -9)
                    .navigates("choices"),
                list_box(
                    "choices",
                    "Choices",
                    Rows::new([Item::new(1, "A"), Item::new(2, "B")]).unwrap(),
                    |_| 4,
                ),
            ])
        }
        fn update(&mut self, action: i32, _: &mut Context<i32>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Form(Vec::new()), 320., 360.);
    assert!(!ui.input("title", Input::Up));
    assert!(!ui.input("delay", Input::Down));
    assert!(ui.input("count", Input::Up));
    assert!(ui.input("count", Input::Down));
    assert!(ui.input("count", Input::Activate));
    assert!(ui.input("count", Input::Blur));
    assert!(ui.input("find", Input::Down));
    assert!(ui.input("find", Input::Activate));
    assert_eq!(ui.model().0, [1, -1, 2, 3, 4]);
}

#[test]
fn adjustable_drawings_opt_in_and_replace_values_without_probing_the_handler() {
    use crate::{drawing, Control, Drawing};
    let plot = || {
        drawing(
            "graph",
            "By provider",
            Drawing {
                background: [0; 4],
                items: Default::default(),
            },
            |_| -> Option<()> { panic!("synthesized input during layout") },
        )
    };
    let value = |mut view: crate::View<()>| {
        let Some(Control::Canvas {
            drawing: Some(layer),
            name,
            ..
        }) = view.control_mut()
        else {
            panic!("interactive drawing");
        };
        assert_eq!(name, "By provider");
        layer.adjustable_value.clone()
    };
    assert_eq!(value(plot()), None);
    assert_eq!(
        value(plot().adjustable_drawing("Mon").adjustable_drawing("Tue")).as_deref(),
        Some("Tue")
    );
}

#[test]
#[should_panic(expected = "adjustable_drawing requires an interactive drawing")]
fn ordinary_labels_cannot_claim_adjustable_drawing_actions() {
    let _ = label::<()>("title", "Chart").adjustable_drawing("Mon");
}

#[test]
fn blur_actions_only_fire_for_editors_that_opt_in() {
    use crate::{editor, Input};

    struct Form(Vec<i32>);
    impl App for Form {
        type Action = i32;
        fn view(&self) -> crate::View<i32> {
            column([
                editor("default", "Default", 0, "", |_| 0),
                editor("reply", "Reply", 1, "", |_| 1).on_blur(2),
            ])
        }
        fn update(&mut self, action: i32, _: &mut Context<i32>) {
            self.0.push(action);
        }
    }
    let mut ui = Session::new(Form(Vec::new()), 320., 360.);
    assert!(!ui.input("default", Input::Blur));
    assert!(ui.input("reply", Input::Edit("Hello".into())));
    assert!(ui.input("reply", Input::Blur));
    assert_eq!(ui.model().0, [1, 2]);
}

#[test]
fn horizontal_rows_wrap_on_flat_hosts_and_keep_vertical_areas_independent() {
    struct Grid(bool);
    impl App for Grid {
        type Action = ();
        fn view(&self) -> crate::View<()> {
            column([
                row(["first", "second", "third", "fourth"].map(|key| button(key, key, ())))
                    .gap(12)
                    .column_strip("strip", 796, 2, self.0)
                    .scroll_label("Columns"),
                column([button("low", "Lower", ())]).scroll_y("sidebar", 480),
            ])
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    let flat = Session::new(Grid(true), 420., 400.);
    assert!(flat.scroll_areas().is_empty());
    assert!(flat.node("third").unwrap().bounds.y > flat.node("first").unwrap().bounds.y);
    assert!(flat.node("fourth").unwrap().bounds.x < 420.);
    let mut vertical = Session::with_scroll_areas(Grid(false), 420., 400.);
    assert_eq!(vertical.scroll_areas().len(), 1);
    assert_eq!(vertical.scroll_areas()[0].key, "sidebar");
    assert_eq!(
        vertical.node("third").unwrap().bounds,
        flat.node("third").unwrap().bounds
    );
    vertical.resize(796., 400.);
    assert_eq!(vertical.node("fourth").unwrap().bounds.x, 606.);
    let mut native = Session::with_scroll_areas(Grid(true), 420., 400.);
    assert_eq!(native.scroll_areas().len(), 2);
    let area = native.scroll_areas()[0];
    assert_eq!(area.content_width, 796.);
    assert_eq!(area.content_height, area.viewport.height);
    assert_eq!(native.node("fourth").unwrap().bounds.x, 606.);
    assert_eq!(native.node("first").unwrap().bounds.width, 190.);
    native.set_scroll_offset("strip", 1000.);
    native.set_scroll_offset("sidebar", 1000.);
    assert_eq!(native.scroll_offset("strip"), Some(376.));
    assert_eq!(native.scroll_offset("sidebar"), Some(284.));
    native.resize(796., 400.);
    assert_eq!(native.scroll_areas().len(), 1);
    assert_eq!(native.scroll_offset("strip"), None);
    assert_eq!(native.scroll_offset("sidebar"), Some(284.));
}

#[test]
fn horizontal_and_vertical_areas_translate_button_anchors_on_their_own_axis() {
    struct Areas(Option<crate::Rect>);
    impl App for Areas {
        type Action = ();
        fn view(&self) -> crate::View<()> {
            column([
                row([button("left", "Left", ()), button("right", "Right", ())])
                    .gap(0)
                    .column_strip("strip", 600, 1, true),
                column([
                    button("top", "Top", ()).height(300),
                    button("bottom", "Bottom", ()).height(300),
                ])
                .gap(0)
                .scroll_y("plane", 600),
            ])
            .gap(0)
        }
        fn update(&mut self, (): (), cx: &mut Context<()>) {
            self.0 = cx.button_anchor();
        }
    }
    let mut ui = Session::with_scroll_areas(Areas(None), 300., 400.);
    ui.set_scroll_offset("strip", 250.);
    ui.set_scroll_offset("plane", 275.);
    assert!(ui.input("right", crate::Input::Activate));
    let right = ui.model().0.unwrap();
    assert_eq!((right.x, right.y), (50., 0.));
    assert!(ui.input("bottom", crate::Input::Activate));
    let bottom = ui.model().0.unwrap();
    assert_eq!((bottom.x, bottom.y), (0., 225.));
}

#[test]
fn reused_area_forgets_old_axis_and_nested_strips_still_wrap() {
    struct Grid(bool);
    impl App for Grid {
        type Action = ();
        fn view(&self) -> crate::View<()> {
            let strip = row(["a", "b", "c", "d"].map(|key| button(key, key, ())))
                .column_strip("area", 800, 2, true);
            if self.0 {
                strip
            } else {
                column([strip]).scroll_y("area", 800)
            }
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {
            self.0 = !self.0
        }
    }
    let mut ui = Session::with_scroll_areas(Grid(true), 400., 400.);
    ui.set_scroll_offset("area", 125.);
    assert!(ui.input("a", crate::Input::Activate));
    assert_eq!(ui.scroll_areas().len(), 1);
    assert_eq!(ui.scroll_offset("area"), None);
    assert!(ui.node("c").unwrap().bounds.y > ui.node("a").unwrap().bounds.y);
    ui.set_scroll_offset("area", 110.);
    assert!(ui.input("a", crate::Input::Activate));
    assert_eq!(ui.scroll_offset("area"), None);
    assert_eq!(
        ui.node("c").unwrap().bounds.y,
        ui.node("a").unwrap().bounds.y
    );
}

#[test]
fn a_name_survives_a_style_set_after_it() {
    use crate::{ControlStyle, View};
    struct Page;
    impl App for Page {
        type Action = ();
        fn view(&self) -> View<()> {
            let quiet = || ControlStyle {
                leading: true,
                ..Default::default()
            };
            column([
                button("delete", "Delete", ())
                    .accessibility("Delete meeting note")
                    .control_style(quiet()),
                label("count", "3")
                    .accessibility("3 linked records")
                    .control_style(quiet()),
                button("rename", "Rename", ())
                    .accessibility("Old name")
                    .control_style(ControlStyle {
                        accessibility_label: Some("New name".into()),
                        ..quiet()
                    }),
            ])
        }
        fn update(&mut self, _: (), _: &mut Context<()>) {}
    }
    let ui = Session::new(Page, 300., 300.);
    let named = |key| {
        let node = ui.nodes().iter().find(|node| node.key == key).unwrap();
        node.control.accessibility_label().map(str::to_owned)
    };
    assert_eq!(named("delete").as_deref(), Some("Delete meeting note"));
    assert_eq!(named("count").as_deref(), Some("3 linked records"));
    assert_eq!(named("rename").as_deref(), Some("New name"));
}
