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
    cursor: Option<Vec<ModelChoice>>,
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
                models: self
                    .cursor
                    .clone()
                    .unwrap_or_else(|| vec![choice("cursor/gpt-5", "Cursor GPT-5", provider)]),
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

fn tabs(ui: &Session<crate::Sidebar>) -> Vec<(u64, String, bool)> {
    let Control::List { rows, .. } = &ui.node(super::super::browse::RAIL).unwrap().control else {
        panic!("provider rail")
    };
    rows.items()
        .iter()
        .map(|r| (r.id, r.label.to_string(), r.emphasized))
        .collect()
}

fn open_tab(ui: &mut Session<crate::Sidebar>, label: &str) {
    let id = tabs(ui)
        .into_iter()
        .find(|t| t.1 == label)
        .unwrap_or_else(|| panic!("{label} tab"))
        .0;
    assert!(ui.input(super::super::browse::RAIL, Input::Open(id)));
}

fn everywhere(ui: &mut Session<crate::Sidebar>) -> Vec<(u64, String, String)> {
    let start = tabs(ui).into_iter().find(|t| t.2).unwrap().1;
    let mut all = Vec::new();
    for (_, label, _) in tabs(ui) {
        open_tab(ui, &label);
        if ui.node("models").is_some() {
            all.extend(rows(ui).into_iter().map(|r| (r.0, r.1, r.2)));
        }
    }
    open_tab(ui, &start);
    all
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
    let before = everywhere(&mut ui);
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
    let listed = everywhere(&mut ui);
    for (label, detail) in [
        ("GPT-5.5", "OpenAI Codex"),
        ("Cursor GPT-5", "OpenAI via Cursor"),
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
    open_tab(&mut ui, "Cursor");
    let cursor = rows(&ui)
        .into_iter()
        .find(|r| r.1 == "Cursor GPT-5")
        .unwrap()
        .0;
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
    assert!(tabs(&ui).iter().any(|t| t.1 == "Cursor"));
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

fn listed_window(host: Fake) -> (Session<crate::Sidebar>, bruhs_os::temp::TempDir) {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut ui = window(host, dir.path(), Rc::default());
    assert!(ui.input("model", Input::Activate));
    finish(&mut ui);
    finish(&mut ui);
    (ui, dir)
}

fn options(ui: &Session<crate::Sidebar>) -> Vec<(u64, String, String, String)> {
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
                r.trailing.as_deref().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[test]
fn provider_tabs_browse_one_runtime_at_a_time_and_search_spans_them_all() {
    let (mut ui, _dir) = listed_window(Fake::default());
    let rail: Vec<_> = tabs(&ui).into_iter().map(|t| (t.1, t.2)).collect();
    assert_eq!(rail[0], ("Favorites".into(), false));
    assert!(rail.contains(&("OpenAI Codex".into(), true)), "{rail:?}");
    for name in ["Anthropic", "Cursor", "Kiro"] {
        assert!(rail.iter().any(|t| t.0 == name), "{name} in {rail:?}");
    }
    assert!(rows(&ui).iter().all(|r| r.2 == "OpenAI Codex"));
    open_tab(&mut ui, "Cursor");
    assert_eq!(ui.take_focus(), Some("model-query"));
    let cursor: Vec<_> = rows(&ui).into_iter().map(|r| r.1).collect();
    assert_eq!(cursor, ["Cursor default", "Cursor GPT-5"]);
    open_tab(&mut ui, "Kiro");
    assert_eq!(rows(&ui)[0].1, "Kiro: auto");
    open_tab(&mut ui, "Favorites");
    assert_eq!(
        ui.node("model-empty").unwrap().control.name(),
        "No favorites yet"
    );
    assert!(ui.input("model-query", Input::Edit("gpt-5".into())));
    assert!(
        ui.node("model-providers").is_none(),
        "search hides the rail"
    );
    let found = rows(&ui);
    assert!(found.iter().any(|r| r.1 == "Cursor GPT-5"));
    assert!(found.iter().any(|r| r.2 == "OpenAI Codex"));
    assert!(ui.input("model-query", Input::Edit(String::new())));
    assert!(tabs(&ui)
        .iter()
        .find(|t| t.2)
        .is_some_and(|t| t.1 == "Favorites"));
}

#[test]
fn command_shift_arrows_cycle_the_provider_tabs() {
    let (mut ui, _dir) = listed_window(Fake::default());
    let names: Vec<_> = tabs(&ui).into_iter().map(|t| t.1).collect();
    let active = |ui: &Session<crate::Sidebar>| tabs(ui).into_iter().find(|t| t.2).unwrap().1;
    let start = names.iter().position(|n| *n == active(&ui)).unwrap();
    let down = peel::Shortcut {
        primary: true,
        key: peel::ShortcutKey::Down,
        shift: true,
        alt: false,
    };
    assert!(ui.shortcut(down, Some("model-query")));
    assert_eq!(active(&ui), names[(start + 1) % names.len()]);
    let up = peel::Shortcut {
        key: peel::ShortcutKey::Up,
        ..down
    };
    assert!(ui.shortcut(up, Some("model-query")));
    assert!(ui.shortcut(up, Some("model-query")));
    assert_eq!(active(&ui), names[(start + names.len() - 1) % names.len()]);
}

#[test]
fn favorites_open_first_and_show_more_is_kept_per_tab() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    let mut model = chat::build(
        "Project".into(),
        Some(dir.path().to_string_lossy().into_owned()),
        "codex/gpt-5.5".into(),
        Box::new(|_| panic!("no turn")),
    );
    model.models.load = Some(Arc::new(|_| {
        let mut catalog = WriterCatalog::saved_model_metadata();
        for m in &mut catalog.models {
            m.is_legacy |= m.id == "gpt-5.4";
        }
        Ok(catalog)
    }));
    model.models.favorites.insert(favorite_key("cursor/gpt-5"));
    model.models.runtimes = Some(Arc::new(Fake::default()));
    let mut ui = Session::new(model, 1280., 740.);
    assert!(ui.input("model", Input::Activate));
    finish(&mut ui);
    finish(&mut ui);
    assert_eq!(tabs(&ui).into_iter().find(|t| t.2).unwrap().1, "Favorites");
    assert_eq!(rows(&ui)[0].1, "Cursor GPT-5");
    open_tab(&mut ui, "OpenAI Codex");
    let more = rows(&ui).last().unwrap().clone();
    assert_eq!(more.1, "Show more");
    assert!(ui.input("models", Input::Open(more.0)));
    assert!(rows(&ui).iter().any(|r| r.1 == "GPT-5.4"));
    assert_eq!(rows(&ui).last().unwrap().1, "Show less");
    open_tab(&mut ui, "Cursor");
    open_tab(&mut ui, "OpenAI Codex");
    assert!(rows(&ui).iter().any(|r| r.1 == "GPT-5.4"), "kept open");
}

#[test]
fn cursor_effort_variants_share_one_row_and_choose_their_effort_beside_it() {
    let variants = [("low", "Low"), ("medium", "Medium"), ("high", "High")].map(|(id, name)| {
        choice(
            &format!("cursor/gpt-5.5-{id}"),
            &format!("GPT-5.5 {name}"),
            AgentProvider::Cursor,
        )
    });
    let mut listed = variants.to_vec();
    listed.push(choice(
        "cursor/composer-2",
        "Composer 2",
        AgentProvider::Cursor,
    ));
    let (mut ui, _dir) = listed_window(Fake {
        cursor: Some(listed),
        ..Fake::default()
    });
    open_tab(&mut ui, "Cursor");
    let shown = rows(&ui);
    assert_eq!(
        shown.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["Cursor default", "GPT-5.5", "Composer 2"]
    );
    assert_eq!(shown[1].2, "OpenAI via Cursor");
    assert!(ui.input("models", Input::Open(shown[1].0)));
    let current = ui.model().current.clone();
    assert_eq!(ui.model().threads[&current].model.id, "cursor/gpt-5.5-low");
    assert_eq!(ui.take_focus(), Some("model-options"));
    let efforts = options(&ui);
    assert_eq!(
        efforts
            .iter()
            .take(3)
            .map(|o| (o.1.as_str(), o.2.as_str(), o.3.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Low", "Effort", "✓"),
            ("Medium", "Effort", ""),
            ("High", "Effort", "")
        ]
    );
    assert!(ui.input("model-options", Input::Open(efforts[2].0)));
    assert_eq!(ui.model().threads[&current].model.id, "cursor/gpt-5.5-high");
    let efforts = options(&ui);
    assert_eq!(efforts[2].3, "✓");
    assert_eq!(
        ui.node("model-options").unwrap().selected,
        Some(efforts[2].0)
    );
    assert_eq!(rows(&ui)[1].1, "GPT-5.5");
}

#[test]
fn numbered_shortcuts_count_cursor_efforts_before_the_next_model() {
    let models = [
        ("gpt-5.5-low", "GPT-5.5 Low"),
        ("gpt-5.5-medium", "GPT-5.5 Medium"),
        ("gpt-5.5-high", "GPT-5.5 High"),
        ("composer-2", "Composer 2"),
    ]
    .map(|(id, name)| choice(&format!("cursor/{id}"), name, AgentProvider::Cursor));
    let (mut ui, _dir) = listed_window(Fake {
        cursor: Some(models.to_vec()),
        ..Fake::default()
    });
    open_tab(&mut ui, "Cursor");
    let shortcut = |key| peel::Shortcut {
        primary: true,
        key: peel::ShortcutKey::Character(key),
        shift: false,
        alt: false,
    };
    let current = ui.model().current.clone();
    for (digit, index) in [('3', 1), ('4', 2), ('2', 0), ('5', 3)] {
        assert!(ui.shortcut(shortcut(digit), Some("model-query")));
        assert_eq!(
            ui.model().threads[&current].model.id,
            models[index].id,
            "Command numbers must count each grouped effort"
        );
    }
    assert!(ui.input("model-query", Input::Edit("cursor gpt-5.5".into())));
    assert!(ui.shortcut(shortcut('2'), Some("model-query")));
    assert_eq!(ui.model().threads[&current].model.id, models[1].id);
    assert!(!ui.shortcut(shortcut('4'), Some("model-query")));
    assert_eq!(ui.model().threads[&current].model.id, models[1].id);
}

#[test]
fn picker_routes_each_enabled_runtime_without_replacing_the_thread_draft() {
    let dir = bruhs_os::temp::tempdir().unwrap();
    for provider in AgentProvider::ALL {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let mut ui = window(Fake::default(), dir.path(), sent.clone());
        let thread = ui.model().current.clone();
        let draft = "Compare 🍊 and 梨";
        assert!(ui.input("draft", Input::Edit(draft.into())));
        assert!(ui.input("model", Input::Activate));
        finish(&mut ui);
        finish(&mut ui);
        let tab = if provider == AgentProvider::Acp {
            "Kiro"
        } else {
            provider_label(provider)
        };
        open_tab(&mut ui, tab);
        let row = rows(&ui)[0].0;
        assert!(ui.input("models", Input::Open(row)));
        assert!(ui.dismiss_dialog());
        assert_eq!(ui.model().current, thread);
        let selected = &ui.model().threads[&thread];
        assert_eq!(selected.draft, draft, "{tab}");
        let model = selected.model.id.clone();
        assert_eq!(AgentProvider::for_model(&model), provider, "{tab}");
        assert!(sent.borrow().is_empty());
        assert!(ui.input("send", Input::Activate));
        assert_eq!(sent.borrow().len(), 1);
        assert_eq!(sent.borrow()[0].model, model, "{tab}");
    }
}
