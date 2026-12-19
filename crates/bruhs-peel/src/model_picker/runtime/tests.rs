use super::*;
use crate::chat::{self, Event as TurnEvent, Request, Turn};
use peel::{Control, Input, Session};
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::Mutex,
    task::{Context as TaskContext, Poll},
};

type Calls = Arc<Mutex<Vec<(Option<AgentProvider>, PathBuf)>>>;

#[derive(Default)]
struct Fake {
    disabled: HashSet<AgentProvider>,
    unreadable: bool,
    calls: Calls,
}

fn choice(id: &str, label: &str, provider: AgentProvider) -> ModelChoice {
    ModelChoice {
        id: id.into(),
        label: label.into(),
        provider,
    }
}

impl RuntimeModelHost for Fake {
    fn disabled(&self, project: &Path) -> io::Result<HashSet<AgentProvider>> {
        self.calls.lock().unwrap().push((None, project.to_owned()));
        if self.unreadable {
            return Err(io::Error::other("settings locked"));
        }
        Ok(self.disabled.clone())
    }

    fn list(&self, provider: AgentProvider, project: &Path) -> RuntimeModels {
        self.calls
            .lock()
            .unwrap()
            .push((Some(provider), project.to_owned()));
        match provider {
            AgentProvider::Cursor => RuntimeModels {
                models: vec![choice("cursor/gpt-5", "Cursor GPT-5", provider)],
                error: None,
            },
            AgentProvider::Acp => RuntimeModels {
                models: vec![choice("acp/kiro/auto", "Kiro: auto", provider)],
                error: None,
            },
            AgentProvider::Claude => RuntimeModels::default(),
            AgentProvider::Codex => RuntimeModels {
                models: Vec::new(),
                error: Some("Could not read the CLI model list.".into()),
            },
            _ => RuntimeModels {
                models: Vec::new(),
                error: Some("not signed in".into()),
            },
        }
    }
}

struct Pending;
impl Turn for Pending {
    fn poll_event(&mut self, _: &mut TaskContext<'_>) -> Poll<TurnEvent> {
        Poll::Pending
    }
}

fn window(host: Fake, root: &Path, sent: Rc<RefCell<Vec<Request>>>) -> Session<crate::Sidebar> {
    let mut model = chat::build(
        "Project".into(),
        Some(root.to_string_lossy().into_owned()),
        "codex/gpt-5.5".into(),
        Box::new(move |request| {
            sent.borrow_mut().push(request);
            Box::new(Pending)
        }),
    );
    model.models.load = Some(Arc::new(|_| Ok(WriterCatalog::saved_model_metadata())));
    model.models.runtimes = Some(Arc::new(host));
    Session::new(model, 1280., 740.)
}

fn finish(ui: &mut Session<crate::Sidebar>) -> Vec<&'static str> {
    let mut keys = Vec::new();
    for request in ui.take_requests() {
        keys.extend(request.key());
        if let Some(done) = request.run() {
            ui.complete(done);
        }
    }
    keys.sort_unstable();
    keys
}

fn rows(ui: &Session<crate::Sidebar>) -> Vec<(u64, String, String)> {
    let Control::List { rows, .. } = &ui.node("models").unwrap().control else {
        panic!("model rows")
    };
    rows.items()
        .iter()
        .map(|r| {
            (
                r.id,
                r.label.to_string(),
                r.detail.as_deref().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[test]
fn picker_lists_every_enabled_runtime_for_the_threads_folder_and_the_next_turn_uses_it() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let host = Fake {
        disabled: HashSet::from([AgentProvider::Grok]),
        ..Fake::default()
    };
    let calls = host.calls.clone();
    let sent = Rc::new(RefCell::new(Vec::new()));
    let mut ui = window(host, &root, sent.clone());
    assert!(ui.take_requests().is_empty());
    assert!(calls.lock().unwrap().is_empty());
    assert!(ui.input("model", Input::Activate));
    assert_eq!(finish(&mut ui), ["model-availability", "model-catalog"]);
    let before = rows(&ui);
    assert!(before.iter().any(|r| r.1 == "OpenCode default"));
    assert!(!before.iter().any(|r| r.1 == "Cursor GPT-5"));
    assert_eq!(
        finish(&mut ui),
        [
            "model-catalog-acp",
            "model-catalog-antigravity",
            "model-catalog-claude",
            "model-catalog-codex",
            "model-catalog-cursor"
        ]
    );
    assert!(calls.lock().unwrap().iter().all(|(_, path)| *path == root));
    let listed = rows(&ui);
    for (label, detail) in [
        ("GPT-5.5", "OpenAI Codex"),
        ("Cursor GPT-5", "Cursor"),
        ("Cursor default", "Cursor"),
        ("Antigravity default", "Antigravity"),
        ("OpenCode default", "OpenCode"),
        ("Kiro: auto", "ACP agent"),
    ] {
        assert!(
            listed.iter().any(|r| r.1.contains(label) && r.2 == detail),
            "{label}"
        );
    }
    assert!(listed.iter().any(|r| r.2 == "Anthropic"));
    assert!(!listed.iter().any(|r| r.1 == "Grok default"));
    let Control::Label { text, .. } = &ui.node("model-error").unwrap().control else {
        panic!("listing notice")
    };
    let notices: Vec<&str> = text.lines().collect();
    assert_eq!(notices.len(), 2, "{text:?}");
    assert!(notices.contains(&"Antigravity models unavailable: not signed in"));
    assert!(
        notices.iter().any(|n| n.starts_with("Codex")),
        "a failed Codex listing shows a notice: {text:?}"
    );
    let cursor = listed.iter().find(|r| r.1 == "Cursor GPT-5").unwrap().0;
    assert!(ui.input("models", Input::Open(cursor)));
    assert!(ui.dismiss_dialog());
    let current = ui.model().current.clone();
    assert_eq!(ui.model().threads[&current].model.id, "cursor/gpt-5");
    let Control::Button { style, .. } = &ui.node("model").unwrap().control else {
        panic!("model chip")
    };
    let mark = style.as_ref().and_then(|s| s.svg);
    assert_eq!(mark, Some(provider_mark(AgentProvider::Cursor).bytes));
    assert!(ui.input("draft", Input::Edit("hello".into())));
    assert!(ui.input("send", Input::Activate));
    assert_eq!(sent.borrow()[0].model, "cursor/gpt-5");
}

#[test]
fn late_listings_keep_the_highlight_and_focus_where_the_user_left_them() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = window(Fake::default(), dir.path(), Rc::default());
    assert!(ui.input("model", Input::Activate));
    let mut pending = ui.take_requests();
    let catalog = pending.iter().position(|r| r.key() == Some(LIST)).unwrap();
    let done = pending.remove(catalog).run().unwrap();
    assert!(ui.complete(done));
    for request in pending {
        ui.complete(request.run().unwrap());
    }
    let chosen = rows(&ui)[2].0;
    assert!(ui.input("models", Input::Select(chosen)));
    ui.take_focus();
    finish(&mut ui);
    assert!(rows(&ui).iter().any(|r| r.1 == "Cursor GPT-5"));
    assert_eq!(ui.node("models").unwrap().selected, Some(chosen));
    assert_eq!(ui.take_focus(), None);
}

#[test]
fn unreadable_settings_and_unknown_acp_instances_offer_nothing() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let host = Fake {
        unreadable: true,
        ..Fake::default()
    };
    let mut ui = window(host, dir.path(), Rc::default());
    assert!(ui.input("model", Input::Activate));
    finish(&mut ui);
    assert!(ui.take_requests().is_empty());
    assert!(ui.node("model-empty").is_some());
    let Control::Label { text, .. } = &ui.node("model-error").unwrap().control else {
        panic!("settings notice")
    };
    assert_eq!(text, "Could not read provider settings: settings locked");
    assert!(ui.input("model-query", Input::Edit("codex/manual".into())));
    assert!(!ui.input("model-query", Input::Activate));
    assert!(ui.dismiss_dialog());

    let mut ui = window(Fake::default(), dir.path(), Rc::default());
    assert!(ui.input("model", Input::Activate));
    finish(&mut ui);
    finish(&mut ui);
    assert!(ui.input("model-query", Input::Edit("acp/other/auto".into())));
    assert!(!ui.input("model-query", Input::Activate));
    assert!(ui.input("model-query", Input::Edit("acp/kiro/fast".into())));
    assert!(ui.input("model-query", Input::Activate));
    let current = ui.model().current.clone();
    assert_eq!(ui.model().threads[&current].model.id, "acp/kiro/fast");
}

#[test]
fn phones_get_every_enabled_runtime_and_pick_by_provider() {
    let host = Fake {
        disabled: HashSet::from([AgentProvider::Claude, AgentProvider::Grok]),
        ..Fake::default()
    };
    let mut catalog = WriterCatalog::saved_model_metadata();
    extend_catalog(&host, Path::new("/project"), &mut catalog).unwrap();
    let dir = bruhs_os::temp::tempdir().unwrap();
    let ui = window(Fake::default(), dir.path(), Rc::default());
    let sidebar = ui.model();
    let choices = sidebar.phone_models(&sidebar.current, &catalog).unwrap();
    let providers: HashSet<_> = choices.iter().map(|c| c.provider).collect();
    assert!(providers.contains(&AgentProvider::Codex));
    assert!(providers.contains(&AgentProvider::Cursor));
    assert!(providers.contains(&AgentProvider::Acp));
    assert!(!providers.contains(&AgentProvider::Claude));
    assert!(!providers.contains(&AgentProvider::Grok));
    let picked = sidebar
        .phone_selection(&catalog, Some("cursor"), "cursor/gpt-5")
        .unwrap();
    assert_eq!(picked.id, "cursor/gpt-5");
    assert!(sidebar
        .phone_selection(&catalog, Some("codex"), "cursor/gpt-5")
        .is_none());
    let host = Fake {
        unreadable: true,
        ..Fake::default()
    };
    assert!(extend_catalog(&host, Path::new("/project"), &mut catalog).is_err());
}
