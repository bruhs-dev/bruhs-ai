use super::*;

fn current(ui: &Session<Sidebar>) -> &crate::Thread {
    &ui.model().threads[&ui.model().current]
}

fn answered(ui: &mut Session<Sidebar>, log: &Log) -> String {
    send(ui, "Plan the release");
    deliver(ui, log, 0, Event::Session(Some("parent-session".into())));
    finish(ui, log, 0, "Ship on Friday", usage(1, 2, None));
    ui.model().current.clone()
}

#[test]
fn fork_starts_a_thread_that_carries_the_parent_through_the_reply() {
    let (mut ui, log) = window();
    let parent = answered(&mut ui, &log);
    let title = current(&ui).title.clone();
    let parent_model = current(&ui).model.id.clone();
    assert!(open(&mut ui, "Fork from this response"));
    let child = ui.model().current.clone();
    assert_ne!(child, parent);
    assert_eq!(current(&ui).title, format!("{title} fork"));
    assert_eq!(current(&ui).model.id, parent_model);
    assert_eq!(ui.take_focus(), Some("draft"));
    assert!(ui.node("reply").is_none(), "the fork starts empty");
    assert_eq!(
        ui.node("fork-source").map(|n| n.control.name()),
        Some(format!("Forked from {title}").as_str())
    );
    let fork = current(&ui).reply.fork().expect("fork context").clone();
    assert_eq!(fork.parent, parent);
    assert_eq!(fork.title, title);
    let texts: Vec<_> = fork.history.iter().map(|m| m.text()).collect();
    assert_eq!(texts, ["Plan the release", "Ship on Friday"]);
    send(&mut ui, "What about Monday?");
    let (session, prompt) = {
        let turn = log.borrow()[1].clone();
        let request = &turn.borrow().request;
        (request.session.clone(), request.prompt.clone())
    };
    assert!(session.is_none(), "a fork never resumes the parent");
    assert!(prompt.contains("Plan the release"), "{prompt}");
    assert!(prompt.contains("Ship on Friday"), "{prompt}");
    assert!(prompt.ends_with("What about Monday?"), "{prompt}");
    assert!(ui.input("open-fork-source", Input::Activate));
    assert_eq!(ui.model().current, parent);
}

#[test]
fn a_fork_of_a_fork_keeps_the_first_parents_history() {
    let (mut ui, log) = window();
    answered(&mut ui, &log);
    assert!(open(&mut ui, "Fork from this response"));
    send(&mut ui, "Second question");
    finish(&mut ui, &log, 1, "Second answer", usage(1, 2, None));
    assert!(open(&mut ui, "Fork from this response"));
    let texts: Vec<_> = current(&ui)
        .reply
        .fork()
        .unwrap()
        .history
        .iter()
        .map(|m| m.text())
        .collect();
    assert_eq!(
        texts,
        [
            "Plan the release",
            "Ship on Friday",
            "Second question",
            "Second answer"
        ]
    );
}

#[test]
fn stopped_and_failed_replies_offer_no_fork() {
    let (mut ui, log) = window();
    send(&mut ui, "Question");
    deliver(&mut ui, &log, 0, Event::Text("Partial".into()));
    assert!(ui.input("send", Input::Activate));
    ui.poll_local(|| {});
    let (_, actions, _) = document(&ui);
    assert!(actions
        .iter()
        .all(|(name, _)| name != "Fork from this response"));
    send(&mut ui, "Again");
    deliver(&mut ui, &log, 1, Event::Failed("Provider error".into()));
    let (_, actions, _) = document(&ui);
    assert!(actions
        .iter()
        .all(|(name, _)| name != "Fork from this response"));
}

#[test]
fn a_fork_whose_parent_is_gone_names_it_without_a_link() {
    let (mut model, _) = test_model(None);
    let current = model.current.clone();
    model
        .threads
        .get_mut(&current)
        .unwrap()
        .reply
        .set_fork(Some(std::sync::Arc::new(crate::snapshot::ForkContext {
            parent: "gone".into(),
            title: "Deleted parent".into(),
            history: Vec::new(),
        })));
    let ui = Session::new(model, 1280., 740.);
    assert_eq!(
        ui.node("fork-source").map(|n| n.control.name()),
        Some("Forked from Deleted parent")
    );
    assert!(ui.node("open-fork-source").is_none());
}

#[test]
fn a_new_fork_can_regenerate_its_title_from_the_frozen_source() {
    struct Host;

    impl TitleHost for Host {
        fn regenerate(&self, request: &TitleRequest) -> Result<String, String> {
            assert!(request.turns.is_empty());
            Ok("Release schedule".into())
        }
    }

    let (mut model, log) = test_model(None);
    model.titles.host = Some(std::sync::Arc::new(Host));
    let mut ui = Session::new(model, 1280., 740.);
    answered(&mut ui, &log);
    assert!(open(&mut ui, "Fork from this response"));
    let key = current(&ui).key;
    assert!(ui.input("threads", Input::ContextMenu(key, "regenerate-title")));
    for _ in 0..2 {
        for job in ui.take_requests() {
            if job.key() == Some("regenerate-title") {
                assert!(ui.complete(job.run().unwrap()));
            }
        }
    }
    assert_eq!(
        current(&ui).title,
        "Release schedule",
        "a new fork must be nameable from the frozen conversation"
    );
}

#[test]
fn a_fork_title_uses_only_the_source_through_the_selected_reply() {
    struct Host;
    impl TitleHost for Host {
        fn regenerate(&self, _: &TitleRequest) -> Result<String, String> {
            panic!("automatic title must use the first turn")
        }

        fn first_title(&self, request: &TitleRequest) -> Result<String, FirstTitleFailure> {
            let Some(parent) = &request.source else {
                return Ok("Release plan".into());
            };
            assert_eq!(parent.title, "Release plan");
            assert_eq!(parent.turns.len(), 2);
            assert_eq!(parent.turns[0].text, "Plan the release");
            assert_eq!(parent.turns[1].text, "Ship on Friday");
            assert!(parent.turns.iter().all(|turn| turn.files.is_empty()));
            assert_eq!(request.turns.len(), 1);
            assert_eq!(request.turns[0].text, "What about Monday?");
            Ok("Move release to Monday".into())
        }
    }

    let (mut model, log) = test_model(None);
    model.titles.host = Some(std::sync::Arc::new(Host));
    let mut ui = Session::new(model, 1280., 740.);
    answered(&mut ui, &log);
    send(&mut ui, "Later parent message");
    finish(&mut ui, &log, 1, "Not part of the fork", usage(1, 2, None));
    assert!(open(&mut ui, "Fork from this response"));
    send(&mut ui, "What about Monday?");
    for _ in 0..2 {
        for job in ui.take_requests() {
            if job.key() == Some("regenerate-title") {
                assert!(ui.complete(job.run().unwrap()));
            }
        }
    }
    assert_eq!(current(&ui).title, "Move release to Monday");
}
