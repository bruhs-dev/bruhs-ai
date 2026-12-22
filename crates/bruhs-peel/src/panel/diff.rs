use super::{review::Patch, Action, Context, Event, Item, Panel, Rows, Sidebar, Tool, READ};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Working,
    Turn(usize),
}

#[derive(Default)]
pub(super) struct Review {
    pub(super) thread: Option<u64>,
    requested: Option<Scope>,
    pub(super) label: String,
    pub(super) menu: Option<Rows>,
    pub(super) options: Vec<(u64, Scope)>,
}

impl Review {
    pub(super) fn for_thread(key: u64) -> Self {
        Self {
            thread: Some(key),
            ..Default::default()
        }
    }
}

impl Panel {
    pub(super) fn read_turn(
        &mut self,
        history: &crate::snapshot::History,
        cx: &mut Context<Action>,
    ) -> bool {
        let turns = history.changes();
        let selected = match self.review.requested {
            Some(Scope::Working) => None,
            Some(Scope::Turn(i)) => turns
                .iter()
                .find(|t| t.message == i)
                .or_else(|| turns.last()),
            None => turns.last(),
        };
        let Some(turn) = selected else {
            self.review.label = "Uncommitted".into();
            return false;
        };
        self.review.label.clone_from(&turn.label);
        let root = self.root.map(|_| self.checkout.as_str());
        let key = Patch::scope(root.unwrap_or_default(), Some(history.change_prompt(turn)));
        let source = history.change_source(turn.message);
        let root = root.map(str::to_owned);
        let hide = self.hide_whitespace;
        let split = self.split;
        self.busy = true;
        cx.latest(READ, move || {
            Action::Panel(Event::Patch(Arc::new(Patch::turn(
                key,
                &source,
                root.as_deref(),
                hide,
                split,
            ))))
        });
        true
    }
}

impl Sidebar {
    pub(crate) fn refresh_diff(&mut self, key: u64, message: usize, cx: &mut Context<Action>) {
        let p = &self.panel;
        if p.review.thread != Some(key) || !p.open || p.active != Tool::Diff {
            return;
        }
        let menu = p.review.menu.is_some();
        if p.review
            .requested
            .is_none_or(|scope| scope == Scope::Turn(message))
        {
            self.read_panel(cx);
        }
        if menu {
            self.open_scopes(cx);
        }
    }

    pub(crate) fn retry_diff(&mut self, cx: &mut Context<Action>) {
        let p = &mut self.panel;
        if let Some(Scope::Turn(i)) = p.review.requested {
            if !self.threads[&self.current]
                .reply
                .changes()
                .iter()
                .any(|t| t.message == i)
            {
                p.review.requested = None;
            }
        }
        if p.open && p.active == Tool::Diff && p.review.requested.is_none() {
            self.read_panel(cx);
        }
    }

    pub(crate) fn open_working_changes(&mut self, cx: &mut Context<Action>) {
        self.panel.review.requested = Some(Scope::Working);
        self.show_tool(Tool::Diff, cx);
    }

    pub(super) fn show_completed_diff(&mut self, message: usize, cx: &mut Context<Action>) {
        self.panel.review.requested = Some(Scope::Turn(message));
        self.present_tool(Tool::Diff, false, cx);
    }

    pub(super) fn open_diff(&mut self, key: u64, message: usize, cx: &mut Context<Action>) {
        let thread = &self.threads[&self.current];
        if thread.key == key && thread.reply.changes().iter().any(|t| t.message == message) {
            self.panel.review.requested = Some(Scope::Turn(message));
            self.show_tool(Tool::Diff, cx);
        }
    }

    pub(super) fn open_scopes(&mut self, cx: &mut Context<Action>) {
        let p = &mut self.panel;
        if !p.open || p.active != Tool::Diff {
            return;
        }
        let turns = self.threads[&self.current].reply.changes();
        p.review.options.clear();
        let mut rows = Vec::with_capacity(turns.len() + 1);
        p.serial += 1;
        p.review.options.push((p.serial, Scope::Working));
        rows.push(Item::new(p.serial, "Uncommitted"));
        for turn in turns {
            p.serial += 1;
            p.review.options.push((p.serial, Scope::Turn(turn.message)));
            rows.push(Item::new(p.serial, turn.label.as_str()).trailing(format!(
                "{} file{}",
                turn.files,
                if turn.files == 1 { "" } else { "s" }
            )));
        }
        let selected = p
            .review
            .requested
            .or_else(|| turns.last().map(|t| Scope::Turn(t.message)))
            .unwrap_or(Scope::Working);
        let id = p
            .review
            .options
            .iter()
            .find(|(_, s)| *s == selected)
            .map_or(p.serial, |(id, _)| *id);
        p.review.menu = Some(Rows::new(rows).expect("distinct scope ids"));
        cx.focus("panel-scopes");
        cx.select("panel-scopes", id);
    }

    pub(super) fn select_scope(&mut self, id: u64, cx: &mut Context<Action>) {
        let r = &mut self.panel.review;
        if r.menu.is_none() {
            return;
        }
        if let Some(&(_, scope)) = r.options.iter().find(|(key, _)| *key == id) {
            r.requested = Some(scope);
            self.read_panel(cx);
            cx.focus("panel-scope");
        }
    }
}
