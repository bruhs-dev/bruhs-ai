use super::{pull::Review, Action, Context, Event, Panel, Sidebar, Tool};
use crate::chat::PullRequest;
use bruhs_models::logic::branch_pull::{branch_pull_key, should_open_branch_pull};
use std::sync::Arc;

const READ: &str = "branch-review";

#[derive(Default)]
pub(super) struct State {
    checkout: Option<(u64, String, String)>,
    pub(super) cached: Option<Review>,
    opened: Option<String>,
    completed: Option<u64>,
    manual: bool,
}

impl Panel {
    pub(super) fn prefer_manual_panel(&mut self) {
        self.branch.manual = true;
    }

    fn linked_review(&self) -> bool {
        self.pull.as_ref().is_some_and(|p| p.linked)
    }
}

impl Sidebar {
    fn may_suggest_panel(&self) -> bool {
        !self.panel.manual_panels
            && !self.panel.branch.manual
            && !self.panel.linked_review()
            && !self.dock.page.away()
            && !self.dock.open()
            && !self.panel.adding
            && !self.details_modal()
    }

    pub(crate) fn review_completed_turn(&mut self, cx: &mut Context<Action>) {
        let thread = &self.threads[&self.current];
        if self.panel.service.is_none()
            || thread.project.is_none()
            || thread.reply.project_path().is_empty()
        {
            return;
        }
        self.panel.branch.completed = Some(thread.key);
        self.panel.branch.manual = false;
        cx.cancel(READ);
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.places.git.host.is_some())
        {
            self.refresh_git(cx);
        } else {
            self.review_checkout(None, cx);
        }
    }

    pub(crate) fn invalidate_branch_review(&mut self, cx: &mut Context<Action>) {
        cx.cancel(READ);
        if self.panel.branch.checkout.take().is_some() {
            self.panel.branch.manual = false;
        }
        self.panel.branch.cached = None;
        self.panel.branch.completed = None;
        if !self.panel.linked_review() && self.panel.pull.is_some() {
            self.remove_review(cx);
        }
    }

    pub(super) fn reset_branch_scope(&mut self, cx: &mut Context<Action>) {
        let thread = &self.threads[&self.current];
        let state = &self.panel.branch;
        if state
            .checkout
            .as_ref()
            .is_some_and(|(key, path, _)| *key != thread.key || path != thread.reply.project_path())
            || state.completed.is_some_and(|key| key != thread.key)
        {
            self.invalidate_branch_review(cx);
        }
    }

    pub(crate) fn review_checkout(&mut self, branch: Option<String>, cx: &mut Context<Action>) {
        let Some(service) = self.panel.service.clone() else {
            return;
        };
        let thread = &self.threads[&self.current];
        let owner = thread.key;
        let scope = branch
            .filter(|b| !b.is_empty())
            .map(|b| (owner, thread.reply.project_path().to_owned(), b));
        let changed = self.panel.branch.checkout != scope;
        let completed = self.panel.branch.completed == Some(owner);
        if !changed && !completed {
            return;
        }
        if changed {
            self.invalidate_branch_review(cx);
            self.panel.branch.completed = completed.then_some(owner);
            self.panel.branch.checkout = scope;
        }
        let Some((_, _, branch)) = &self.panel.branch.checkout else {
            self.branch_review_loaded(None, cx);
            return;
        };
        let branch = branch.clone();
        let checkout = self.file_checkout();
        cx.latest(READ, move || {
            let result = checkout
                .ok()
                .and_then(|repo| service.branch_pull(repo.trusted_root().ok()?, &branch));
            Action::Panel(Event::BranchReview(result.map(Arc::new)))
        });
    }

    pub(super) fn branch_review_loaded(
        &mut self,
        result: Option<Arc<PullRequest>>,
        cx: &mut Context<Action>,
    ) {
        let thread = &self.threads[&self.current];
        let owner = thread.key;
        let completed = self.panel.branch.completed.take() == Some(owner);
        let found = result.and_then(|pull| Review::discovered(owner, &pull));
        self.panel.branch.cached = found.clone();
        if self.panel.linked_review() {
            return;
        }
        let Some(review) = found else {
            let diff = if completed && self.may_suggest_panel() {
                thread.reply.substantial_change()
            } else {
                None
            };
            if self.panel.pull.is_some() {
                self.remove_review(cx);
            }
            if let Some(message) = diff {
                self.show_completed_diff(message, cx);
            }
            return;
        };
        let Some((_, _, branch)) = &self.panel.branch.checkout else {
            return;
        };
        let key = branch_pull_key(&self.current, branch, review.number());
        let open = self.may_suggest_panel()
            && should_open_branch_pull(
                true,
                Some(review.number()),
                self.panel.branch.opened.as_deref(),
                &key,
            );
        if self.panel.pull.is_some() || open {
            self.panel.pull = Some(review);
        }
        if open {
            self.panel.branch.opened = Some(key);
            self.present_tool(Tool::Pull, false, cx);
        }
    }
}
