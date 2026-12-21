use super::*;
use bruhs_models::agent_extensions::{QuotaWindow, UsageManagementPage};
use peel::{Control, Input, Session};
use std::sync::Mutex;

struct Fixture {
    id: Uuid,
    calls: Arc<Mutex<Vec<String>>>,
}
impl LimitHost for Fixture {
    fn sources(&self) -> Result<UsageSources, String> {
        let calls = self.calls.clone();
        Ok(UsageSources {
            hubs: vec![("Orchard".into(), "https://orchard.invalid".into())],
            sources: vec![("fixture".into(), "Test vault".into())],
            valid_url: |v| v == "https://new.invalid",
            valid_reference: |v| v == "op://vault/item/key",
            apply: Arc::new(move |edit| {
                let event = match edit {
                    HubEdit::Remove(0) => "remove",
                    HubEdit::Save {
                        url,
                        key: UsageKey::Device(token),
                        ..
                    } if url == "https://new.invalid" && token.expose() == "canary" => "device",
                    HubEdit::Save {
                        key: UsageKey::Reference { source, reference },
                        ..
                    } if source == "fixture" && reference == "op://vault/item/key" => "reference",
                    _ => return Err("Unexpected source".into()),
                };
                calls.lock().unwrap().push(event.into());
                Ok(())
            }),
        })
    }
    fn read(
        &self,
        env: Option<&str>,
        provider: Option<&str>,
    ) -> Result<UsageLimitSnapshot, String> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("{env:?} {provider:?}"));
        let mut accounts = vec![];
        for (name, used) in [("A", 80.), ("B", 20.)] {
            let email = format!("{name}@example.invalid");
            accounts.push(UsageLimitAccount {
                provider: "Codex".into(),
                label: email.clone(),
                email: Some(email),
                workspace: Some("Orchard".into()),
                on_device: true,
                via: vec![],
                zero_spend_cap: false,
                plan: Some("Pro".into()),
                sources: vec![],
                windows: vec![QuotaWindow {
                    window_id: None,
                    provider: "Codex".into(),
                    account: name.into(),
                    name: "Session".into(),
                    used_percent: used,
                    duration_minutes: Some(300),
                    resets_at: Some(now() + 3600),
                    observed_at: now() - 60,
                }],
                credits: 1,
                reset: Some(UsageCreditChoice {
                    handle: self.id,
                    hub: "Fixture".into(),
                    expires: 0,
                }),
            });
        }
        Ok(UsageLimitSnapshot {
            accounts,
            providers: vec!["Codex".into()],
            environments: vec!["Lab".into()],
            notices: vec![],
            external: [
                "file:///fixture",
                "https://a:b@fixture.invalid",
                "https://fixture.invalid/usage",
            ]
            .into_iter()
            .map(|url| UsageManagementPage {
                label: "External".into(),
                url: url.into(),
                sources: vec![],
            })
            .collect(),
        })
    }
    fn redeem(&self, handle: Uuid) -> Result<String, String> {
        assert_eq!(handle, self.id);
        self.calls.lock().unwrap().push("redeem".into());
        Ok("Reset complete".into())
    }
    fn manage(&self, url: &str) -> bool {
        self.calls.lock().unwrap().push(url.into());
        true
    }
}
fn open() -> (Session<Sidebar>, Arc<Fixture>) {
    let host = Arc::new(Fixture {
        id: Uuid::new_v4(),
        calls: Arc::default(),
    });
    let mut model = Sidebar::fixture();
    model.dock.usage.attach_limits(Some(host.clone()));
    model.dock.usage.load = Some(Arc::new(|_| Ok(Default::default())));
    let mut ui = Session::new(model, 410., 600.);
    assert!(ui.take_requests().iter().all(|r| r.delay().is_some()));
    assert!(ui.input("usage", Input::Activate));
    finish(&mut ui);
    (ui, host)
}
fn finish(ui: &mut Session<Sidebar>) {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    let result = requests.pop().unwrap().run().unwrap();
    assert!(ui.complete(result));
}
fn items(ui: &Session<Sidebar>, key: &str) -> Vec<Item> {
    let Control::List { rows, .. } = &ui.node(key).unwrap().control else {
        panic!()
    };
    rows.items().to_vec()
}
fn text(ui: &Session<Sidebar>) -> String {
    let Control::Document { text, .. } = &ui.node(DETAIL).unwrap().control else {
        panic!()
    };
    text.text()
}

#[test]
fn usage_limits_pool_accounts_keep_emails_private_and_confirm_the_exact_credit_once() {
    let (mut ui, host) = open();
    let rows = items(&ui, LIST);
    assert_eq!(rows.len(), 3);
    assert!(
        rows[0].label.contains("50% left in pool"),
        "{}",
        rows[0].label
    );
    assert!(!rows[0].detail.as_ref().unwrap().contains('@'));
    assert_eq!(rows[0].trailing.as_deref(), Some("20% left"));
    assert!(ui.input(LIST, Input::Open(rows[0].id)));
    assert!(text(&ui).contains("Orchard"));
    assert!(!text(&ui).contains('@'));
    assert!(ui.input("usage-limit-email", Input::Activate));
    assert!(text(&ui).contains("A@example.invalid"));
    assert!(ui.input("usage-limit-review", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(ui.node(DETAIL).is_some());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("usage-limit-review", Input::Activate));
    assert!(ui.input("usage-limit-confirm", Input::Activate));
    assert!(!ui.input("usage-limit-confirm", Input::Activate));
    assert!(!ui.input("usage-close", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert!(!ui.character('t', Some("usage-close")));
    finish(&mut ui);
    finish(&mut ui);
    assert_eq!(
        host.calls.lock().unwrap().as_slice(),
        ["None None", "redeem", "None None"]
    );
    assert!(!ui.input(LIST, Input::Open(rows[0].id)));
    assert!(ui.node(DETAIL).is_none());
    let next = items(&ui, LIST);
    assert!(ui.input(LIST, Input::Open(next[2].id)));
    finish(&mut ui);
    assert_eq!(
        host.calls.lock().unwrap().last().unwrap(),
        "https://fixture.invalid/usage"
    );
}

#[test]
fn usage_limits_filter_drops_late_responses_and_keeps_history_controls_separate() {
    let (mut ui, host) = open();
    assert!(ui.input("usage-refresh", Input::Activate));
    let stale = ui.take_requests().pop().unwrap().run().unwrap();
    assert!(ui.input("usage-limit-environment", Input::Activate));
    assert!(!ui.character('c', Some(FILTER)));
    let lab = items(&ui, FILTER)[1].id;
    assert!(ui.input(FILTER, Input::Open(lab)));
    assert!(!ui.complete(stale));
    finish(&mut ui);
    assert!(ui.input("usage-limit-provider", Input::Activate));
    let codex = items(&ui, FILTER)[1].id;
    assert!(ui.input(FILTER, Input::Open(codex)));
    finish(&mut ui);
    assert_eq!(
        host.calls.lock().unwrap().last().unwrap(),
        "Some(\"Lab\") Some(\"Codex\")"
    );
    assert!(ui.character('t', Some("usage-close")));
    finish(&mut ui);
    assert!(ui.node("usage-body").is_some());
    assert!(ui.character('l', Some("usage-close")));
    finish(&mut ui);
    assert_eq!(
        ui.node("usage-limit-provider").unwrap().control.name(),
        "Codex"
    );
}

#[test]
fn usage_limits_card_preserves_label_contrast_in_both_appearances() {
    use bruhs_ui::tokens::ThemeMode;
    use peel::{App, Rgb, Theme};
    struct Card(Rows, Theme);
    impl App for Card {
        type Action = ();
        fn view(&self) -> View<()> {
            self.0.cell(0, self.1).unwrap()
        }
        fn update(&mut self, (): (), _: &mut Context<()>) {}
    }
    fn luminance(Rgb(r, g, b): Rgb) -> f64 {
        let linear = |v| {
            let x = f64::from(v) / 255.;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }
    let (ui, _) = open();
    let Control::List { rows, .. } = &ui.node(LIST).unwrap().control else {
        panic!()
    };
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        let theme = appearance::theme_for(mode);
        let card = Session::new(Card(rows.clone(), theme), 342., 88.);
        let bg = luminance(
            card.backgrounds()
                .iter()
                .find(|bg| bg.bounds.height > 60.)
                .unwrap()
                .color,
        );
        for label in [theme.heading, theme.body, theme.secondary] {
            let fg = luminance(label.foreground.unwrap());
            let ratio = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
            assert!(ratio >= 4.5, "usage card text lost contrast: {ratio:.2}");
        }
        assert!(card.node("limit-left").unwrap().bounds.width >= 80.);
    }
}

#[test]
fn usage_limits_wide_view_groups_accounts_and_preserves_disclosure_focus() {
    let mut model = Sidebar::fixture();
    let host = Arc::new(Fixture {
        id: Uuid::new_v4(),
        calls: Arc::default(),
    });
    model.dock.usage.attach_limits(Some(host.clone()));
    model.dock.usage.load = Some(Arc::new(|_| Ok(Default::default())));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    ui.take_requests();
    assert!(ui.input("usage", Input::Activate));
    finish(&mut ui);
    assert!(
        ui.node("usage-pool-total-0").is_some(),
        "wide view omitted the shared pool summary"
    );
    assert!(ui.node("usage-pool-total-1").is_none());
    let first = ui.node("usage-account-0").unwrap();
    let second = ui.node("usage-account-1").unwrap();
    assert!(first.bounds.x + first.bounds.width <= second.bounds.x);
    for (button, remaining) in [(first, 20.), (second, 80.)] {
        let name = button.control.accessibility_label().unwrap();
        assert!(!name.contains('@'));
        assert!(name.contains(&format!("{remaining}%")));
        assert!(ui
            .backgrounds()
            .iter()
            .any(|bg| bg.bounds.x == button.bounds.x
                && bg.bounds.y == button.bounds.y
                && (bg.bounds.width - button.bounds.width * remaining / 100.).abs() < 0.1));
    }
    assert!(ui.input("usage-account-0", Input::Activate));
    assert!(!text(&ui).contains('@'));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("usage-account-0"));
    assert!(ui.input("usage-manage-0", Input::Activate));
    finish(&mut ui);
    assert_eq!(
        host.calls.lock().unwrap().last().unwrap(),
        "https://fixture.invalid/usage"
    );
    ui.resize(410., 560.);
    assert!(ui.node(LIST).is_some());
    assert!(ui.node("usage-account-0").is_none());
}

#[test]
fn usage_sources_open_from_limits_and_restore_the_active_history_period() {
    let (mut ui, _) = open();
    assert!(
        ui.input("usage-sources", Input::Activate),
        "subscription limits omitted Sources"
    );
    finish(&mut ui);
    assert_eq!(ui.take_focus(), Some("usage-hub-add"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("usage-sources"));
    assert!(ui.input("usage-tokens", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("usage-day", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("usage-sources", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("usage-hub-add", Input::Activate));
    assert_eq!(ui.take_focus(), Some("usage-hub-url"));
    assert!(ui.input(
        "usage-hub-key",
        Input::Secret("test management value".into())
    ));
    assert!(!ui.input("usage-hub-save", Input::Activate));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("usage-hub-add"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("usage-sources"));
    assert!(ui.node("usage-body").is_some());
    assert!(!ui.input("usage-day", Input::Activate));
    assert!(ui.take_requests().is_empty());
}

#[test]
fn usage_source_writes_are_scoped_masked_and_require_current_confirmation() {
    let (mut ui, host) = open();
    let press =
        |ui: &mut Session<Sidebar>, key: Key| assert!(ui.input(key, Input::Activate), "{key}");
    press(&mut ui, "usage-sources");
    finish(&mut ui);
    let id = items(&ui, "usage-hubs")[0].id;
    assert!(ui.input("usage-hubs", Input::Open(id)));
    assert_eq!(ui.take_focus(), Some("usage-hub-cancel"));
    assert!(ui.dismiss_dialog());
    assert!(ui.take_requests().is_empty());
    press(&mut ui, "usage-hub-refresh");
    finish(&mut ui);
    ui.input("usage-hubs", Input::Open(id));
    assert!(ui.node("usage-hub-remove").is_none());
    for mode in ["reference", "device"] {
        press(&mut ui, "usage-hub-add");
        assert!(ui.input("usage-hub-key", Input::Secret("canary".into())));
        assert!(ui.input(
            "usage-hub-url",
            Input::Edit("https://name@fixture.invalid".into())
        ));
        assert!(!ui.input("usage-hub-save", Input::Activate));
        assert!(ui.input("usage-hub-url", Input::Edit("https://new.invalid".into())));
        for node in ui.nodes() {
            assert!(!node.control.name().contains("canary"));
            if let Control::Field { value, .. } = &node.control {
                assert!(!value.contains("canary"));
            }
        }
        if mode == "reference" {
            press(&mut ui, "usage-hub-source");
            let choice = items(&ui, "usage-hub-choices")[1].id;
            assert!(ui.input("usage-hub-choices", Input::Open(choice)));
            assert!(ui.node("usage-hub-key").is_none());
            assert!(!ui.input("usage-hub-save", Input::Activate));
            assert!(ui.input(
                "usage-hub-reference",
                Input::Edit("op://vault/item/key".into())
            ));
        }
        press(&mut ui, "usage-hub-save");
        assert!(!ui.input("usage-close", Input::Activate));
        assert!(!ui.input("usage-hub-save", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        assert_eq!(host.calls.lock().unwrap().last().unwrap(), mode);
    }
    let id = items(&ui, "usage-hubs")[0].id;
    assert!(ui.input("usage-hubs", Input::Open(id)));
    press(&mut ui, "usage-hub-remove");
    assert!(!ui.input("usage-hub-remove", Input::Activate));
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui.dismiss_dialog());
    finish(&mut ui);
    assert_eq!(
        host.calls.lock().unwrap().as_slice(),
        ["None None", "reference", "device", "remove", "None None"]
    );
}
