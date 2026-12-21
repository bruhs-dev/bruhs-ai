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
