use super::*;
use peel::{Control, Input, Session};

fn pending(ui: &mut Session<Sidebar>) -> Vec<peel::Request<Action>> {
    ui.take_requests()
        .into_iter()
        .filter(|request| matches!(request.key(), Some(READ | LINKED)))
        .collect()
}

fn board() -> Session<Sidebar> {
    let mut model = Sidebar::fixture();
    let read = |environment: &'static str, count: u64| -> Load {
        Arc::new(move |query| {
            let mut data = UsageDashboardReport::default();
            data.environments.push("Lab".into());
            if query
                .environments
                .is_none_or(|names| names.iter().any(|n| n == environment))
            {
                let total = UsageTotal {
                    input: count,
                    turns: 1,
                    ..Default::default()
                };
                data.report
                    .by_model
                    .insert(environment.to_owned(), total.clone());
                data.report.by_hour.insert(3600, total);
            }
            Ok(data)
        })
    };
    model.dock.usage.load = Some(read(THIS_COMPUTER, 51));
    model.dock.usage.attach_linked_usage(Some(read("Lab", 92)));
    let mut ui = Session::new(model, 412., 590.);
    assert!(ui.input("usage", Input::Activate));
    ui
}

fn body(ui: &Session<Sidebar>, key: Key) -> String {
    match &ui.node(key).unwrap().control {
        Control::Document { text, .. } => text.text(),
        _ => panic!("usage document"),
    }
}

#[test]
fn usage_linked_reports_cannot_cross_environment_or_period_changes() {
    let mut ui = board();
    let mut requests = pending(&mut ui);
    assert_eq!(requests.len(), 2);
    let index = requests
        .iter()
        .position(|r| r.key() == Some(LINKED))
        .unwrap();
    let delayed = requests.remove(index).run().unwrap();
    assert!(ui.complete(requests.pop().unwrap().run().unwrap()));
    assert!(body(&ui, "usage-body").contains("51 tokens"));
    assert!(ui.input("usage-day", Input::Activate));
    assert!(!ui.complete(delayed));
    assert!(ui.node("usage-body").is_none());
    for request in pending(&mut ui) {
        assert!(ui.complete(request.run().unwrap()));
    }
    assert!(body(&ui, "usage-body").contains("143 tokens"));
    assert!(ui.input("usage-by-time", Input::Activate));
    assert!(body(&ui, "usage-body").contains("01:00 UTC"));
    assert!(ui.input("usage-environments", Input::Activate));
    assert_eq!(ui.take_focus(), Some(ENVIRONMENTS));
    assert!(ui.input(ENVIRONMENTS, Input::Check(0, false)));
    let stale = pending(&mut ui)
        .into_iter()
        .map(|r| r.run().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(stale.len(), 2);
    assert!(ui.input(ENVIRONMENTS, Input::Check(2, true)));
    for request in stale {
        assert!(!ui.complete(request));
    }
    for request in pending(&mut ui) {
        assert!(ui.complete(request.run().unwrap()));
    }
    assert!(ui.input(ENVIRONMENTS, Input::Cancel));
    assert_eq!(ui.take_focus(), Some("usage-environments"));
    let text = body(&ui, "usage-body");
    assert!(text.starts_with("Lab\n") && text.contains("92 tokens"));
    assert!(!text.contains("51 tokens"));
    assert!(ui.input("usage-environments", Input::Activate));
    assert!(ui.input(ENVIRONMENTS, Input::Open(0)));
    assert!(ui.input("usage-environments-done", Input::Activate));
    for request in pending(&mut ui) {
        assert!(ui.complete(request.run().unwrap()));
    }
    assert!(body(&ui, "usage-body").contains("143 tokens"));
}

#[test]
fn usage_model_back_restores_the_list_and_rejects_previous_rows() {
    let mut ui = board();
    for request in pending(&mut ui) {
        assert!(ui.complete(request.run().unwrap()));
    }
    assert!(ui.input("usage-inspect", Input::Activate));
    assert_eq!(ui.take_focus(), Some(MODELS));
    assert!(ui.input(MODELS, Input::Open(1)));
    assert!(body(&ui, "usage-model-report").starts_with("Lab\n"));
    assert!(ui.input("usage-model-back", Input::Activate));
    assert_eq!(ui.take_focus(), Some(MODELS));
    assert!(ui.input(MODELS, Input::Cancel));
    assert_eq!(ui.take_focus(), Some("usage-inspect"));
    assert!(ui.input("usage-inspect", Input::Activate));
    ui.input(MODELS, Input::Open(1));
    assert!(ui.node("usage-model-report").is_none());
    assert!(ui.input(MODELS, Input::Open(4)));
    assert!(body(&ui, "usage-model-report").starts_with(THIS_COMPUTER));
    assert!(pending(&mut ui).is_empty());
}

#[test]
fn usage_chart_inspects_provider_prices_and_never_fabricates_unpriced_samples() {
    let mut model = Sidebar::fixture();
    model.dock.usage.load = Some(Arc::new(|_| {
        let mut data = UsageDashboardReport::default();
        let total = UsageTotal {
            input: 428,
            output: 23,
            turns: 1,
            unpriced_turns: 1,
            ..Default::default()
        };
        let day =
            bruhs_ui::calendar::wall_clock_from_instant(crate::EpochMs::now().as_millis(), |_| 0)
                .unwrap()
                .date()
                .to_string();
        data.report.by_model.insert("Orchard".into(), total.clone());
        data.report.by_day.insert(day.clone(), total.clone());
        data.report
            .breakdown
            .by_day_provider
            .entry(day)
            .or_default()
            .insert("codex".into(), total);
        Ok(data)
    }));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    assert!(ui.input("usage", Input::Activate));
    for req in pending(&mut ui) {
        assert!(ui.complete(req.run().unwrap()));
    }
    assert!(
        ui.node("usage-chart").is_some(),
        "usage dashboard omitted the provider timeline"
    );
    crate::appearance::tests::check_usage_title(
        ui.node("dock-title").unwrap(),
        ui.node("usage-providers").unwrap(),
    );
    let snapshot = |ui: &Session<Sidebar>| match &ui.node("usage-chart").unwrap().control {
        Control::Canvas {
            drawing: Some(layer),
            ..
        } => layer.drawing.clone(),
        _ => panic!("usage chart has no drawing"),
    };
    let original = snapshot(&ui);
    for i in 0..100 {
        ui.resize(1280. + f64::from(i % 2), 900.);
        assert!(original.same_snapshot(&snapshot(&ui)));
    }
    let last = peel::DrawEvent::Key {
        key: "left".into(),
        primary: false,
        shift: false,
    };
    assert!(ui.draw_input("usage-chart", last));
    let selected = snapshot(&ui);
    assert!(!original.same_snapshot(&selected));
    let value = ui.node("usage-interval").unwrap().control.name();
    assert!(
        value.contains("Codex") && value.contains("451 tokens"),
        "{value}"
    );
    assert!(ui.input("usage-cost", Input::Activate));
    assert!(!selected.same_snapshot(&snapshot(&ui)));
    let value = ui.node("usage-interval").unwrap().control.name();
    assert!(
        value.contains("Unpriced") && !value.contains("$0.00"),
        "{value}"
    );
    assert!(ui.take_requests().iter().all(|job| job.delay().is_some()));
    ui.resize(410., 570.);
    assert!(ui.node("usage-body").is_some());
    assert!(ui.input("usage-by-time", Input::Activate));
    ui.resize(1280., 900.);
    assert!(ui
        .node("usage-interval")
        .unwrap()
        .control
        .name()
        .contains("Unpriced"));
}

#[test]
fn usage_dashboard_opens_ranked_models_and_keeps_time_rows_provider_specific() {
    let mut model = Sidebar::fixture();
    model.dock.usage.load = Some(Arc::new(|_| {
        let mut data = UsageDashboardReport::default();
        let total = UsageTotal {
            input: 428,
            output: 23,
            turns: 1,
            unpriced_turns: 1,
            ..Default::default()
        };
        let day =
            bruhs_ui::calendar::wall_clock_from_instant(crate::EpochMs::now().as_millis(), |_| 0)
                .unwrap()
                .date()
                .to_string();
        data.report.by_model.insert("Orchard".into(), total.clone());
        data.report.by_day.insert(day.clone(), total.clone());
        data.report
            .breakdown
            .by_day_provider
            .entry(day)
            .or_default()
            .insert("codex".into(), total);
        Ok(data)
    }));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    assert!(ui.input("usage", Input::Activate));
    for req in pending(&mut ui) {
        assert!(ui.complete(req.run().unwrap()));
    }

    assert!(
        ui.node("usage-ranked-models").is_some(),
        "wide Usage omitted the interactive model table"
    );
    let Control::List { rows, .. } = &ui.node("usage-ranked-models").unwrap().control else {
        panic!()
    };
    let id = rows.items()[0].id;
    assert!(rows.items()[0].label.contains("Orchard"));
    assert!(ui.input("usage-ranked-models", Input::Open(id)));
    assert!(body(&ui, "usage-model-report").contains("Codex"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some("usage-ranked-models"));
    assert!(ui.input("usage-cost", Input::Activate));
    ui.input("usage-ranked-models", Input::Open(id));
    assert!(ui.node("usage-model-report").is_none());
    assert!(ui.input("usage-by-time", Input::Activate));
    let text = body(&ui, "usage-time-report");
    assert!(
        text.contains("Codex") && text.contains("Unpriced") && text.contains("451"),
        "{text}"
    );
    assert!(pending(&mut ui).is_empty());
}

#[test]
fn usage_costs_separate_cli_reports_fast_rates_and_unpriced_turns() {
    use bruhs_models::agent_extensions::UsageSpeed;
    let mut model = Sidebar::fixture();
    model.dock.usage.load = Some(Arc::new(|_| {
        let mut data = UsageDashboardReport::default();
        let total = UsageTotal {
            input: 812,
            turns: 4,
            estimated_usd: Some(0.9),
            unpriced_turns: 1,
            ..Default::default()
        };
        data.report.by_model.insert("Orchard".into(), total.clone());
        let day =
            bruhs_ui::calendar::wall_clock_from_instant(crate::EpochMs::now().as_millis(), |_| 0)
                .unwrap()
                .date()
                .to_string();
        data.report.by_day.insert(day.clone(), total.clone());
        let bill = &mut data.report.breakdown;
        bill.by_day_provider
            .entry(day)
            .or_default()
            .insert("codex".into(), total);
        bill.cost_by_speed.insert(UsageSpeed::Standard, 0.4);
        bill.cost_by_speed.insert(UsageSpeed::Fast, 0.5);
        bill.cost_by_type.input = 0.9;
        bill.fast_pricing.tier_priced_turns = 1;
        bill.fast_pricing.premium_usd = 0.2;
        bill.fast_pricing.standard_fallback_turns = 1;
        bill.fast_pricing.unpriced_turns = 1;
        bill.fast_pricing.includes_legacy_report = true;
        bill.cli_costs.entry("codex".into()).or_default().add(4.75);
        Ok(data)
    }));
    let mut ui = Session::with_scroll_areas(model, 1280., 900.);
    assert!(ui.input("usage", Input::Activate));
    for request in pending(&mut ui) {
        assert!(ui.complete(request.run().unwrap()));
    }
    assert!(ui.node("usage-fast").is_none());
    assert!(ui.input("usage-cost", Input::Activate));
    assert!(ui.node("usage-fast").is_some(), "Cost omitted fast pricing");
    assert!(ui
        .node("usage-fast")
        .unwrap()
        .control
        .name()
        .contains("$0.50"));
    assert!(ui
        .node("usage-figure")
        .unwrap()
        .control
        .name()
        .contains("$0.90"));
    assert!(ui
        .node("usage-cli-codex")
        .unwrap()
        .control
        .name()
        .contains("$4.75"));
    ui.resize(540., 680.);
    let report = body(&ui, "usage-body");
    for label in [
        "Fast $0.50",
        "Standard $0.40",
        "premium $0.20",
        "1 fast turn unpriced",
        "Standard rates used for 1 fast turn",
        "lack fast pricing",
        "CLI-reported cost",
        "Codex",
        "$4.75",
    ] {
        assert!(report.contains(label), "{label} in {report}");
    }
    assert!(ui.input("usage-tokens", Input::Activate));
    assert!(!body(&ui, "usage-body").contains("$4.75"));
    assert!(pending(&mut ui).is_empty());
}

#[test]
fn usage_visible_history_reconciles_after_thirty_seconds_and_stops_on_close() {
    let mut ui = board();
    let mut jobs = ui.take_requests();
    let due = jobs
        .iter()
        .position(|r| r.delay() == Some(std::time::Duration::from_secs(30)))
        .expect("visible history has no 30 second reconciliation");
    let tick = jobs.remove(due);
    for r in jobs.into_iter().filter(|r| r.delay().is_none()) {
        assert!(ui.complete(r.run().unwrap()));
    }
    assert!(body(&ui, "usage-body").contains("143 tokens"));
    assert!(ui.complete(tick.run().unwrap()));
    let mut jobs = ui.take_requests();
    let i = jobs
        .iter()
        .position(|r| r.delay() == Some(std::time::Duration::from_secs(30)))
        .unwrap();
    let next = jobs.remove(i);
    assert_eq!(jobs.len(), 2);
    assert!(body(&ui, "usage-body").contains("143 tokens"));
    assert!(ui.complete(next.run().unwrap()));
    let mut jobs2 = ui.take_requests();
    assert_eq!(jobs2.len(), 1);
    assert!(jobs2[0].delay().is_some());
    assert!(ui.input("usage-close", Input::Activate));
    for r in jobs.into_iter().chain(jobs2.drain(..)) {
        assert!(r.run().is_none_or(|completion| !ui.complete(completion)));
    }
    assert!(ui.node("usage-body").is_none());
}

#[test]
fn usage_reconciliation_keeps_the_current_model_list_available() {
    let mut ui = board();
    let mut jobs = ui.take_requests();
    let tick = jobs.remove(
        jobs.iter()
            .position(|r| r.delay() == Some(std::time::Duration::from_secs(30)))
            .unwrap(),
    );
    for r in jobs.into_iter().filter(|r| r.delay().is_none()) {
        assert!(ui.complete(r.run().unwrap()));
    }
    assert!(ui.complete(tick.run().unwrap()));
    assert!(
        ui.input("usage-inspect", Input::Activate) && ui.node(MODELS).is_some(),
        "background reconciliation blocked model inspection"
    );
    let jobs = pending(&mut ui);
    assert_eq!(jobs.len(), 2);
    for r in jobs {
        assert!(ui.complete(r.run().unwrap()));
    }
    assert!(ui.input(MODELS, Input::Open(1)));
    assert!(body(&ui, "usage-model-report").starts_with("Lab\n"));
    assert!(ui.dismiss_dialog());
    assert_eq!(ui.take_focus(), Some(MODELS));
}
