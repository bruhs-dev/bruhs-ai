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
