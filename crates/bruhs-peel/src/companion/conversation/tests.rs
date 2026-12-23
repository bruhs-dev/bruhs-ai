use super::*;

struct Notice {
    width: f64,
    phone: bool,
    key: Key,
    text: &'static str,
    draft_failure: bool,
}

impl App for Notice {
    type Action = Action;
    fn view(&self) -> View<Action> {
        let bounds = Rect {
            width: self.width,
            height: 844.,
            ..Default::default()
        };
        column([
            composer_notice(
                self.phone,
                ThemeMode::Light,
                self.key,
                self.text,
                self.draft_failure,
                bounds,
            ),
            spacer(),
        ])
        .gap(0)
    }
    fn update(&mut self, _: Action, _: &mut Context<Action>) {}
}

#[test]
fn composer_notice_retains_the_saved_draft_error_and_desktop_labels() {
    for (phone, key, draft_failure) in [
        (true, "draft-mode", true),
        (false, "draft-mode", true),
        (false, "command-notice", false),
    ] {
        let text = "Couldn’t save this draft.";
        let ui = Session::new(
            Notice {
                width: 390.,
                phone,
                key,
                text,
                draft_failure,
            },
            390.,
            844.,
        );
        let label = ui.node(key).unwrap();
        assert_eq!(label.control.name(), text);
        assert_eq!(ui.node("draft-error-icon").is_some(), phone);
        if !phone {
            assert_eq!(label.bounds.height, 48.);
            assert!(matches!(&label.control, Control::Label { style: None, .. }));
        }
    }
}

#[test]
fn phone_composer_notice_fits_offline_and_read_only_messages() {
    for (key, text) in [
        ("draft-mode", "Computer offline. You can queue a reply."),
        (
            "command-notice",
            "Couldn’t confirm delivery. Check your computer.",
        ),
    ] {
        let height = |width| {
            let ui = Session::new(
                Notice {
                    width,
                    phone: true,
                    key,
                    text,
                    draft_failure: false,
                },
                width,
                844.,
            );
            let label = ui.node(key).unwrap();
            assert_eq!(label.control.name(), text);
            let Control::Label {
                style: Some(style), ..
            } = &label.control
            else {
                panic!("offline composer notice ignores the readable banner layout")
            };
            assert!(style.wrap_label);
            assert!(label.bounds.x >= 32. && label.bounds.x + label.bounds.width <= width - 16.);
            assert!(label.bounds.height >= f64::from(style.text.size));
            label.bounds.height
        };
        assert!(height(290.) > height(740.));
    }
}

#[test]
fn phone_pin_error_has_a_readable_alert() {
    struct Failure(bool);
    impl App for Failure {
        type Action = Action;
        fn view(&self) -> View<Action> {
            let bounds = Rect {
                width: 280.,
                height: 700.,
                ..Default::default()
            };
            column([pin_notice(self.0, ThemeMode::Light, bounds), spacer()]).gap(0)
        }
        fn update(&mut self, _: Action, _: &mut Context<Action>) {}
    }
    for phone in [false, true] {
        let ui = Session::new(Failure(phone), 280., 700.);
        let label = ui.node("pin-error").unwrap();
        assert_eq!(label.control.name(), "Couldn’t update the pin.");
        if phone {
            let Control::Label {
                style: Some(style), ..
            } = &label.control
            else {
                panic!("pin failure lacks an accessible alert layout");
            };
            assert!(style.wrap_label);
            assert!(ui.node("pin-error-icon").is_some());
            assert!(label.bounds.height >= f64::from(style.text.size));
            assert!(label.bounds.x >= 32.);
        } else {
            assert_eq!(label.bounds.height, 32.);
            assert!(matches!(&label.control, Control::Label { style: None, .. }));
        }
    }
}
