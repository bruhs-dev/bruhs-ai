use super::*;
use crate::companion::{creation, Inbox};
use bruhs_models::agent::AgentProvider;
use create::Edit;

fn project(id: u128, name: &str, current: bool, existing_only: bool) -> MobileProject {
    MobileProject {
        id: Uuid::from_u128(id),
        name: name.into(),
        branch: None,
        current,
        existing_only,
    }
}

fn model() -> ModelChoice {
    ModelChoice {
        id: "gpt-5".into(),
        label: "GPT-5".into(),
        provider: AgentProvider::Codex,
    }
}

fn phone(rows: Vec<MobileProject>, preferred: Option<&str>) -> Session<Inbox> {
    let mut inbox = Inbox::new(vec![], Default::default()).unwrap();
    inbox.project = preferred.map(str::to_owned);
    inbox.pages.connection = Some(Connection {
        host: "Desktop".into(),
        terminal: None,
        device: MobileDevice {
            id: Uuid::from_u128(10),
            name: "Phone".into(),
            scopes: [MobileScope::LinkedDrafts, MobileScope::Prompt]
                .into_iter()
                .collect(),
            expires_at_ms: i64::MAX,
            last_seen_ms: None,
            revoked: false,
        },
        answer_files: None,
        open_web: None,
        device_inputs: None,
        read: Arc::new(move |request| match request {
            Request::Projects => Ok(Data::Projects(rows.clone())),
            Request::Models(id) => {
                if rows.iter().any(|p| p.existing_only) {
                    assert_eq!(id, Some(Uuid::from_u128(2)));
                }
                Ok(Data::Models(vec![model()]))
            }
            _ => panic!("unexpected read"),
        }),
        model: Some(model()),
        save_model: Some(Arc::new(|_| Ok(()))),
        save_pin: None,
        appearance: None,
        save_appearance: None,
        drafts: Some(Drafts {
            values: Default::default(),
            save: Arc::new(|_, _| panic!("unexpected draft save")),
        }),
        saved: None,
        submit: Some(Arc::new(|_| panic!("unexpected submission"))),
    });
    Session::new(inbox, 390., 844.)
}

fn read(ui: &mut Session<Inbox>) -> Completion<Action> {
    let mut requests = ui.take_requests();
    assert_eq!(requests.len(), 1);
    requests.pop().unwrap().run().unwrap()
}

fn finish(ui: &mut Session<Inbox>) {
    let result = read(ui);
    assert!(ui.complete(result));
}

#[test]
fn restricted_projects_prefer_a_unique_match_then_current_without_guessing() {
    for (preferred, current, expected) in [
        (Some("Web"), true, Some(2)),
        (Some("Other"), true, Some(1)),
        (None, true, Some(1)),
        (Some("Other"), false, None),
    ] {
        let mut ui = phone(
            vec![
                project(1, "App", current, true),
                project(2, "Web", false, true),
            ],
            preferred,
        );
        assert!(ui.input("new-thread", Input::Activate));
        finish(&mut ui);
        let target = ui.model().pages.draft.target();
        assert_eq!(
            target.as_ref().and_then(|t| t.project_id),
            expected.map(Uuid::from_u128)
        );
        assert!(target.is_none_or(|t| t.model.is_none() && t.provider.is_none()));
    }
}

#[test]
fn restricted_projects_reject_ambiguous_names_and_unlisted_ids() {
    let mut draft = create::Draft::default();
    draft.preferred = Some("App".into());
    draft.projects(vec![
        project(1, "App", false, true),
        project(2, "App", false, true),
    ]);
    assert!(draft.project.is_none());
    draft.project = Some(Uuid::from_u128(3));
    assert!(draft.target().is_none());
    assert!(!draft.destination_ready());
}

#[test]
fn restricted_creation_requires_a_listed_project_and_ignores_stale_destinations() {
    let mut ui = phone(vec![project(1, "App", false, true)], None);
    assert!(ui.input("new-thread", Input::Activate));
    assert!(ui.input("draft", Input::Edit("First prompt".into())));
    ui.dispatch(Action::Page(Event::LoadModels));
    finish(&mut ui);
    assert!(ui.model().pages.draft.target().is_none());
    assert!(matches!(
        ui.node("create-send").unwrap().control,
        Control::Button { enabled: false, .. }
    ));
    assert!(!ui.input("create-send", Input::Activate));
    assert!(!ui.input("model", Input::Activate));
    ui.dispatch(Action::Page(Event::LoadModels));
    ui.dispatch(Action::Creation(creation::Event::Start));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("choose-project", Input::Activate));
    for key in ["clone", "pull-request", "no-project"] {
        assert!(ui.node(key).is_none());
    }
    for edit in [
        Edit::Clone,
        Edit::Repository("owner/repo".into()),
        Edit::Use,
        Edit::Pull,
        Edit::PullLink("owner/repo#7".into()),
        Edit::UsePull,
        Edit::Select(None),
        Edit::Select(Some(9)),
    ] {
        ui.dispatch(Action::Page(Event::Create(edit)));
        assert!(ui.node("sources").is_some());
    }
    assert!(ui.input("sources", Input::Open(0)));
    let target = ui.model().pages.draft.target().unwrap();
    assert_eq!(target.project_id, Some(Uuid::from_u128(1)));
    assert!(target.repository.is_none() && target.pull_request.is_none());
    assert!(ui.input("create-send", Input::Activate));
    assert_eq!(ui.take_requests().len(), 1);
}

#[test]
fn restricted_project_search_keeps_identity_and_changes_discard_old_models() {
    let mut ui = phone(
        vec![
            project(1, "App", false, false),
            project(2, "Web", false, true),
        ],
        None,
    );
    assert!(ui.input("new-thread", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("choose-project", Input::Activate));
    assert!(ui.input("project-query", Input::Edit(" WEB ".into())));
    let Control::List { rows, .. } = &ui.node("sources").unwrap().control else {
        panic!("missing project list");
    };
    assert_eq!(rows.items().len(), 1);
    assert_eq!(rows.items()[0].id, 1);
    ui.dispatch(Action::Page(Event::Create(Edit::Select(Some(0)))));
    assert!(ui.model().pages.draft.project.is_none());
    assert!(ui.input("sources", Input::Open(1)));
    assert!(ui.input("model", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("models", Input::Open(1)));
    assert_eq!(ui.model().pages.draft.model, Some(model()));
    assert!(ui.input("change-project", Input::Activate));
    assert!(ui.input("sources", Input::Open(1)));
    assert_eq!(ui.model().pages.draft.model, Some(model()));
    assert!(ui.input("model", Input::Activate));
    let late = read(&mut ui);
    assert!(ui.input("change-project", Input::Activate));
    assert!(ui.input("sources", Input::Open(0)));
    assert!(!ui.complete(late));
    ui.dispatch(Action::Page(Event::Model(1)));
    let target = ui.model().pages.draft.target().unwrap();
    assert_eq!(target.project_id, Some(Uuid::from_u128(1)));
    assert!(target.provider.is_none() && target.model.is_none());
}

#[test]
fn legacy_projects_keep_scratch_clone_pull_and_saved_models_even_with_no_rows() {
    for rows in [vec![], vec![project(1, "App", true, false)]] {
        let mut ui = phone(rows, None);
        assert!(ui.input("new-thread", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("choose-project", Input::Activate));
        assert!(ui.node("clone").is_some());
        assert!(ui.node("pull-request").is_some());
        assert!(ui.input("no-project", Input::Activate));
        let target = ui.model().pages.draft.target().unwrap();
        assert_eq!(target.project_id, None);
        assert_eq!(target.model.as_deref(), Some("gpt-5"));
        assert!(ui.input("model", Input::Activate));
        finish(&mut ui);
        assert!(ui.input("models", Input::Open(0)));
        assert!(ui.model().pages.draft.model.is_none());
        assert!(ui.input("draft", Input::Edit("First prompt".into())));
        assert!(ui.input("create-send", Input::Activate));
    }
}

#[test]
fn settings_only_offer_global_models_on_unrestricted_hosts() {
    let mut ui = phone(vec![project(1, "App", true, true)], None);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("default-model", Input::Activate));
    finish(&mut ui);
    assert!(ui.node("default-model").is_none());
    assert!(ui.node("project-model").is_some());
    ui.dispatch(Action::Page(Event::LoadModels));
    assert!(ui.take_requests().is_empty());

    let mut ui = phone(vec![], None);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.input("default-model", Input::Activate));
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui.input("models", Input::Open(0)));
    assert!(ui
        .model()
        .pages
        .connection
        .as_ref()
        .unwrap()
        .model
        .is_none());
}

#[test]
fn phone_scratch_uses_the_offered_destination_and_keeps_the_prompt_until_send() {
    let mut ui = phone(vec![project(2, "New scratch chat", false, true)], None);
    assert!(ui.input("new-thread", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("draft", Input::Edit("Inspect this".into())));
    assert!(!ui.input("create-send", Input::Activate));
    assert!(ui.input("choose-project", Input::Activate));
    assert!(ui.node("no-project").is_none());
    let Control::List { rows, .. } = &ui.node("sources").unwrap().control else {
        panic!("missing scratch destination");
    };
    assert_eq!(&*rows.items()[0].label, "New scratch chat");
    assert!(ui.input("sources", Input::Open(0)));
    assert!(ui.input("model", Input::Activate));
    finish(&mut ui);
    assert!(ui.input("models", Input::Open(1)));
    let draft = &ui.model().pages.draft;
    let target = draft.target().unwrap();
    assert_eq!(draft.text, "Inspect this");
    assert_eq!(target.project_id, Some(Uuid::from_u128(2)));
    assert_eq!(target.model.as_deref(), Some("gpt-5"));
    assert!(target.repository.is_none() && target.pull_request.is_none());
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("create-send", Input::Activate));
    assert_eq!(ui.take_requests().len(), 1);
}

#[test]
fn creation_navigation_advertises_the_selected_destination() {
    let mut ui = phone(vec![project(1, "Garden", true, false)], None);
    assert!(ui.input("new-thread", Input::Activate));
    finish(&mut ui);
    for (width, height) in [(390., 844.), (834., 1210.)] {
        ui.resize(width, height);
        for selected in ["threads", "settings", "usage", "threads"] {
            if ui.model().pages.tab != Tab::Create || selected != "threads" {
                assert!(ui.input(selected, Input::Activate));
            }
            for key in ["threads", "usage", "settings"] {
                let item = ui.node(key).expect("navigation destination");
                assert_eq!(
                    item.control.toggled(),
                    Some(key == selected),
                    "navigation omitted its active destination"
                );
                assert!(item.bounds.height >= 44. && item.bounds.width >= 44.);
            }
        }
        assert!(ui.input("new-thread", Input::Activate));
        finish(&mut ui);
    }
    assert!(ui.take_requests().is_empty());
}

#[test]
fn working_and_first_project_disclosures_have_separate_identities() {
    let first = bruhs_models::mobile::MobileThread {
        id: "first".into(),
        project: "Garden".into(),
        title: "Build preview".into(),
        branch: "main".into(),
        model: String::new(),
        state: bruhs_models::mobile::MobileThreadState::Running,
        last_turn: None,
        context: None,
        updated_at_ms: 0,
        needs_answer: false,
    };
    let mut inbox = Inbox::new(vec![first], Default::default()).unwrap();
    let _view = inbox.combined_threads();
    let working = inbox.combined.get().unwrap().items()[0].id;
    inbox.filter = bruhs_models::logic::mobile_directory::Filter::Projects;
    inbox.refresh();
    let project = &inbox.results.items()[0];
    assert!(project.is_disclosure());
    assert_ne!(
        working, project.id,
        "first project reused the working disclosure identity"
    );
}

fn usage_session(allowed: bool) -> Session<Inbox> {
    let mut inbox = Inbox::new(vec![], Default::default()).unwrap();
    let mut conn = phone(vec![], None)
        .model()
        .pages
        .connection
        .clone()
        .unwrap();
    if allowed {
        conn.device.scopes.insert(MobileScope::Usage);
    }
    conn.read = Arc::new(move |request| {
        assert!(allowed);
        assert!(matches!(request, Request::Limits(None)));
        let limit = |account_number, used_percent, resets_at| MobileLimit {
            pool_left: 39,
            pool_refill: 15,
            pace: None,
            provider: "Codex".into(),
            account_number,
            name: "Session".into(),
            used_percent,
            resets_at,
            observed_at: 0,
        };
        Ok(Data::Limits(MobileLimits {
            rows: vec![
                limit(1, 93, None),
                limit(2, 29, None),
                MobileLimit {
                    name: "Expired".into(),
                    ..limit(3, 99, Some(1))
                },
            ],
            ..Default::default()
        }))
    });
    inbox.pages.connection = Some(conn);
    let mut ui = Session::new(inbox, 390., 844.);
    assert!(ui.input("usage", Input::Activate));
    ui
}

#[test]
fn usage_without_a_grant_never_reads_or_displays_account_data() {
    let mut denied = usage_session(false);
    assert!(denied.take_requests().is_empty());
    assert!(denied.node("usage-access").is_some());
    assert!(denied.node("refresh-usage").is_none());
    assert!(denied.node("usage-data").is_none());
}

#[test]
fn usage_limits_show_the_pool_once_without_expired_windows() {
    let mut ui = usage_session(true);
    finish(&mut ui);
    let Control::List { rows, .. } = &ui.node("usage-data").unwrap().control else {
        panic!("missing usage readings")
    };
    let labels: Vec<_> = rows
        .items()
        .iter()
        .map(|item| item.label.as_ref())
        .collect();
    assert_eq!(
        labels,
        ["Codex, Session, 39% left"],
        "usage reported individual accounts or expired limits instead of the shared pool"
    );
    assert!(ui.input("usage-data", Input::Open(0)));
    assert!(ui.node("reset").is_some());
}

#[test]
fn usage_refresh_stays_disabled_while_reading_and_never_bypasses_access() {
    let mut ui = usage_session(true);
    assert!(
        !ui.node("refresh-usage").unwrap().control.is_enabled(),
        "refresh stayed available during a pending Usage read"
    );
    finish(&mut ui);
    assert!(ui.input("refresh-usage", Input::Activate));
    assert!(!ui.node("refresh-usage").unwrap().control.is_enabled());
    let pending = read(&mut ui);
    assert!(ui.input("threads", Input::Activate));
    assert!(!ui.complete(pending));
    assert!(ui.node("usage-data").is_none());
}

#[test]
fn usage_history_explains_partial_prices_and_missing_sources() {
    struct UsagePhone(Inbox);

    impl App for UsagePhone {
        type Action = Action;
        fn view(&self) -> View<Action> {
            self.0.usage_page(Rect {
                width: 390.,
                height: 844.,
                ..Default::default()
            })
        }
        fn update(&mut self, action: Action, cx: &mut Context<Action>) {
            self.0.update(action, cx);
        }
    }

    use bruhs_models::{agent_extensions::UsageTotal, logic::usage_dashboard::Metric};
    let mut inbox = Inbox::new(vec![], Default::default()).unwrap();
    let mut device = phone(vec![], None)
        .model()
        .pages
        .connection
        .clone()
        .unwrap();
    device.device.scopes.insert(MobileScope::Usage);
    inbox.pages.connection = Some(device);
    inbox.pages.tab = Tab::Usage;
    let report = &mut inbox.pages.usage;
    assert!(report.update(usage::Edit::Metric(Metric::Cost)));
    let total = UsageTotal {
        turns: 4,
        unpriced_turns: 1,
        input: 1000,
        cache_read: 900,
        cache_write: 12,
        output: 100,
        priced_usd: Some(0.25),
        ..Default::default()
    };
    report.receive(Data::History(Box::new(MobileUsageHistory {
        series: vec![MobileUsageSeries {
            provider: AgentProvider::Codex,
            sessions: 2,
            total: total.clone(),
            points: vec![],
        }],

        total,
        partial: true,
        ..Default::default()
    })));
    let mut ui = Session::with_scroll_areas(UsagePhone(inbox), 390., 844.);

    assert_eq!(ui.node("amount").unwrap().control.name(), "≥$0.25");
    assert_eq!(
        ui.node("pricing").map(|n| n.control.name()),
        Some("3 of 4 turns priced"),
        "usage history omitted partial pricing coverage"
    );
    assert_eq!(
        ui.node("turns").unwrap().control.name(),
        "4 measured turns in 2 sessions"
    );
    assert!(ui
        .node("partial")
        .unwrap()
        .control
        .name()
        .contains("incomplete"));
    assert!(ui.input("Tokens", Input::Activate));
    assert_eq!(ui.node("amount").unwrap().control.name(), "2.0k");
    assert!(ui.node("pricing").is_none());
    assert!(ui.node("partial").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn usage_history_exposes_chart_points_and_time_breakdown_without_another_read() {
    struct UsagePhone(Inbox);

    impl App for UsagePhone {
        type Action = Action;
        fn view(&self) -> View<Action> {
            self.view_for(Rect {
                width: 390.,
                height: 844.,
                ..Default::default()
            })
        }
        fn view_for(&self, bounds: Rect) -> View<Action> {
            self.0.usage_page(bounds)
        }
        fn update(&mut self, action: Action, cx: &mut Context<Action>) {
            self.0.update(action, cx);
        }
    }

    use bruhs_models::{agent_extensions::UsageTotal, logic::usage_dashboard::Metric};
    let mut inbox = Inbox::new(vec![], Default::default()).unwrap();
    let mut device = phone(vec![], None)
        .model()
        .pages
        .connection
        .clone()
        .unwrap();
    device.device.scopes.insert(MobileScope::Usage);
    inbox.pages.connection = Some(device);
    inbox.pages.tab = Tab::Usage;
    let report = &mut inbox.pages.usage;
    assert!(report.update(usage::Edit::Metric(Metric::Cost)));
    let total = UsageTotal {
        turns: 4,
        unpriced_turns: 1,
        input: 1000,
        cache_read: 900,
        cache_write: 12,
        output: 100,
        priced_usd: Some(0.25),
        ..Default::default()
    };
    report.receive(Data::History(Box::new(MobileUsageHistory {
        labels: vec!["Jun 1".into(), "Jun 2".into(), "Jun 3".into()],
        series: vec![MobileUsageSeries {
            provider: AgentProvider::Codex,
            sessions: 2,
            total: total.clone(),
            points: vec![(12, Some(0.001)), (1000, None), (1000, Some(0.249))],
        }],
        models: vec![(AgentProvider::Codex, "Sample".into(), total.clone())],
        total,
        partial: true,
        ..Default::default()
    })));
    let mut ui = Session::with_scroll_areas(UsagePhone(inbox), 390., 844.);

    let bounds = ui
        .node("usage-chart")
        .expect("usage history missing interactive provider chart")
        .bounds;
    assert!(ui.draw_input(
        "usage-chart",
        DrawEvent::Press {
            x: bounds.width / 2.,
            y: 12.,
            shift: false,
            pan: false,
            clicks: 1
        }
    ));
    assert!(ui
        .node("chart-detail")
        .unwrap()
        .control
        .name()
        .contains("Jun 2 (UTC), Codex Unpriced"));
    assert!(ui.input("Day", Input::Activate));
    assert_eq!(ui.node("Day").unwrap().control.toggled(), Some(true));
    assert!(ui
        .node("usage-entry-1")
        .unwrap()
        .control
        .name()
        .contains("Unpriced"));
    assert!(ui.input("Tokens", Input::Activate));
    assert!(ui
        .node("chart-detail")
        .unwrap()
        .control
        .name()
        .contains("Jun 2 (UTC), Codex 1,000 tokens"));
    assert!(ui.take_requests().is_empty());
    assert!(ui.input("Past 24h", Input::Activate));
    assert!(ui.node("usage-chart").is_none());
    assert_eq!(ui.take_requests().len(), 1);
}

#[test]
fn settings_appearance_exposes_the_selected_choice_and_keeps_it_on_save_failure() {
    let mut inbox = Inbox::new(vec![], Default::default()).unwrap();
    let mut connection = phone(vec![], None)
        .model()
        .pages
        .connection
        .clone()
        .unwrap();
    connection.save_appearance = Some(|choice| {
        if choice == Some(true) {
            Err(Failure::Storage)
        } else {
            Ok(())
        }
    });
    inbox.pages.connection = Some(connection);
    let mut ui = Session::new(inbox, 390., 844.);
    assert!(ui.input("settings", Input::Activate));
    assert_eq!(
        ui.node("system").unwrap().control.toggled(),
        Some(true),
        "settings omitted the selected appearance"
    );
    assert!(ui.input("light", Input::Activate));
    assert_eq!(ui.node("light").unwrap().control.toggled(), Some(true));
    assert!(ui.input("dark", Input::Activate));
    assert!(ui.node("page-error").is_some());
    assert_eq!(ui.node("light").unwrap().control.toggled(), Some(true));
    assert_eq!(ui.node("dark").unwrap().control.toggled(), Some(false));
    assert!(ui.input("system", Input::Activate));
    assert!(ui.node("page-error").is_none());
}

#[test]
fn settings_read_only_access_names_the_scope_and_grant_without_requesting_data() {
    let mut inbox = Inbox::new(vec![], Default::default()).unwrap();
    let mut connection = phone(vec![], None)
        .model()
        .pages
        .connection
        .clone()
        .unwrap();
    connection.device.scopes = [MobileScope::Read].into();
    inbox.pages.connection = Some(connection);
    let mut ui = Session::new(inbox, 390., 844.);
    assert!(ui.input("settings", Input::Activate));
    assert!(ui.node("default-model").is_none());
    assert!(ui.input("sharing", Input::Activate));
    let permission = |key| {
        let control = &ui.node(key).unwrap().control;
        control
            .accessibility_label()
            .unwrap_or_else(|| control.name())
            .to_owned()
    };
    assert_eq!(
        permission("terminal-input"),
        "Control the active terminal and run shell commands, not allowed",
        "sharing omitted the scope of terminal control"
    );
    assert_eq!(permission("read"), "Read threads, allowed");
    assert_eq!(
        permission("prompt"),
        "Send prompts and replies, not allowed"
    );
    assert_eq!(
        permission("limits"),
        "View cost, tokens and limits, not allowed"
    );
    assert!(ui.input("back", Input::Activate));
    assert!(ui.node("settings-title").is_some());
    assert!(ui.take_requests().is_empty());
}

#[test]
fn mobile_settings_keeps_compact_controls_reachable_and_hides_expired_grants() {
    struct Settings(Inbox);

    impl App for Settings {
        type Action = Action;
        fn view(&self) -> View<Action> {
            self.view_for(Rect {
                width: 320.,
                height: 248.,
                ..Default::default()
            })
        }
        fn view_for(&self, bounds: Rect) -> View<Action> {
            self.0.settings_page(bounds)
        }
        fn update(&mut self, action: Action, cx: &mut Context<Action>) {
            self.0.update(action, cx);
        }
    }

    let make = |conn| {
        let mut inbox = Inbox::new(vec![], Default::default()).unwrap();
        inbox.pages.tab = Tab::Settings;
        inbox.pages.connection = conn;
        Session::with_scroll_areas(Settings(inbox), 320., 248.)
    };
    let mut disconnected = make(None);
    assert!(disconnected.node("offline").is_some());
    assert!(disconnected.node("sharing").is_none());
    assert!(disconnected.node("default-model").is_none());
    assert!(disconnected.input("dark", Input::Activate));
    assert_eq!(
        disconnected.node("dark").unwrap().control.toggled(),
        Some(true)
    );
    assert!(disconnected.take_requests().is_empty());

    let mut conn = phone(vec![], None)
        .model()
        .pages
        .connection
        .clone()
        .unwrap();
    conn.device.scopes.insert(MobileScope::Read);
    conn.host = "https://private.invalid?token=secret".into();
    conn.device.name = "user:secret@desktop".into();
    conn.device.expires_at_ms = 0;
    let mut ui = make(Some(conn));
    for (width, height) in [(320., 248.), (844., 226.), (375., 320.), (660., 810.)] {
        ui.resize(width, height);
        assert!(ui.node("default-model").is_none());
        assert_eq!(
            ui.node("settings-host")
                .unwrap()
                .control
                .accessibility_label(),
            Some("Switch computer, Saved connection, Pairing expired or revoked")
        );
        for (key, last) in [
            ("settings-scroll", "dark"),
            ("sharing-scroll", "disconnect"),
        ] {
            if key == "sharing-scroll" {
                assert!(ui.input("sharing", Input::Activate));
                assert_eq!(
                    ui.node("device").unwrap().control.name(),
                    "Saved connection"
                );
                assert_eq!(ui.node("grant-count").unwrap().control.name(), "0 of 8");
                assert_eq!(
                    ui.node("read").unwrap().control.accessibility_label(),
                    Some("Read threads, not allowed")
                );
            }
            let [area] = ui.scroll_areas() else {
                panic!("one scrolling settings page")
            };
            assert_eq!(area.key, key);
            assert!(area.viewport.height > 0.);
            assert_eq!(ui.node(last).unwrap().scroll, Some(key));
            for node in ui.nodes() {
                if !matches!(node.control, Control::Label { .. }) {
                    assert!(
                        node.bounds.height >= 44. && node.bounds.width >= 44.,
                        "small {}",
                        node.key
                    );
                }
                if node.scroll.is_some() {
                    assert!(
                        node.bounds.x + node.bounds.width <= area.viewport.width,
                        "wide {}",
                        node.key
                    );
                    assert!(
                        node.bounds.y + node.bounds.height <= area.content_height,
                        "clipped {}",
                        node.key
                    );
                }
            }
        }
        assert!(ui.input("back", Input::Activate));
        assert!(ui.take_requests().is_empty());
    }
}

#[test]
fn mobile_thread_details_show_the_current_access_without_management_actions() {
    struct Details(Inbox);
    impl App for Details {
        type Action = Action;

        fn view(&self) -> View<Action> {
            self.view_for(Rect {
                width: 320.,
                height: 248.,
                ..Default::default()
            })
        }

        fn view_for(&self, bounds: Rect) -> View<Action> {
            self.0
                .connection_details(bounds, self.0.pages.connection.as_ref().unwrap())
        }

        fn update(&mut self, _: Action, _: &mut Context<Action>) {}
    }

    for mode in ["online", "offline", "expired", "revoked", "no-read"] {
        let mut model = Inbox::new(vec![], Default::default()).unwrap();
        model
            .pages
            .connection
            .clone_from(&phone(vec![], None).model().pages.connection);
        model.read_offline = mode == "offline";
        let conn = model.pages.connection.as_mut().unwrap();
        conn.host = "https://private.invalid?token=secret".into();
        conn.device.name = "user:secret@desktop".into();
        conn.device.scopes = [if mode == "no-read" {
            MobileScope::Diff
        } else {
            MobileScope::Read
        }]
        .into();
        conn.device.revoked = mode == "revoked";
        if mode == "expired" {
            conn.device.expires_at_ms = 0;
        }
        let valid = matches!(mode, "online" | "offline");
        let mut ui = Session::with_scroll_areas(Details(model), 320., 248.);
        for (width, height) in [(320., 248.), (844., 226.), (390., 844.), (834., 1210.)] {
            ui.resize(width, height);
            let name = |key| ui.node(key).unwrap().control.name();
            assert_eq!(name("computer"), "Saved connection");
            assert_eq!(name("device"), "Saved connection");
            assert_eq!(
                name("host-status"),
                match mode {
                    "online" => "Connected",
                    "offline" => "Offline",
                    _ => "Pairing expired or revoked",
                }
            );
            assert_eq!(name("grant-count"), if valid { "1 of 8" } else { "0 of 8" });
            assert_eq!(
                ui.node("read").unwrap().control.accessibility_label(),
                Some(if valid {
                    "Read threads, allowed"
                } else {
                    "Read threads, not allowed"
                })
            );
            assert!(ui
                .node("diff")
                .unwrap()
                .control
                .accessibility_label()
                .unwrap()
                .ends_with(", not allowed"));
            for key in [
                "revoke-pairing",
                "forget-connection",
                "disconnect",
                "settings-host",
            ] {
                assert!(ui.node(key).is_none());
            }
            let [area] = ui.scroll_areas() else {
                panic!("one scrolling permission list")
            };
            assert!(area.viewport.height > 0.);
            assert_eq!(ui.node("access-hint").unwrap().scroll, Some(area.key));
            let back = ui.node("back").unwrap();
            assert!(back.scroll.is_none() && back.bounds.width >= 44. && back.bounds.height >= 44.);
            assert!(ui.take_requests().is_empty());
        }
    }
}
