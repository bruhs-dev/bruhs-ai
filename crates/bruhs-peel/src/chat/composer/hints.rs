use super::super::{Action, Context, Sidebar, Thread};
use crate::appearance;
use bruhs_models::{
    logic::{
        commands::insert_skill_mention,
        context_chip::{insert_chip, replace_range, retarget, ChipKind},
    },
    Uuid,
};
use peel::{column, label, list_box, row, spacer, ControlStyle, Item, Key, Rows, View};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub(crate) const LIST: Key = "draft-hints";
const SEARCH: &str = "draft-hint-search";
const DEBOUNCE: Duration = Duration::from_millis(40);
const EMPTY: &str = "No matches";
const NO_PROJECT: &str = "Open a project to attach a pull request.";
const KEYS: &str = "Enter to select  Esc to close";
const HEADER: u16 = 28;
const MAX_ROWS: usize = 8;

/// One pull request the `#` menu can attach as a context chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `open`, `draft`, `merged` or `closed` when it was looked up.
    pub state: String,
}

/// The `#` menu's matches, or why there are none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PullRequests {
    pub pulls: Vec<PullRequest>,
    pub error: Option<String>,
}

/// One skill the `$` menu can insert.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub description: String,
}

/// Desktop lookups behind the composer's `#` pull request and `$` skill
/// menus. Both may block and run on a worker.
pub trait ComposerHints: Send + Sync {
    /// Recent pull requests in the repository at `project`, filtered by
    /// `query`. A missing GitHub CLI is an empty list with an error.
    fn pull_requests(&self, project: &Path, query: &str) -> PullRequests;
    /// Skills the runtime of `model` reads from the home folder and
    /// `project`, filtered by `query`.
    fn skills(&self, model: &str, project: Option<&Path>, query: &str) -> Vec<Skill>;
}

impl crate::chat::DesktopServices {
    /// Offer pull requests after `#` and skills after `$` in the composer.
    #[must_use]
    pub fn with_composer_hints(mut self, host: impl ComposerHints + 'static) -> Self {
        self.hints = Some(Arc::new(host));
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Pull,
    Skill,
}

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Self::Pull => "Pull requests",
            Self::Skill => "Skills",
        }
    }
}

#[derive(Clone, Debug)]
enum Found {
    Pull(PullRequest),
    Skill(Skill),
}

#[derive(Default)]
pub(crate) struct State {
    pub(crate) host: Option<Arc<dyn ComposerHints>>,
    menu: Option<Menu>,
}

struct Menu {
    owner: u64,
    kind: Kind,
    token: Range<usize>,
    draft: String,
    found: Vec<Found>,
    error: Option<String>,
    rows: Rows,
    selected: usize,
}

#[derive(Clone)]
pub(crate) enum Event {
    Search,
    Pulls(String, PullRequests),
    Skills(String, Vec<Skill>),
    Move(bool),
    Pick(u64),
    Dismiss,
}

fn action(event: Event) -> Action {
    Action::Hint(event)
}

fn marker_span(text: &str, caret: usize, marker: char) -> Option<Range<usize>> {
    let before = text.get(..caret)?;
    for (index, ch) in before.char_indices().rev() {
        if ch.is_whitespace() {
            return None;
        }
        if ch == marker {
            let preceding = before[..index].chars().last();
            return preceding
                .is_none_or(char::is_whitespace)
                .then_some(index..caret);
        }
    }
    None
}

fn trigger(text: &str, caret: usize) -> Option<(Kind, Range<usize>)> {
    if let Some(span) = marker_span(text, caret, '#') {
        return Some((Kind::Pull, span));
    }
    let span = marker_span(text, caret, '$')?;
    let digit = text[span.start + 1..span.end].starts_with(|ch: char| ch.is_ascii_digit());
    (!digit).then_some((Kind::Skill, span))
}

impl Menu {
    fn query(&self) -> &str {
        &self.draft[self.token.start + 1..self.token.end]
    }

    fn current(&self, thread: &Thread) -> bool {
        self.owner == thread.key && self.draft == thread.draft
    }

    fn refresh(&mut self, cx: &mut Context<Action>) {
        let items = (0u64..).zip(&self.found).map(|(id, found)| match found {
            Found::Pull(pull) => Item::new(id, format!("#{} {}", pull.number, pull.title)),
            Found::Skill(skill) => {
                Item::new(id, format!("${}", skill.name)).trailing(skill.description.as_str())
            }
        });
        self.rows = Rows::new(items).expect("one row per hint");
        self.selected = self.selected.min(self.found.len().saturating_sub(1));
        if !self.found.is_empty() {
            cx.select(LIST, u64::try_from(self.selected).unwrap_or(u64::MAX));
        }
    }
}

impl Sidebar {
    fn hint_menu(&self) -> Option<&Menu> {
        let menu = self.live.as_ref()?.hints.menu.as_ref()?;
        (!self.prompts.is_open() && menu.current(&self.threads[&self.current])).then_some(menu)
    }

    pub(crate) fn hint_open(&self) -> bool {
        self.hint_menu().is_some()
    }

    pub(crate) fn close_hints(&mut self, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if live.hints.menu.take().is_some() {
            cx.cancel(SEARCH);
        }
    }

    pub(crate) fn detect_hints(&mut self, caret: Option<usize>, cx: &mut Context<Action>) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        let previous = live.hints.menu.take();
        if previous.is_some() {
            cx.cancel(SEARCH);
        }
        if live.hints.host.is_none() {
            return;
        }
        let thread = &self.threads[&self.current];
        let Some((kind, token)) = caret.and_then(|pos| trigger(&thread.draft, pos)) else {
            return;
        };
        if thread
            .chips
            .iter()
            .any(|chip| chip.start < token.end && token.start < chip.end)
        {
            return;
        }
        let (found, error) = match previous {
            Some(menu) if menu.kind == kind && menu.owner == thread.key && kind == Kind::Pull => {
                (menu.found, menu.error)
            }
            _ => (Vec::new(), None),
        };
        let mut menu = Menu {
            owner: thread.key,
            kind,
            token,
            draft: thread.draft.clone(),
            found,
            error,
            rows: Rows::default(),
            selected: 0,
        };
        let root = thread.reply.project_path();
        if kind == Kind::Pull && (root.is_empty() || !Path::new(root).is_dir()) {
            menu.found.clear();
            menu.error = Some(NO_PROJECT.into());
            menu.refresh(cx);
            live.hints.menu = Some(menu);
            return;
        }
        menu.refresh(cx);
        live.hints.menu = Some(menu);
        cx.after(SEARCH, DEBOUNCE, action(Event::Search));
    }

    pub(crate) fn hint_input(&self, input: View<Action>) -> View<Action> {
        let Some(menu) = self.hint_menu() else {
            return input;
        };
        let input = input.guard_suggestions(menu.token.end, action(Event::Dismiss));
        if menu.found.is_empty() {
            return input;
        }
        input.on_arrows(action(Event::Move(false)), action(Event::Move(true)))
    }

    pub(crate) fn hint_ready(&self) -> Option<bool> {
        self.hint_menu().map(|menu| !menu.found.is_empty())
    }

    pub(crate) fn hint_cancel(&self, key: &str) -> Option<Action> {
        (matches!(key, "draft" | LIST) && self.hint_open()).then_some(action(Event::Dismiss))
    }

    pub(crate) fn hint_view(
        &self,
        draft: View<Action>,
        height: u16,
        compact: bool,
    ) -> (View<Action>, u16) {
        let Some(menu) = self.hint_menu() else {
            return (draft, 0);
        };
        let muted = peel::Rgb::from_hex(appearance::prose().palette.text[4]);
        let small = |key, text: &str| {
            label(key, text).control_style(ControlStyle {
                text: peel::TextStyle {
                    foreground: Some(muted),
                    ..appearance::small_label()
                },
                ..Default::default()
            })
        };
        let header = row([
            spacer().width(6),
            small("draft-hints-title", menu.kind.title()),
            spacer(),
            small("draft-hints-keys", KEYS),
            spacer().width(6),
        ])
        .gap(0)
        .center_items()
        .height(HEADER);
        let (content, h) = if menu.found.is_empty() {
            let message = menu.error.as_deref().unwrap_or(EMPTY);
            (small("draft-hints-status", message).height(30), 30)
        } else {
            let count = u16::try_from(menu.found.len().min(MAX_ROWS)).expect("visible hints");
            (
                list_box(LIST, menu.kind.title(), menu.rows.clone(), |id| {
                    action(Event::Pick(id))
                })
                .wrap_navigation(),
                count * if compact { 38 } else { 30 },
            )
        };
        let inner = h + HEADER;
        let extra = inner + 18;
        let panel = column([header, content.height(h)])
            .gap(0)
            .height(inner + 12)
            .padding(6)
            .background(appearance::theme().surface)
            .corner_radius(12);
        (column([panel, draft]).gap(6).height(height + extra), extra)
    }

    pub(crate) fn accept_hint(&mut self, cx: &mut Context<Action>) -> bool {
        let Some(menu) = self.hint_menu() else {
            return false;
        };
        let Some(id) = menu.rows.items().get(menu.selected).map(|item| item.id) else {
            return false;
        };
        self.hint_event(Event::Pick(id), cx);
        true
    }

    pub(crate) fn hint_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Search => self.search_hints(cx),
            Event::Pulls(query, list) => {
                if let Some(menu) = self.query_menu(&query, Kind::Pull) {
                    menu.found = list.pulls.into_iter().map(Found::Pull).collect();
                    menu.error = list.error;
                    menu.refresh(cx);
                }
            }
            Event::Skills(query, skills) => {
                if let Some(menu) = self.query_menu(&query, Kind::Skill) {
                    menu.found = skills.into_iter().map(Found::Skill).collect();
                    menu.error = None;
                    menu.refresh(cx);
                }
            }
            Event::Move(down) => {
                let Some(menu) = self.live.as_mut().and_then(|live| live.hints.menu.as_mut())
                else {
                    return;
                };
                let count = menu.found.len();
                if count == 0 {
                    return;
                }
                menu.selected = (menu.selected + if down { 1 } else { count - 1 }) % count;
                cx.select(LIST, u64::try_from(menu.selected).unwrap_or(u64::MAX));
            }
            Event::Dismiss => {
                self.close_hints(cx);
                cx.focus("draft");
            }
            Event::Pick(id) => self.pick_hint(id, cx),
        }
    }

    fn query_menu(&mut self, query: &str, kind: Kind) -> Option<&mut Menu> {
        let menu = self.live.as_mut()?.hints.menu.as_mut()?;
        (menu.kind == kind && menu.query() == query).then_some(menu)
    }

    fn search_hints(&mut self, cx: &mut Context<Action>) {
        let Some(menu) = self.hint_menu() else {
            return;
        };
        let Some(host) = self.live.as_ref().and_then(|live| live.hints.host.clone()) else {
            return;
        };
        let thread = &self.threads[&self.current];
        let query = menu.query().to_owned();
        let root = thread.reply.project_path();
        let project = (!root.is_empty()).then(|| PathBuf::from(root));
        match menu.kind {
            Kind::Pull => cx.latest(SEARCH, move || {
                let project = project.unwrap_or_default();
                action(Event::Pulls(
                    query.clone(),
                    host.pull_requests(&project, &query),
                ))
            }),
            Kind::Skill => {
                let model = thread.model.id.clone();
                cx.latest(SEARCH, move || {
                    let skills = host.skills(&model, project.as_deref(), &query);
                    action(Event::Skills(query, skills))
                });
            }
        }
    }

    fn pick_hint(&mut self, id: u64, cx: &mut Context<Action>) {
        let Some(menu) = self.hint_menu() else {
            return;
        };
        let Some(found) = usize::try_from(id)
            .ok()
            .and_then(|index| menu.found.get(index))
            .cloned()
        else {
            return;
        };
        let token = menu.token.clone();
        self.close_hints(cx);
        let thread = self.threads.get_mut(&self.current).expect("active thread");
        match found {
            Found::Pull(pull) => {
                let (text, kept) =
                    replace_range(&thread.draft, &thread.chips, token.start, token.end, "");
                let kind = ChipKind::PullRequest {
                    number: pull.number,
                    title: pull.title,
                    url: pull.url,
                    state: pull.state,
                };
                let (next, caret, chips) =
                    insert_chip(&text, &kept, token.start, Uuid::new_v4().to_string(), kind);
                thread.draft = next;
                thread.chips = chips;
                cx.focus_at("draft", caret);
            }
            Found::Skill(skill) => {
                let (next, caret) = insert_skill_mention(&thread.draft, token.end, &skill.name);
                thread.chips = retarget(&thread.chips, &thread.draft, &next);
                thread.draft = next;
                cx.focus_at("draft", caret);
            }
        }
    }
}
