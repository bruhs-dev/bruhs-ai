use super::*;
use crate::chat::{self, Account, AccountStatus};
use bruhs_models::delivery::writer_catalog::WriterChoice;
use peel::{App, Session};
use std::task::{Context as TaskContext, Poll};

const CURRENT: &str = "codex/test";
const NEXT: &str = "codex/next";

fn sidebar() -> Sidebar {
    let mut model = chat::build(
        "Project".into(),
        Some(std::env::temp_dir().to_string_lossy().into_owned()),
        CURRENT.into(),
        Box::new(|_| panic!("a model change started a turn")),
    );
    model.models.load = Some(Arc::new(|_| panic!("unexpected catalog load")));
    model
}

fn row(id: &str) -> WriterCliModel {
    WriterCliModel {
        id: id.into(),
        provider: AgentProvider::Codex,
        label: id.into(),
        is_legacy: false,
        options: vec![],
    }
}

fn catalog() -> WriterCatalog {
    let mut next = row(NEXT);
    next.options.push(WriterOption {
        kind: OptionKind::Effort,
        default: "low".into(),
        choices: vec![WriterChoice::new("low", "Low")],
    });
    WriterCatalog {
        models: vec![row(CURRENT), next],
    }
}

#[test]
fn phone_models_bound_labels_and_response_and_never_offer_custom_or_mismatched_ids() {
    let mut model = sidebar();
    let id = model.current.clone();
    let mut catalog = catalog();
    catalog.models[1].label = format!("Next\n\u{202e}{}", "🍊".repeat(60));
    catalog.models.push(catalog.models[1].clone());
    let mut other = row("claude/other");
    other.provider = AgentProvider::Claude;
    catalog.models.push(other);
    let mut wrong = row("codex/wrong");
    wrong.provider = AgentProvider::Claude;
    catalog.models.push(wrong);
    for invalid in [
        "claude/mismatch",
        "codex/--bad",
        "codex/ bad",
        "codex/\u{200b}hidden",
        "",
    ] {
        catalog.models.push(row(invalid));
    }
    let choices = model.phone_models(&id, &catalog).unwrap();
    assert_eq!(
        choices.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        [CURRENT, NEXT, "claude/other"]
    );
    assert!(choices[1].label.starts_with("Next\\n"));
    assert!(!choices[1].label.contains('\u{202e}'));
    assert!(choices[1].label.len() <= 128);
    for invalid in [
        "claude/mismatch",
        "codex/wrong",
        "codex/custom",
        "next",
        "codex/ bad",
    ] {
        assert!(model
            .phone_set_model(&id, CURRENT, invalid, &catalog)
            .is_err());
    }
    catalog
        .models
        .extend((0..1200).map(|i| row(&format!("codex/model-{i}"))));
    let choices = model.phone_models(&id, &catalog).unwrap();
    assert!(serde_json::to_vec(&choices).unwrap().len() <= 31 * 1024 + 1);
    assert!(!choices.iter().any(|m| m.id == "codex/model-1199"));
    assert!(model
        .phone_set_model(&id, CURRENT, "codex/model-1199", &catalog)
        .is_err());
    assert_eq!(model.threads[&id].model.id, CURRENT);
}

#[test]
fn phone_switch_applies_exact_metadata_once_preserving_local_draft_and_defaults() {
    let mut model = sidebar();
    let id = model.current.clone();
    let catalog = catalog();
    let thread = model.threads.get_mut(&id).unwrap();
    thread.draft = "Unsent local text 🍊".into();
    let title = thread.title.clone();
    assert!(thread
        .model
        .options
        .set_choice(&catalog.models[1].options[0], "low"));
    assert!(model.phone_set_model(&id, NEXT, CURRENT, &catalog).is_err());
    assert!(model
        .phone_set_model(&id, CURRENT, CURRENT, &catalog)
        .is_err());
    assert!(!model.threads[&id].model.options.is_empty());
    assert_eq!(
        model.phone_set_model(&id, CURRENT, NEXT, &catalog),
        Ok(Dispatch::Applied)
    );
    let thread = &model.threads[&id];
    assert_eq!(thread.model.id, NEXT);
    assert!(thread.model.options.is_empty());
    assert_eq!(thread.model.metadata.as_deref(), Some(&catalog.models[1]));
    assert_eq!(thread.draft, "Unsent local text 🍊");
    assert_eq!(thread.title, title);
    assert_eq!(model.models.initial.id, CURRENT);
    assert_eq!(model.current, id);
    assert!(model.phone_set_model(&id, CURRENT, NEXT, &catalog).is_err());
    assert_eq!(model.threads[&id].model.id, NEXT);
}

#[test]
fn phone_model_changes_recheck_visibility_picker_and_unsettled_account() {
    let mut model = sidebar();
    let id = model.current.clone();
    let catalog = catalog();
    assert!(model.phone_models("missing", &catalog).is_none());
    model.models.picker = Some(Picker::default());
    assert!(model.phone_set_model(&id, CURRENT, NEXT, &catalog).is_err());
    assert!(model.models.is_open());
    model.models.picker = None;
    model.threads.get_mut(&id).unwrap().project = None;
    assert!(model.phone_models(&id, &catalog).is_none());
    assert!(model.phone_set_model(&id, CURRENT, NEXT, &catalog).is_err());
    model.threads.get_mut(&id).unwrap().project = Some(0);
    model.live.as_mut().unwrap().account =
        Some(Account::new(|_, _| std::future::pending::<AccountStatus>()));
    assert!(model.phone_set_model(&id, CURRENT, NEXT, &catalog).is_err());
    assert_eq!(model.threads[&id].model.id, CURRENT);
}

struct Pending;
impl chat::Turn for Pending {
    fn poll_event(&mut self, _: &mut TaskContext<'_>) -> Poll<chat::Event> {
        Poll::Pending
    }
}

struct Probe(Sidebar);
impl App for Probe {
    type Action = Action;
    fn view(&self) -> View<Action> {
        label("probe", "Test")
    }
    fn update(&mut self, action: Action, cx: &mut Context<Action>) {
        if !matches!(action, Action::Submit) {
            return self.0.update(action, cx);
        }
        let id = self.0.current.clone();
        let key = self.0.threads[&id].key;
        for (draft, active, queued) in [("Run", true, 0), ("Wait", true, 1), ("", false, 1)] {
            self.0.threads.get_mut(&id).unwrap().draft = draft.into();
            self.0.submit(cx);
            let live = self.0.live.as_ref().unwrap();
            assert_eq!(live.working(key), active);
            assert_eq!(live.phone_state(key).1, queued);
            assert!(self.0.phone_visible(&id));
            assert!(self
                .0
                .phone_set_model(&id, CURRENT, NEXT, &catalog())
                .is_err());
            assert_eq!(self.0.threads[&id].model.id, CURRENT);
        }
    }
}

#[test]
fn phone_switch_refuses_running_queued_and_interrupted_held_turns() {
    let model = chat::build(
        "Project".into(),
        Some(std::env::temp_dir().to_string_lossy().into_owned()),
        CURRENT.into(),
        Box::new(|_| Box::new(Pending)),
    );
    let mut ui = Session::new(Probe(model), 640., 480.);
    ui.dispatch(Action::Submit);
    let model = &ui.model().0;
    assert_eq!(model.threads[&model.current].title, "Run");
}
