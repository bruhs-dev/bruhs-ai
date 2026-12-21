use super::{Action, Context, Sidebar, Thread};
use crate::{appearance, panel};
use bruhs_models::{
    logic::context_chip::{insert_chip, replace_range, retarget, ChipKind},
    Uuid,
};
use peel::{button, column, label, list_box, Item, Rows, View};
use std::{ops::Range, time::Duration};

const SEARCH: &str = "draft-mention-search";
const LIST: &str = "draft-mentions";

#[derive(Default)]
pub(crate) struct State {
    next_id: u64,
    menu: Option<Menu>,
}

struct Menu {
    owner: u64,
    project: Option<usize>,
    token: Range<usize>,
    draft: String,
    targets: Vec<ChipKind>,
    rows: Rows,
    selected: usize,
    searching: bool,
    unavailable: bool,
}

#[derive(Clone)]
pub(crate) enum Event {
    Start,
    Edit(String, Option<Range<usize>>),
    Search,
    Matches(Result<Vec<panel::Entry>, String>),
    Move(bool),
    Pick(u64),
    Dismiss,
}

fn action(event: Event) -> Action {
    Action::Mention(event)
}

fn trigger(text: &str, caret: usize) -> Option<Range<usize>> {
    let before = text.get(..caret)?;
    let at = before.rfind('@')?;
    let prefix = &text[..at];
    if (!prefix.is_empty() && !prefix.ends_with(char::is_whitespace))
        || before[at..].contains(char::is_whitespace)
    {
        return None;
    }
    Some(at..caret)
}

impl Menu {
    fn current(&self, thread: &Thread) -> bool {
        self.owner == thread.key && self.project == thread.project && self.draft == thread.draft
    }

    fn refresh(&mut self, next: &mut u64, cx: &mut Context<Action>) {
        self.rows = Rows::new(self.targets.iter().enumerate().map(|(index, target)| {
            let id = self.rows.items().get(index).map_or_else(
                || {
                    *next += 1;
                    *next
                },
                |item| item.id,
            );
            let (label, kind) = match target {
                ChipKind::File { path } => (
                    path,
                    if path.ends_with('/') {
                        "Folder"
                    } else {
                        "File"
                    },
                ),
                ChipKind::Thread { title, .. } => (title, "Chat"),
                _ => unreachable!(),
            };
            Item::new(id, label.as_str()).trailing(kind)
        }))
        .expect("distinct suggestions");
        if let Some(item) = self.rows.items().get(self.selected) {
            cx.select(LIST, item.id);
        }
    }
}

impl Sidebar {
    pub(crate) fn mention_open(&self) -> bool {
        self.mention_menu().is_some()
    }

    fn mention_menu(&self) -> Option<&Menu> {
        let menu = self.mentions.menu.as_ref()?;
        (!self.prompts.is_open() && menu.current(&self.threads[&self.current])).then_some(menu)
    }

    pub(crate) fn close_mentions(&mut self, cx: &mut Context<Action>) {
        if self.mentions.menu.take().is_some() {
            cx.cancel(SEARCH);
        }
    }

    pub(crate) fn reconcile_mentions(&mut self, cx: &mut Context<Action>) {
        if self.dock.page.away() || !self.hint_open() {
            self.close_hints(cx);
        }
        if self.mentions.menu.is_some() && (self.dock.page.away() || self.mention_menu().is_none())
        {
            self.close_mentions(cx);
        }
    }

    pub(crate) fn edit_draft(
        &mut self,
        value: String,
        caret: Option<usize>,
        cx: &mut Context<Action>,
    ) {
        self.close_mentions(cx);
        let Some(thread) = self.threads.get_mut(&self.current) else {
            return;
        };
        thread.chips = retarget(&thread.chips, &thread.draft, &value);
        thread.draft = value;
        self.prediction_edited(cx);
        self.slash_edited();
        if self.live.is_none() {
            return;
        }
        let thread = &self.threads[&self.current];
        let Some(token) = caret.and_then(|pos| trigger(&thread.draft, pos)) else {
            return self.detect_hints(caret, cx);
        };
        self.close_hints(cx);
        let thread = &self.threads[&self.current];
        let Some(live) = &self.live else { return };
        if thread
            .chips
            .iter()
            .any(|chip| chip.start < token.end && token.start < chip.end)
        {
            return;
        }
        let query = thread.draft[token.start + 1..token.end].to_lowercase();
        let targets = self
            .active_ids()
            .filter(|id| **id != self.current)
            .filter(|id| {
                query.is_empty() || self.threads[*id].title.to_lowercase().contains(&query)
            })
            .take(8)
            .map(|id| ChipKind::Thread {
                thread_id: id.clone(),
                title: self.threads[id].title.clone(),
            })
            .collect();
        let searching = thread.project.is_some()
            && !live.missing_project(thread)
            && self.panel.service.is_some();
        let mut menu = Menu {
            owner: thread.key,
            project: thread.project,
            token,
            draft: thread.draft.clone(),
            targets,
            rows: Rows::default(),
            selected: 0,
            searching,
            unavailable: false,
        };
        menu.refresh(&mut self.mentions.next_id, cx);
        self.mentions.menu = Some(menu);
        if searching {
            cx.after(SEARCH, Duration::from_millis(40), action(Event::Search));
        }
    }

    pub(crate) fn mention_input(&self, input: View<Action>) -> View<Action> {
        let input = input.on_edit_selection(
            if self
                .live
                .as_ref()
                .is_some_and(|live| live.formatting.pending())
            {
                |_| true
            } else {
                |value| value.contains(['@', '#', '$'])
            },
            |text, range| action(Event::Edit(text, range)),
        );
        let Some(menu) = self.mention_menu() else {
            return self.hint_input(input);
        };
        let input = input.guard_suggestions(menu.token.end, action(Event::Dismiss));
        if menu.targets.is_empty() {
            return input;
        }
        input.on_arrows(action(Event::Move(false)), action(Event::Move(true)))
    }

    pub(crate) fn mention_button(&self, height: u16) -> Option<(View<Action>, u16)> {
        let ready = match self.mention_menu() {
            Some(menu) if menu.targets.is_empty() && !menu.searching => return None,
            Some(menu) => !menu.targets.is_empty(),
            None => self.hint_ready()?,
        };
        Some((
            button("send", "Insert", Action::Submit)
                .enabled(ready)
                .height(height)
                .width(68),
            68,
        ))
    }

    pub(crate) fn mention_cancel(&self, key: &str) -> Option<Action> {
        (matches!(key, "draft" | LIST) && self.mention_menu().is_some())
            .then_some(action(Event::Dismiss))
            .or_else(|| self.hint_cancel(key))
    }

    pub(crate) fn mention_view(
        &self,
        draft: View<Action>,
        height: u16,
        compact: bool,
    ) -> (View<Action>, u16) {
        let Some(menu) = self.mention_menu() else {
            if self.hint_open() {
                return self.hint_view(draft, height, compact);
            }
            return self.with_suggestions(draft, height, compact);
        };
        let (content, h) = if menu.targets.is_empty() {
            let message = if menu.searching {
                "Searching project…"
            } else if menu.unavailable {
                "Project search unavailable"
            } else if menu.project.is_none() {
                "No matching chats. Choose a project to find files."
            } else {
                "No matching files or chats"
            };
            (label("mention-status", message), 30)
        } else {
            let count = u16::try_from(menu.targets.len().min(4)).expect("visible suggestions");
            (
                list_box(LIST, "Files and chats", menu.rows.clone(), |id| {
                    action(Event::Pick(id))
                })
                .wrap_navigation(),
                count * if compact { 38 } else { 30 },
            )
        };
        let extra = h + 18;
        let panel = column([content])
            .height(h + 12)
            .padding(6)
            .background(appearance::theme().surface)
            .corner_radius(12);
        (column([panel, draft]).gap(6).height(height + extra), extra)
    }

    pub(super) fn accept_mention(&mut self, cx: &mut Context<Action>) -> bool {
        let Some(menu) = self.mention_menu() else {
            return self.accept_hint(cx);
        };
        if let Some(item) = menu.rows.items().get(menu.selected) {
            self.mention_event(Event::Pick(item.id), cx);
            return true;
        }
        menu.searching
    }

    pub(crate) fn mention_event(&mut self, event: Event, cx: &mut Context<Action>) {
        match event {
            Event::Start => {
                if self.live.is_none() {
                    return;
                }
                let mut draft = self.threads[&self.current].draft.clone();
                if !draft.is_empty() && !draft.ends_with(char::is_whitespace) {
                    draft.push(' ');
                }
                draft.push('@');
                let end = draft.len();
                self.edit_draft(draft, Some(end), cx);
                cx.focus_at("draft", end);
            }
            Event::Edit(value, range) => {
                let caret = range.filter(Range::is_empty).map(|r| r.start);
                self.commit_draft(value, caret, cx);
            }
            Event::Dismiss => {
                self.close_mentions(cx);
                cx.focus("draft");
            }
            Event::Search => {
                let Some(menu) = self.mention_menu() else {
                    return;
                };
                let Some(index) = menu.project else { return };
                let Some(service) = self.panel.service.clone() else {
                    return;
                };
                let root = self.projects[index].path.clone();
                let query = menu.draft[menu.token.start + 1..menu.token.end].to_owned();
                cx.latest(SEARCH, move || {
                    action(Event::Matches(service.mentions(&root, &query)))
                });
            }
            Event::Matches(result) => {
                let Some(menu) = self.mentions.menu.as_mut() else {
                    return;
                };
                menu.searching = false;
                menu.unavailable = result.is_err();
                menu.targets.extend(
                    result
                        .unwrap_or_default()
                        .into_iter()
                        .map(|file| ChipKind::File { path: file.path }),
                );
                menu.refresh(&mut self.mentions.next_id, cx);
            }
            Event::Move(down) => {
                let Some(menu) = self.mentions.menu.as_mut() else {
                    return;
                };
                let count = menu.targets.len();
                if count == 0 {
                    return;
                }
                menu.selected = (menu.selected + if down { 1 } else { count - 1 }) % count;
                cx.select(LIST, menu.rows.items()[menu.selected].id);
            }
            Event::Pick(id) => {
                let Some(menu) = self.mention_menu() else {
                    return;
                };
                let Some(index) = menu.rows.items().iter().position(|row| row.id == id) else {
                    return;
                };
                let target = menu.targets[index].clone();
                let token = menu.token.clone();
                self.close_mentions(cx);
                if let ChipKind::Thread { thread_id, title } = &target {
                    if !self
                        .threads
                        .get(thread_id)
                        .is_some_and(|t| t.title == *title)
                    {
                        return;
                    }
                }
                let thread = self.threads.get_mut(&self.current).expect("active thread");
                let (text, kept) =
                    replace_range(&thread.draft, &thread.chips, token.start, token.end, "");
                let (next, caret, chips) = insert_chip(
                    &text,
                    &kept,
                    token.start,
                    Uuid::new_v4().to_string(),
                    target,
                );
                thread.draft = next;
                thread.chips = chips;
                cx.focus_at("draft", caret);
            }
        }
    }
}
