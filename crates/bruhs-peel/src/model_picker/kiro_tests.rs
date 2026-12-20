use super::super::{runtime::RuntimeModelHost, Selection};
use crate::chat::{self, Event as TurnEvent, Request, Turn};
use bruhs_models::{
    agent::AgentProvider,
    agent_extensions::{KiroAgent, KiroAgents, KiroSelection},
    delivery::writer_catalog::WriterCatalog,
    runtime_models::{ModelChoice, RuntimeModels},
};
use peel::{Control, Input, Session};
use std::{
    cell::RefCell,
    collections::HashSet,
    io,
    path::Path,
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    task::{Context as TaskContext, Poll},
};

const OPUS: &str = "acp/kiro/claude-opus-5";

struct Kiro;

struct Later(Arc<AtomicBool>);

impl RuntimeModelHost for Later {
    fn disabled(&self, path: &Path) -> io::Result<HashSet<AgentProvider>> {
        Kiro.disabled(path)
    }

    fn list(&self, provider: AgentProvider, path: &Path) -> RuntimeModels {
        Kiro.list(provider, path)
    }

    fn kiro_agents(&self, instance: &str) -> Option<KiroAgents> {
        self.0
            .load(Ordering::SeqCst)
            .then(|| Kiro.kiro_agents(instance))
            .flatten()
    }
}

fn agent(value: &str, name: &str) -> KiroAgent {
    KiroAgent {
        value: value.into(),
        name: name.into(),
        description: (value == "planner").then(|| "Plans before it edits".into()),
    }
}

impl RuntimeModelHost for Kiro {
    fn disabled(&self, _: &Path) -> io::Result<HashSet<AgentProvider>> {
        Ok(HashSet::new())
    }

    fn list(&self, provider: AgentProvider, _: &Path) -> RuntimeModels {
        let models = match provider {
            AgentProvider::Acp => [(OPUS, "Kiro: Opus 5"), ("acp/kiro/kimi-k3", "Kiro: Kimi")]
                .map(|(id, label)| ModelChoice {
                    id: id.into(),
                    label: label.into(),
                    provider,
                })
                .into(),
            _ => Vec::new(),
        };
        RuntimeModels {
            models,
            error: None,
        }
    }

    fn kiro_agents(&self, instance: &str) -> Option<KiroAgents> {
        (instance == "kiro").then(|| KiroAgents {
            choices: vec![agent("planner", "Planner"), agent("builder", "Builder")],
            current: None,
        })
    }
}

struct Pending;
impl Turn for Pending {
    fn poll_event(&mut self, _: &mut TaskContext<'_>) -> Poll<TurnEvent> {
        Poll::Pending
    }
}

fn window(
    model_id: &str,
    root: &Path,
    sent: Rc<RefCell<Vec<Request>>>,
    edit: impl FnOnce(&mut Selection),
) -> Session<crate::Sidebar> {
    hosted(Arc::new(Kiro), model_id, root, sent, |sidebar| {
        let current = sidebar.current.clone();
        edit(&mut sidebar.threads.get_mut(&current).unwrap().model);
    })
}

fn hosted(
    host: Arc<dyn RuntimeModelHost>,
    model_id: &str,
    root: &Path,
    sent: Rc<RefCell<Vec<Request>>>,
    edit: impl FnOnce(&mut crate::Sidebar),
) -> Session<crate::Sidebar> {
    let mut model = chat::build(
        "Project".into(),
        Some(root.to_string_lossy().into_owned()),
        model_id.into(),
        Box::new(move |request| {
            sent.borrow_mut().push(request);
            Box::new(Pending)
        }),
    );
    model.models.load = Some(Arc::new(|_| Ok(WriterCatalog::saved_model_metadata())));
    model.models.runtimes = Some(host.clone());
    model.live.as_mut().unwrap().kiro.host = Some(host);
    edit(&mut model);
    Session::new(model, 1280., 740.)
}

fn effort(ui: &Session<crate::Sidebar>) -> Option<String> {
    match &ui.node("effort")?.control {
        Control::Button { title, .. } => Some(title.to_string()),
        _ => None,
    }
}

fn finish(ui: &mut Session<crate::Sidebar>) {
    loop {
        let pending = ui.take_requests();
        if pending.is_empty() {
            return;
        }
        for request in pending {
            if let Some(done) = request.run() {
                ui.complete(done);
            }
        }
    }
}

fn options(ui: &Session<crate::Sidebar>) -> Vec<(u64, String, String, bool)> {
    let Control::List { rows, .. } = &ui.node("model-options").unwrap().control else {
        panic!("model options")
    };
    rows.items()
        .iter()
        .map(|r| {
            (
                r.id,
                r.label.to_string(),
                r.detail.as_deref().unwrap_or_default().to_owned(),
                r.trailing.as_deref() == Some("✓"),
            )
        })
        .collect()
}

fn pick(ui: &mut Session<crate::Sidebar>, label: &str) {
    let id = options(ui)
        .into_iter()
        .find(|o| o.1 == label)
        .unwrap_or_else(|| panic!("{label} option"))
        .0;
    assert!(ui.input("model-options", Input::Open(id)));
}

fn current(ui: &Session<crate::Sidebar>) -> &Selection {
    let model = ui.model();
    &model.threads[&model.current].model
}

#[test]
fn kiro_threads_choose_an_agent_and_effort_and_send_them_with_the_turn() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut ui = window(OPUS, dir.path(), sent.clone(), |_| {});
    assert!(ui.input("model", Input::Activate));
    finish(&mut ui);
    let shown = options(&ui);
    let titles: Vec<_> = shown.iter().map(|o| o.1.as_str()).collect();
    assert_eq!(
        &titles[..8],
        [
            "Low",
            "Medium",
            "High",
            "Extra High",
            "Max",
            "Provider default",
            "Planner",
            "Builder"
        ]
    );
    let chosen: Vec<_> = shown.iter().filter(|o| o.3).map(|o| o.1.as_str()).collect();
    assert_eq!(&chosen[..2], ["High", "Provider default"]);
    assert_eq!(shown[6].2, "Plans before it edits");
    assert_eq!(shown[7].2, "Agent");
    pick(&mut ui, "Max");
    pick(&mut ui, "Planner");
    assert_eq!(ui.take_focus(), Some("model-options"));
    let kiro = &current(&ui).kiro;
    assert_eq!(kiro.efforts[OPUS], "max");
    assert_eq!(kiro.agents["kiro"], "planner");
    let marked: Vec<_> = options(&ui)
        .into_iter()
        .filter(|o| o.3)
        .map(|o| o.1)
        .collect();
    assert_eq!(&marked[..2], ["Max", "Planner"]);
    assert!(ui.dismiss_dialog());
    let Control::Button { title, .. } = &ui.node("effort").unwrap().control else {
        panic!("effort chip")
    };
    assert_eq!(&**title, "Max");
    assert!(ui.input("draft", Input::Edit("hello".into())));
    assert!(ui.input("send", Input::Activate));
    let request = &sent.borrow()[0];
    assert_eq!(
        request.kiro_selection,
        KiroSelection {
            agent: Some("planner".into()),
            effort: Some("max".into()),
        }
    );
    assert_eq!(request.effort.as_deref(), Some("max"));
}

#[test]
fn kiro_choices_follow_the_model_and_other_models_send_none() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut ui = window(OPUS, dir.path(), sent.clone(), |model| {
        model.kiro.set(OPUS, false, Some("bogus".into()));
        model.kiro.set(OPUS, true, Some("builder".into()));
    });
    assert!(ui.input("model", Input::Activate));
    finish(&mut ui);
    let marked: Vec<_> = options(&ui)
        .into_iter()
        .filter(|o| o.3)
        .map(|o| o.1)
        .collect();
    assert_eq!(&marked[..2], ["High", "Builder"]);
    let Control::List { rows, .. } = &ui.node("models").unwrap().control else {
        panic!("models")
    };
    let kimi = rows
        .items()
        .iter()
        .find(|r| r.label.contains("Kimi"))
        .unwrap()
        .id;
    assert!(ui.input("models", Input::Open(kimi)));
    let titles: Vec<_> = options(&ui).into_iter().map(|o| o.1).collect();
    assert_eq!(&titles[..3], ["Low", "High", "Max"]);
    assert_eq!(current(&ui).kiro.agents["kiro"], "builder");
    assert!(ui.dismiss_dialog());
    assert!(ui.input("draft", Input::Edit("one".into())));
    assert!(ui.input("send", Input::Activate));
    assert_eq!(
        sent.borrow()[0].kiro_selection,
        KiroSelection {
            agent: Some("builder".into()),
            effort: None,
        }
    );
    assert_eq!(sent.borrow()[0].effort, None);
    let plain = Rc::new(RefCell::new(Vec::new()));
    let mut ui = window("codex/gpt-5.5", dir.path(), plain.clone(), |model| {
        model.kiro.set(OPUS, true, Some("builder".into()));
    });
    assert!(ui.input("draft", Input::Edit("two".into())));
    assert!(ui.input("send", Input::Activate));
    assert!(plain.borrow()[0].kiro_selection.is_empty());
}

#[test]
fn kiro_agents_are_read_again_when_a_role_changes_the_model() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let ready = Arc::new(AtomicBool::new(false));
    let host = Arc::new(Later(ready.clone()));
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut ui = hosted(host, "acp/kiro/kimi-k3", dir.path(), sent, |sidebar| {
        sidebar.live.as_mut().unwrap().roles.book = bruhs_models::roles::RoleBook {
            roles: vec![bruhs_models::roles::Role {
                id: "role-opus".into(),
                name: "Opus".into(),
                model: Some(OPUS.into()),
                ..Default::default()
            }],
            by_project: Default::default(),
        };
    });
    assert_eq!(effort(&ui), None);
    ready.store(true, Ordering::SeqCst);
    assert!(ui.input("draft", Input::Edit("/role Opus".into())));
    assert!(ui.input("send", Input::Activate));
    assert_eq!(current(&ui).id, OPUS);
    assert_eq!(effort(&ui).as_deref(), Some("High"));
}

#[test]
fn kiro_agents_are_read_again_when_another_thread_opens() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let ready = Arc::new(AtomicBool::new(false));
    let host = Arc::new(Later(ready.clone()));
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut ui = hosted(host, OPUS, dir.path(), sent, |_| {});
    assert_eq!(effort(&ui), None);
    let first = ui.model().threads[&ui.model().current].key;
    assert!(ui.input("draft", Input::Edit("hello".into())));
    assert!(ui.input("send", Input::Activate));
    assert!(ui.input("new", Input::Activate));
    assert_ne!(ui.model().threads[&ui.model().current].key, first);
    ready.store(true, Ordering::SeqCst);
    assert!(ui.input("threads", Input::Open(crate::folds::WORKING)));
    assert!(ui.input("threads", Input::Open(first)));
    assert_eq!(ui.model().threads[&ui.model().current].key, first);
    assert_eq!(effort(&ui).as_deref(), Some("High"));
}

#[test]
fn effort_display_tracks_the_kiro_agents_levels_and_fallback() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = hosted(Arc::new(Kiro), OPUS, dir.path(), Rc::default(), |sidebar| {
        sidebar.appearance = crate::appearance::Desktop::from_saved(
            &serde_json::json!({"scheme":"dark","effort_label":false}),
        );
        let selection = &mut sidebar.threads.get_mut(&sidebar.current).unwrap().model;
        selection.kiro.set(OPUS, false, Some("unsupported".into()));
    });
    let indicator = |ui: &Session<crate::Sidebar>| {
        let button = &ui.node("effort").unwrap().control;
        let Control::Button {
            style: Some(style), ..
        } = button
        else {
            panic!("effort chip")
        };
        let bars = style.level_bars.unwrap();
        (
            bars.count,
            bars.filled,
            button.hit_label().unwrap().to_owned(),
        )
    };
    assert_eq!(
        indicator(&ui),
        (5, 3, "Change reasoning effort, High".into())
    );
    assert!(ui.input("effort", Input::Activate));
    finish(&mut ui);
    pick(&mut ui, "Extra High");
    assert!(ui.dismiss_dialog());
    assert_eq!(
        indicator(&ui),
        (5, 4, "Change reasoning effort, Extra High".into())
    );
}
